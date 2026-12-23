//! Pi's on-disk state: the session store and `models.json`.

use std::{
    fs,
    io::{BufRead as _, BufReader},
    path::{Path, PathBuf},
    time::SystemTime,
};

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{Context as _, Result, bail, ensure, settings::ProviderConfig};

/// Stop reading a session file after this many bytes when looking for its title.
const TITLE_SCAN_BYTES: usize = 512 * 1024;

pub fn agent_dir() -> PathBuf {
    std::env::var_os("PI_CODING_AGENT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::launch::home_dir().join(".pi").join("agent"))
}

fn sessions_dir(agent_dir: &Path) -> PathBuf {
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_SESSION_DIR") {
        return PathBuf::from(dir);
    }
    let configured = fs::read_to_string(agent_dir.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|settings| settings.get("sessionDir")?.as_str().map(PathBuf::from));
    configured.unwrap_or_else(|| agent_dir.join("sessions"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionSummary {
    pub path: PathBuf,
    pub cwd: PathBuf,
    pub title: String,
    pub modified: SystemTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectSessions {
    pub cwd: PathBuf,
    /// Most recent first.
    pub sessions: Vec<SessionSummary>,
}

impl ProjectSessions {
    pub fn last_modified(&self) -> SystemTime {
        self.sessions
            .first()
            .map_or(SystemTime::UNIX_EPOCH, |session| session.modified)
    }
}

/// Every saved session grouped by working directory, most recently used project first.
pub fn scan_sessions(agent_dir: &Path) -> Vec<ProjectSessions> {
    let mut by_cwd: HashMap<PathBuf, Vec<SessionSummary>> = HashMap::default();
    let Ok(project_dirs) = fs::read_dir(sessions_dir(agent_dir)) else {
        return Vec::new();
    };
    for project_dir in project_dirs.flatten() {
        let Ok(files) = fs::read_dir(project_dir.path()) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path
                .extension()
                .is_none_or(|extension| extension != "jsonl")
            {
                continue;
            }
            if let Some(summary) = read_summary(&path) {
                by_cwd.entry(summary.cwd.clone()).or_default().push(summary);
            }
        }
    }
    let mut projects: Vec<ProjectSessions> = by_cwd
        .into_iter()
        .map(|(cwd, mut sessions)| {
            sessions.sort_by_key(|session| std::cmp::Reverse(session.modified));
            ProjectSessions { cwd, sessions }
        })
        .collect();
    projects.sort_by_key(|project| std::cmp::Reverse(project.last_modified()));
    projects
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Entry {
    Session {
        cwd: PathBuf,
    },
    SessionInfo {
        name: Option<String>,
    },
    Message {
        message: Value,
    },
    #[serde(other)]
    Other,
}

fn read_summary(path: &Path) -> Option<SessionSummary> {
    let file = fs::File::open(path).ok()?;
    let modified = file
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok()?;
    let mut lines = BufReader::new(file);
    let mut cwd = None;
    let mut name = None;
    let mut first_prompt = None;
    let mut line = String::new();
    let mut scanned = 0;
    while scanned < TITLE_SCAN_BYTES && first_prompt.is_none() {
        line.clear();
        let read = lines.read_line(&mut line).ok()?;
        if read == 0 {
            break;
        }
        scanned += read;
        match serde_json::from_str::<Entry>(&line) {
            Ok(Entry::Session { cwd: header_cwd }) => cwd = Some(header_cwd),
            Ok(Entry::SessionInfo { name: info_name }) => {
                name = info_name.filter(|name| !name.trim().is_empty())
            }
            Ok(Entry::Message { message }) if message["role"] == "user" => {
                first_prompt = Some(message_text(&message))
            }
            _ => {}
        }
    }
    let title = name
        .or(first_prompt)
        .map(|title| one_line(&title))
        .unwrap_or_else(|| "Untitled session".to_string());
    Some(SessionSummary {
        path: path.to_path_buf(),
        cwd: cwd?,
        title,
        modified,
    })
}

fn message_text(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn one_line(text: &str) -> String {
    const MAX_CHARS: usize = 120;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > MAX_CHARS {
        format!("{}…", line.chars().take(MAX_CHARS).collect::<String>())
    } else {
        line
    }
}

/// Upserts the providers configured in Gram into `<agent-dir>/models.json`.
/// Only the keys Gram manages are overwritten, so extra fields such as `compat`
/// set by hand survive, and providers not configured in Gram are left alone.
pub fn sync_providers(
    agent_dir: &Path,
    providers: &BTreeMap<String, ProviderConfig>,
) -> Result<()> {
    if providers.is_empty() {
        return Ok(());
    }
    let path = agent_dir.join("models.json");
    let mut root = match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .with_context(|| format!("{} is not valid JSON", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    let before = root.clone();
    let root_object = root
        .as_object_mut()
        .context("models.json must contain a JSON object")?;
    let all_providers = root_object
        .entry("providers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("models.json `providers` must be an object")?;
    for (name, provider) in providers {
        let entry = all_providers
            .entry(name.clone())
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .with_context(|| format!("models.json provider `{name}` must be an object"))?;
        merge_provider(entry, provider)?;
    }
    if root == before {
        return Ok(());
    }
    fs::create_dir_all(agent_dir)?;
    let temp = path.with_extension("json.gram-tmp");
    fs::write(&temp, serde_json::to_string_pretty(&root)? + "\n")?;
    fs::rename(&temp, &path).with_context(|| format!("writing {}", path.display()))
}

fn merge_provider(entry: &mut Map<String, Value>, provider: &ProviderConfig) -> Result<()> {
    let mut set = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            entry.insert(key.to_string(), value);
        }
    };
    set("baseUrl", provider.base_url.clone().map(Value::String));
    set("api", provider.api.clone().map(Value::String));
    set("apiKey", provider.api_key.clone().map(Value::String));
    set(
        "headers",
        (!provider.headers.is_empty())
            .then(|| serde_json::to_value(&provider.headers))
            .transpose()?,
    );
    let models = (!provider.models.is_empty()).then(|| {
        provider
            .models
            .iter()
            .map(|model| {
                let mut object = Map::new();
                object.insert("id".into(), json!(model.id));
                let optional = [
                    ("name", model.name.as_ref().map(|name| json!(name))),
                    (
                        "reasoning",
                        model.reasoning.map(|reasoning| json!(reasoning)),
                    ),
                    ("input", model.input.as_ref().map(|input| json!(input))),
                    (
                        "contextWindow",
                        model.context_window.map(|tokens| json!(tokens)),
                    ),
                    ("maxTokens", model.max_tokens.map(|tokens| json!(tokens))),
                ];
                for (key, value) in optional {
                    if let Some(value) = value {
                        object.insert(key.into(), value);
                    }
                }
                Value::Object(object)
            })
            .collect::<Vec<_>>()
    });
    set("models", models.map(Value::Array));
    Ok(())
}

/// A provider defined in `models.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomProvider {
    pub id: String,
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub api: Option<String>,
    pub has_api_key: bool,
}

pub fn read_custom_providers(agent_dir: &Path) -> Result<Vec<CustomProvider>> {
    let root = read_json_object(&agent_dir.join("models.json"))?;
    let Some(Value::Object(providers)) = root.get("providers") else {
        return Ok(Vec::new());
    };
    Ok(providers
        .iter()
        .map(|(id, entry)| CustomProvider {
            id: id.clone(),
            name: entry["name"].as_str().map(str::to_string),
            base_url: entry["baseUrl"].as_str().map(str::to_string),
            api: entry["api"].as_str().map(str::to_string),
            has_api_key: entry["apiKey"].as_str().is_some_and(|key| !key.is_empty()),
        })
        .collect())
}

/// What kind of credential `auth.json` holds per provider, e.g. "oauth" or "api_key".
/// Only the kind is read; credential values never leave the file.
pub fn read_auth_kinds(agent_dir: &Path) -> HashMap<String, String> {
    let Ok(root) = read_json_object(&agent_dir.join("auth.json")) else {
        return HashMap::default();
    };
    root.iter()
        .filter_map(|(id, entry)| Some((id.clone(), entry["type"].as_str()?.to_string())))
        .collect()
}

pub struct NewProvider {
    pub id: String,
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub api: String,
    pub api_key: Option<String>,
    pub models: Vec<String>,
}

pub fn add_provider(agent_dir: &Path, provider: NewProvider) -> Result<()> {
    ensure!(!provider.id.trim().is_empty(), "Provider id is required");
    ensure!(!provider.models.is_empty(), "Add at least one model id");
    let path = agent_dir.join("models.json");
    let mut root = read_json_object(&path)?;
    let providers = root
        .entry("providers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("models.json `providers` must be an object")?;
    let entry = providers
        .entry(provider.id.trim().to_string())
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("provider entry must be an object")?;
    entry.insert("api".into(), json!(provider.api));
    if let Some(name) = provider.name.filter(|name| !name.trim().is_empty()) {
        entry.insert("name".into(), json!(name.trim()));
    }
    if let Some(base_url) = provider.base_url.filter(|url| !url.trim().is_empty()) {
        entry.insert("baseUrl".into(), json!(base_url.trim()));
    }
    if let Some(api_key) = provider.api_key.filter(|key| !key.trim().is_empty()) {
        entry.insert("apiKey".into(), json!(api_key.trim()));
    }
    let models: Vec<Value> = provider
        .models
        .iter()
        .map(|id| json!({ "id": id }))
        .collect();
    entry.insert("models".into(), Value::Array(models));
    write_json(&path, &Value::Object(root), false)
}

pub fn remove_provider(agent_dir: &Path, id: &str) -> Result<()> {
    let path = agent_dir.join("models.json");
    let mut root = read_json_object(&path)?;
    if let Some(Value::Object(providers)) = root.get_mut("providers") {
        providers.remove(id);
    }
    write_json(&path, &Value::Object(root), false)
}

/// Stores an API key the way `pi /login` does, keeping every other credential.
pub fn set_api_key(agent_dir: &Path, provider: &str, key: &str) -> Result<()> {
    ensure!(!key.trim().is_empty(), "The API key is empty");
    let path = agent_dir.join("auth.json");
    let mut root = read_json_object(&path)?;
    root.insert(
        provider.to_string(),
        json!({ "type": "api_key", "key": key.trim() }),
    );
    write_json(&path, &Value::Object(root), true)
}

pub fn remove_credentials(agent_dir: &Path, provider: &str) -> Result<()> {
    let path = agent_dir.join("auth.json");
    let mut root = read_json_object(&path)?;
    if root.remove(provider).is_some() {
        write_json(&path, &Value::Object(root), true)?;
    }
    Ok(())
}

fn read_json_object(path: &Path) -> Result<Map<String, Value>> {
    match fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(Map::new()),
        Ok(text) => match serde_json::from_str::<Value>(&text)
            .with_context(|| format!("{} is not valid JSON", path.display()))?
        {
            Value::Object(object) => Ok(object),
            _ => bail!("{} must contain a JSON object", path.display()),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

fn write_json(path: &Path, value: &Value, private: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("json.gram-tmp");
    fs::write(&temp, serde_json::to_string_pretty(value)? + "\n")?;
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = private;
    fs::rename(&temp, path).with_context(|| format!("writing {}", path.display()))
}

fn default_true() -> bool {
    true
}

/// One MCP server as `pi mcp list --json` reports it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct McpServer {
    pub name: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub source: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub exposure: Option<String>,
    #[serde(default)]
    pub transport: Option<String>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

impl McpServer {
    pub fn is_connected(&self) -> bool {
        self.state == "connected"
    }
}

#[derive(Deserialize)]
struct McpList {
    #[serde(default)]
    servers: Vec<McpServer>,
}

/// `pi mcp list --json` exits 1 when any server failed, but still prints the list.
pub fn parse_mcp_list(stdout: &[u8]) -> Result<Vec<McpServer>> {
    Ok(serde_json::from_slice::<McpList>(stdout)
        .context("unexpected `pi mcp list --json` output")?
        .servers)
}

/// Flips `enabled` for a server in the `mcp.json` that defines it.
pub fn set_mcp_enabled(source: &Path, server: &str, enabled: bool) -> Result<()> {
    let mut root = read_json_object(source)?;
    let entry = root
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .and_then(|servers| servers.get_mut(server))
        .and_then(Value::as_object_mut)
        .with_context(|| format!("`{server}` is not defined in {}", source.display()))?;
    if enabled {
        entry.remove("enabled");
    } else {
        entry.insert("enabled".into(), Value::Bool(false));
    }
    write_json(source, &Value::Object(root), false)
}

pub fn remove_mcp_server(source: &Path, server: &str) -> Result<()> {
    let mut root = read_json_object(source)?;
    if let Some(Value::Object(servers)) = root.get_mut("mcpServers") {
        servers.remove(server);
    }
    write_json(source, &Value::Object(root), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ProviderModel;

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pi-chat-store-{tag}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sync_providers_upserts_and_keeps_other_fields() {
        let dir = tempdir(line!().to_string().as_str());
        fs::write(
            dir.as_path().join("models.json"),
            r#"{"providers":{"keep":{"api":"x"},"ollama":{"compat":{"a":1},"api":"old"}}}"#,
        )
        .unwrap();
        let mut providers = BTreeMap::new();
        providers.insert(
            "ollama".to_string(),
            ProviderConfig {
                base_url: Some("http://localhost:11434/v1".into()),
                api: Some("openai-completions".into()),
                models: vec![ProviderModel {
                    id: "qwen".into(),
                    context_window: Some(8192),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        sync_providers(dir.as_path(), &providers).unwrap();
        let written: Value =
            serde_json::from_str(&fs::read_to_string(dir.as_path().join("models.json")).unwrap())
                .unwrap();
        assert_eq!(
            written,
            json!({"providers": {
                "keep": {"api": "x"},
                "ollama": {
                    "compat": {"a": 1},
                    "api": "openai-completions",
                    "baseUrl": "http://localhost:11434/v1",
                    "models": [{"id": "qwen", "contextWindow": 8192}]
                }
            }})
        );
    }

    #[test]
    fn scan_groups_sessions_by_cwd_with_titles() {
        let dir = tempdir(line!().to_string().as_str());
        let project = dir.as_path().join("sessions").join("--tmp-a--");
        fs::create_dir_all(&project).unwrap();
        fs::write(
            project.join("1.jsonl"),
            concat!(
                r#"{"type":"session","version":3,"id":"s1","timestamp":"t","cwd":"/tmp/a"}"#,
                "\n",
                r#"{"type":"message","id":"m","parentId":null,"timestamp":"t","message":{"role":"user","content":"fix   the\nbug","timestamp":1}}"#,
                "\n"
            ),
        )
        .unwrap();
        fs::write(
            project.join("2.jsonl"),
            concat!(
                r#"{"type":"session","version":3,"id":"s2","timestamp":"t","cwd":"/tmp/a"}"#,
                "\n",
                r#"{"type":"session_info","id":"i","parentId":null,"timestamp":"t","name":"Named"}"#,
                "\n"
            ),
        )
        .unwrap();
        let projects = scan_sessions(dir.as_path());
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].cwd, PathBuf::from("/tmp/a"));
        let mut titles: Vec<_> = projects[0]
            .sessions
            .iter()
            .map(|s| s.title.as_str())
            .collect();
        titles.sort();
        assert_eq!(titles, vec!["Named", "fix the bug"]);
    }

    #[test]
    fn provider_add_remove_and_api_key_round_trip() {
        let dir = tempdir(line!().to_string().as_str());
        add_provider(
            dir.as_path(),
            NewProvider {
                id: "gw".into(),
                name: Some("Gateway".into()),
                base_url: Some("https://api.example.com/v1".into()),
                api: "openai-completions".into(),
                api_key: Some("$GW_KEY".into()),
                models: vec!["a".into(), "b".into()],
            },
        )
        .unwrap();
        assert_eq!(
            read_custom_providers(dir.as_path()).unwrap(),
            vec![CustomProvider {
                id: "gw".into(),
                name: Some("Gateway".into()),
                base_url: Some("https://api.example.com/v1".into()),
                api: Some("openai-completions".into()),
                has_api_key: true,
            }]
        );
        set_api_key(dir.as_path(), "gw", " sk-1 ").unwrap();
        assert_eq!(
            read_auth_kinds(dir.as_path()).get("gw").map(String::as_str),
            Some("api_key")
        );
        remove_provider(dir.as_path(), "gw").unwrap();
        remove_credentials(dir.as_path(), "gw").unwrap();
        assert!(read_custom_providers(dir.as_path()).unwrap().is_empty());
        assert!(read_auth_kinds(dir.as_path()).is_empty());
    }

    #[test]
    fn mcp_list_parses_and_enabled_toggles_in_place() {
        let servers = parse_mcp_list(
            br#"{"servers":[{"name":"rea","scope":"global","source":"/x","enabled":true,"state":"connected","tools":["a","b"]}]}"#,
        )
        .unwrap();
        assert_eq!(
            (
                servers[0].name.as_str(),
                servers[0].tools.len(),
                servers[0].is_connected()
            ),
            ("rea", 2, true)
        );

        let dir = tempdir(line!().to_string().as_str());
        let source = dir.as_path().join("mcp.json");
        fs::write(
            &source,
            r#"{"mcpServers":{"rea":{"command":"npx"}},"other":1}"#,
        )
        .unwrap();
        set_mcp_enabled(&source, "rea", false).unwrap();
        let written: Value = serde_json::from_str(&fs::read_to_string(&source).unwrap()).unwrap();
        assert_eq!(
            written,
            json!({"mcpServers":{"rea":{"command":"npx","enabled":false}},"other":1})
        );
        set_mcp_enabled(&source, "rea", true).unwrap();
        let written: Value = serde_json::from_str(&fs::read_to_string(&source).unwrap()).unwrap();
        assert_eq!(
            written,
            json!({"mcpServers":{"rea":{"command":"npx"}},"other":1})
        );
    }
}
