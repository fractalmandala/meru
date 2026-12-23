//! Turning settings into a pi command line, and finding pi on a GUI app's PATH.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{Error, Result, client::Launch, extensions, modes, settings::PiChatSettings, store};

/// Prepares everything pi needs and returns the launch description:
/// writes the mode files and bundled extensions, syncs configured providers into
/// `models.json`, resolves the binary, and builds the arguments.
pub fn launch_for(
    settings: &PiChatSettings,
    cwd: &Path,
    session: Option<&Path>,
    env: Vec<(String, String)>,
    state_dir: &Path,
) -> Result<(Launch, Vec<String>)> {
    let mut warnings = Vec::new();
    modes::write_agent_state(state_dir, settings);
    if let Err(error) = store::sync_providers(&store::agent_dir(), &settings.providers) {
        warnings.push(format!("Could not sync providers: {error}"));
    }

    let mut args = Vec::new();
    match extensions::install(state_dir) {
        Ok(entries) => {
            for entry in entries {
                args.push("--extension".to_string());
                args.push(entry.to_string_lossy().into_owned());
            }
        }
        Err(error) => warnings.push(format!(
            "Access modes and workflows are unavailable: {error}"
        )),
    }
    if let Some(model) = &settings.model {
        if let Some(provider) = &settings.provider {
            args.extend(["--provider".to_string(), provider.clone()]);
        }
        args.extend(["--model".to_string(), model.clone()]);
    }
    if let Some(level) = settings.thinking_level.wire() {
        args.extend(["--thinking".to_string(), level.to_string()]);
    }
    if let Some(session) = session {
        args.extend([
            "--session".to_string(),
            session.to_string_lossy().into_owned(),
        ]);
    }
    args.extend(settings.args.iter().cloned());

    let mut env = env;
    env.push((
        modes::STATE_DIR_ENV.to_string(),
        state_dir.to_string_lossy().into_owned(),
    ));
    let path = env
        .iter()
        .find(|(key, _)| key == "PATH")
        .map(|(_, value)| value.clone());
    let binary = resolve_binary(&settings.binary, path.as_deref())?;
    Ok((
        Launch {
            binary,
            args,
            cwd: cwd.to_path_buf(),
            env,
        },
        warnings,
    ))
}

/// GUI apps on macOS start with a minimal PATH, so look on the given PATH, then the
/// process PATH, then pi's default install locations.
pub fn resolve_binary(binary: &str, path: Option<&str>) -> Result<PathBuf> {
    let expanded = expand_home(binary);
    if expanded.components().count() > 1 {
        return Ok(expanded);
    }
    let process_path = env::var("PATH").ok();
    let search = [path, process_path.as_deref()];
    for dirs in search.into_iter().flatten() {
        for dir in env::split_paths(dirs) {
            let candidate = dir.join(binary);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    let home = home_dir();
    [".local/bin", ".pi/agent/bin"]
        .iter()
        .map(|dir| home.join(dir).join(binary))
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].iter().map(|dir| Path::new(dir).join(binary)))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| Error::new(format!("could not find `{binary}`. Install pi from https://pi.dev or set the pi binary path")))
}

/// The user's login-shell environment (PATH, API keys, ...). GUI apps launched from the
/// Dock do not inherit it, so call this once and pass the result to [`launch_for`].
/// Falls back to the current process environment.
pub fn login_shell_env() -> Vec<(String, String)> {
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let output = Command::new(&shell)
        .args(["-l", "-i", "-c", "env -0"])
        .output();
    match output {
        Ok(output) if output.status.success() && !output.stdout.is_empty() => output
            .stdout
            .split(|byte| *byte == 0)
            .filter_map(|entry| {
                let entry = String::from_utf8_lossy(entry);
                let (key, value) = entry.split_once('=')?;
                Some((key.to_string(), value.to_string()))
            })
            .collect(),
        _ => env::vars().collect(),
    }
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home_dir().join(rest),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_and_home_paths_are_used_as_is() {
        assert_eq!(
            resolve_binary("/opt/pi/bin/pi", None).unwrap(),
            PathBuf::from("/opt/pi/bin/pi")
        );
        assert_eq!(
            resolve_binary("~/bin/pi", None).unwrap(),
            home_dir().join("bin/pi")
        );
    }

    #[test]
    fn missing_binary_is_a_clear_error() {
        let error = resolve_binary("definitely-not-pi-xyz", Some("/nonexistent")).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("could not find `definitely-not-pi-xyz`")
        );
    }
}
