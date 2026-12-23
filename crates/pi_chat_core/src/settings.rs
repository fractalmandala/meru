//! Every user-facing setting of the chat layer, as one serializable struct.
//!
//! Hosts can embed [`PiChatSettings`] inside their own settings file (it is plain serde)
//! or persist it on its own with [`PiChatSettings::load`] / [`PiChatSettings::save`].
//! Missing fields fall back to their defaults, so old files keep loading.

use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PiChatSettings {
    /// Path to the `pi` executable, or a command name looked up on PATH.
    pub binary: String,
    /// Extra command-line arguments passed to `pi --mode rpc`.
    pub args: Vec<String>,
    /// Provider for new sessions, e.g. "anthropic". `None` uses pi's default.
    pub provider: Option<String>,
    /// Model id or pattern for new sessions. `None` uses pi's default.
    pub model: Option<String>,
    /// Thinking level for new sessions.
    pub thinking_level: ThinkingLevel,
    /// What Enter does while the agent is working. Alt-Enter uses the other behavior.
    pub enter_while_running: EnterBehavior,
    /// How queued follow-ups are delivered after the current task finishes.
    pub follow_up_mode: FollowUpMode,
    /// Compact context automatically when it nears the model's window.
    pub auto_compaction: bool,
    /// Retry automatically on transient errors (overloaded, rate limit, 5xx).
    pub auto_retry: bool,
    /// Name each session from its first exchange.
    pub auto_session_titles: bool,
    /// Model that writes titles, as "provider/model-id". `None` uses the session's model.
    pub title_model: Option<String>,
    /// How much latitude the agent has before asking.
    pub access_mode: AccessMode,
    /// Favorite models as "provider/model-id", shown first in model pickers.
    pub favorite_models: Vec<String>,
    /// Custom providers, upserted into pi's `models.json` before pi starts.
    pub providers: BTreeMap<String, ProviderConfig>,
}

impl Default for PiChatSettings {
    fn default() -> Self {
        Self {
            binary: "pi".into(),
            args: Vec::new(),
            provider: None,
            model: None,
            thinking_level: ThinkingLevel::Default,
            enter_while_running: EnterBehavior::Steer,
            follow_up_mode: FollowUpMode::OneAtATime,
            auto_compaction: true,
            auto_retry: true,
            auto_session_titles: true,
            title_model: None,
            access_mode: AccessMode::FullAccess,
            favorite_models: Vec::new(),
            providers: BTreeMap::new(),
        }
    }
}

impl PiChatSettings {
    /// Reads settings from a JSON file. A missing file yields the defaults.
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) if text.trim().is_empty() => Ok(Self::default()),
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self).map_err(io::Error::other)? + "\n";
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, body)?;
        fs::rename(temp, path)
    }

    pub fn is_favorite(&self, provider: &str, id: &str) -> bool {
        let key = model_key(provider, id);
        self.favorite_models.iter().any(|favorite| favorite == &key)
    }

    pub fn toggle_favorite(&mut self, provider: &str, id: &str) {
        let key = model_key(provider, id);
        match self
            .favorite_models
            .iter()
            .position(|favorite| favorite == &key)
        {
            Some(ix) => {
                self.favorite_models.remove(ix);
            }
            None => self.favorite_models.push(key),
        }
    }

    /// The settings a running pi process can apply without a restart.
    pub fn live(&self) -> LiveSettings {
        LiveSettings {
            follow_up_mode: self.follow_up_mode,
            auto_compaction: self.auto_compaction,
            auto_retry: self.auto_retry,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveSettings {
    pub follow_up_mode: FollowUpMode,
    pub auto_compaction: bool,
    pub auto_retry: bool,
}

pub fn model_key(provider: &str, id: &str) -> String {
    format!("{provider}/{id}")
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    /// Base URL of the endpoint, e.g. "http://localhost:11434/v1".
    pub base_url: Option<String>,
    /// Wire protocol, e.g. "openai-completions". See [`API_TYPES`].
    pub api: Option<String>,
    /// API key. Supports `$ENV_NAME`, `${ENV_NAME}` and `!command` like pi does.
    pub api_key: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub models: Vec<ProviderModel>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProviderModel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
}

/// Wire protocols pi accepts for custom providers.
pub const API_TYPES: [&str; 9] = [
    "openai-completions",
    "openai-responses",
    "anthropic-messages",
    "google-generative-ai",
    "mistral-conversations",
    "amazon-bedrock",
    "azure-openai-responses",
    "openai-codex-responses",
    "google-vertex",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    /// Whatever pi is configured to use.
    #[default]
    Default,
    Off,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl ThinkingLevel {
    pub const ALL: [Self; 8] = [
        Self::Default,
        Self::Off,
        Self::Minimal,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::Xhigh,
        Self::Max,
    ];

    /// The value for `pi --thinking`, or `None` to let pi decide.
    pub fn wire(self) -> Option<&'static str> {
        Some(match self {
            Self::Default => return None,
            Self::Off => "off",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Model default",
            Self::Off => "Off",
            Self::Minimal => "Minimal",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Xhigh => "Extra high",
            Self::Max => "Max",
        }
    }
}

/// Short description for a thinking level as pi names it ("low", "high", ...).
pub fn thinking_description(level: &str) -> &'static str {
    match level {
        "off" => "No reasoning",
        "minimal" => "Minimal reasoning",
        "low" => "Fast reasoning",
        "medium" => "Balanced reasoning",
        "high" => "Deeper reasoning",
        "xhigh" => "Extra deep reasoning",
        "max" => "Maximum reasoning",
        _ => "",
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnterBehavior {
    /// Steering guides the next model step.
    #[default]
    Steer,
    /// Follow-ups wait until the task finishes.
    FollowUp,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUpMode {
    #[default]
    OneAtATime,
    All,
}

impl FollowUpMode {
    pub fn wire(self) -> &'static str {
        match self {
            Self::OneAtATime => "one-at-a-time",
            Self::All => "all",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessMode {
    /// Ask before commands and file changes.
    Supervised,
    /// Auto-approve edits, ask before other actions.
    AutoAcceptEdits,
    /// Allow commands and edits without prompts.
    #[default]
    FullAccess,
}

impl AccessMode {
    pub const ALL: [Self; 3] = [Self::Supervised, Self::AutoAcceptEdits, Self::FullAccess];

    pub fn label(self) -> &'static str {
        match self {
            Self::Supervised => "Supervised",
            Self::AutoAcceptEdits => "Auto-accept edits",
            Self::FullAccess => "Full access",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Supervised => "Ask before commands and file changes",
            Self::AutoAcceptEdits => "Auto-approve edits, ask before other actions",
            Self::FullAccess => "Allow commands and edits without prompts",
        }
    }

    /// The id the bundled guard extension reads from `access.json`.
    pub fn wire(self) -> &'static str {
        match self {
            Self::Supervised => "supervised",
            Self::AutoAcceptEdits => "auto-accept-edits",
            Self::FullAccess => "full-access",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_fills_defaults_and_round_trips() {
        let settings: PiChatSettings =
            serde_json::from_str(r#"{"model":"opus","access_mode":"supervised"}"#).unwrap();
        assert_eq!(settings.model.as_deref(), Some("opus"));
        assert_eq!(settings.access_mode, AccessMode::Supervised);
        assert_eq!(settings.binary, "pi");
        assert!(settings.auto_compaction);

        let dir = std::env::temp_dir().join(format!("pi-chat-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        settings.save(&path).unwrap();
        assert_eq!(PiChatSettings::load(&path).unwrap(), settings);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn favorites_toggle() {
        let mut settings = PiChatSettings::default();
        settings.toggle_favorite("anthropic", "claude");
        assert!(settings.is_favorite("anthropic", "claude"));
        settings.toggle_favorite("anthropic", "claude");
        assert!(settings.favorite_models.is_empty());
    }
}
