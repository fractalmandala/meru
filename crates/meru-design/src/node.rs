//! Resolution of the `node` runtime binary and the `meru-design` engine directory.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Resolves the `node` executable path.
///
/// Checks, in order:
/// 1. `MERU_NODE` environment variable
/// 2. `PATH` environment variable
/// 3. Login shell `command -v node`
/// 4. `/opt/homebrew/bin/node` and `/usr/local/bin/node`
#[must_use]
pub fn resolve_node() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("MERU_NODE").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(explicit);
        if is_executable(&path) {
            return Some(path);
        }
    }

    if let Some(found) = find_in_path("node") {
        return Some(found);
    }

    if let Some(found) = find_via_login_shell() {
        return Some(found);
    }

    for fallback in ["/opt/homebrew/bin/node", "/usr/local/bin/node"] {
        let path = PathBuf::from(fallback);
        if is_executable(&path) {
            return Some(path);
        }
    }

    None
}

/// Resolves the design engine directory containing `dist/daemon.js` (or engine sources in dev).
///
/// Checks, in order:
/// 1. `explicit` path if provided
/// 2. `MERU_ENGINE_DIR` environment variable
/// 3. `<exe_dir>/../Resources/engine`
/// 4. `<exe_dir>/../../engine`
/// 5. `<CARGO_MANIFEST_DIR>/../../engine`
#[must_use]
pub fn resolve_engine_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = explicit {
        candidates.push(dir.to_path_buf());
    }
    if let Some(env_dir) = std::env::var_os("MERU_ENGINE_DIR").filter(|v| !v.is_empty()) {
        candidates.push(PathBuf::from(env_dir));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        if let Some(contents_dir) = exe_dir.parent() {
            candidates.push(contents_dir.join("Resources").join("engine"));
        }
        if let Some(up2) = exe_dir.parent().and_then(Path::parent) {
            candidates.push(up2.join("engine"));
        }
    }
    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR")
        && let Some(root) = Path::new(manifest_dir).parent().and_then(Path::parent)
    {
        candidates.push(root.join("engine"));
    }

    // Prefer a built engine directory containing `dist/daemon.js`, falling back to
    // a source checkout directory containing `contract.ts` or `package.json`.
    if let Some(built) = candidates
        .iter()
        .find(|dir| dir.join("dist").join("daemon.js").is_file())
    {
        return Some(built.clone());
    }
    candidates
        .into_iter()
        .find(|dir| dir.join("contract.ts").is_file() || dir.join("package.json").is_file())
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let names: &[&str] = if cfg!(windows) {
        &["node.exe", "node.cmd", binary]
    } else {
        &[binary]
    };
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_via_login_shell() -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".to_owned());
    let mut child = Command::new(&shell)
        .args(["-lc", "command -v node"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let deadline = Instant::now() + Duration::from_millis(800);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let output = child.wait_with_output().ok()?;
                let stdout = String::from_utf8_lossy(&output.stdout);
                let line = stdout.lines().last()?.trim();
                if line.is_empty() {
                    return None;
                }
                let path = PathBuf::from(line);
                return is_executable(&path).then_some(path);
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(15));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_node_and_engine_in_workspace() {
        // In this dev workspace, `engine/contract.ts` is present at `<repo>/engine`.
        let engine = resolve_engine_dir(None);
        assert!(engine.is_some(), "expected workspace engine dir to resolve");
        // Verify node resolves when installed on the host.
        if Path::new("/opt/homebrew/bin/node").is_file()
            || Path::new("/usr/local/bin/node").is_file()
        {
            assert!(resolve_node().is_some());
        }
    }
}
