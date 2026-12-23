//! State shared with the bundled pi extensions in `extensions/`.
//!
//! The extensions read these files fresh on every hook, so a write here re-arms a live
//! session without restarting pi. The host chooses the directory (for example
//! `<app data dir>/pi`) and pi receives it as `PI_CHAT_STATE_DIR`.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde_json::json;

use crate::settings::PiChatSettings;

pub const STATE_DIR_ENV: &str = "PI_CHAT_STATE_DIR";

/// What a session is for. Plan and Ask are read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkflowMode {
    Plan,
    #[default]
    Build,
    Ask,
}

impl WorkflowMode {
    pub const ALL: [Self; 3] = [Self::Plan, Self::Build, Self::Ask];

    pub fn wire(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Build => "build",
            Self::Ask => "ask",
        }
    }

    pub fn from_wire(wire: &str) -> Self {
        match wire {
            "plan" => Self::Plan,
            "ask" => Self::Ask,
            _ => Self::Build,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Plan => "Plan",
            Self::Build => "Build",
            Self::Ask => "Ask",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Plan => "Explore and produce a plan; no changes",
            Self::Build => "Do the work; make changes",
            Self::Ask => "Answer questions; no changes",
        }
    }
}

/// Mirrors the access mode and auto-title settings into the files the extensions read.
pub fn write_agent_state(state_dir: &Path, settings: &PiChatSettings) {
    write_atomic(
        &state_dir.join("access.json"),
        &json!({ "mode": settings.access_mode.wire() }).to_string(),
    );
    let title_model = settings
        .title_model
        .as_deref()
        .and_then(|model| model.split_once('/'))
        .map(|(provider, id)| json!({ "provider": provider, "id": id }));
    write_atomic(
        &state_dir.join("auto-title.json"),
        &json!({ "enabled": settings.auto_session_titles, "model": title_model }).to_string(),
    );
}

fn workflow_path(state_dir: &Path) -> PathBuf {
    state_dir.join("workflow.json")
}

fn read_workflows(path: &Path) -> BTreeMap<String, String> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn workflow_for(state_dir: &Path, session_id: &str) -> WorkflowMode {
    read_workflows(&workflow_path(state_dir))
        .get(session_id)
        .map(|wire| WorkflowMode::from_wire(wire))
        .unwrap_or_default()
}

pub fn set_workflow_for(state_dir: &Path, session_id: &str, mode: WorkflowMode) {
    let path = workflow_path(state_dir);
    let mut workflows = read_workflows(&path);
    if workflows.get(session_id).map(String::as_str) == Some(mode.wire()) {
        return;
    }
    workflows.insert(session_id.to_string(), mode.wire().to_string());
    if let Ok(body) = serde_json::to_string(&workflows) {
        write_atomic(&path, &body);
    }
}

/// The extensions read these files while pi runs, so a reader must never see a partial write.
fn write_atomic(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).ok();
    }
    if fs::read_to_string(path).is_ok_and(|current| current == body) {
        return;
    }
    let temp = path.with_extension("json.tmp");
    if fs::write(&temp, body).is_ok() {
        fs::rename(&temp, path).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AccessMode;

    #[test]
    fn access_ids_match_the_guard_extension() {
        let policy = include_str!("../extensions/guard/policy.js");
        for mode in AccessMode::ALL {
            assert!(policy.contains(&format!("\"{}\"", mode.wire())), "{mode:?}");
        }
    }

    #[test]
    fn workflow_store_round_trips_per_session() {
        let dir = std::env::temp_dir().join(format!("pi-chat-modes-{}", std::process::id()));
        set_workflow_for(&dir, "s1", WorkflowMode::Plan);
        set_workflow_for(&dir, "s2", WorkflowMode::Ask);
        assert_eq!(workflow_for(&dir, "s1"), WorkflowMode::Plan);
        assert_eq!(workflow_for(&dir, "s2"), WorkflowMode::Ask);
        assert_eq!(workflow_for(&dir, "missing"), WorkflowMode::Build);
        fs::remove_dir_all(dir).ok();
    }
}
