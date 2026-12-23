//! The chat state machine. It does no I/O: feed it pi's records ([`ChatSession::apply`]) and
//! the replies to its requests ([`ChatSession::handle_reply`]); it returns [`Effects`] —
//! events for the UI and further [`Request`]s to send. [`crate::chat::PiChat`] wires it to a
//! real process with threads; hosts with their own runtime can drive it directly.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use serde_json::{Value, json};

use crate::{
    Result,
    client::UiResponse,
    extensions::GUARD_TITLE_PREFIX,
    protocol::{
        AgentMessage, AssistantMessageEvent, ContentBlock, ContextUsage, ExtensionUiRequest,
        PiModel, PiRecord, PiState, text_of,
    },
    settings::{EnterBehavior, LiveSettings},
};

const MAX_TOOL_OUTPUT_CHARS: usize = 8000;
const MAX_ERROR_CHARS: usize = 400;

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Starting,
    Idle,
    Running,
    /// pi is not running; the reason is shown with a restart action.
    Stopped(String),
}

impl Status {
    pub fn label(&self) -> &'static str {
        match self {
            Status::Starting => "Starting pi…",
            Status::Idle => "Ready",
            Status::Running => "Working…",
            Status::Stopped(_) => "Stopped",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    User(String),
    Assistant(AssistantEntry),
    Notice(NoticeKind, String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssistantEntry {
    /// Keyed by pi's `contentIndex`, so streamed deltas land in the right block.
    pub blocks: BTreeMap<usize, Block>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Markdown text.
    Text(String),
    Thinking(String),
    /// A tool call; look it up with [`ChatSession::tool`].
    Tool(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoticeKind {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ToolStatus {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub name: String,
    /// One line describing the call: the command, path, pattern or query.
    pub summary: String,
    pub status: ToolStatus,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiDialog {
    pub id: String,
    pub title: String,
    pub message: Option<String>,
    pub kind: DialogKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DialogKind {
    Select(Vec<String>),
    /// The access guard asking to run a tool; `detail` is the command or path.
    Guard {
        tool: String,
        detail: String,
        options: Vec<String>,
    },
    Confirm,
    /// `input` and `editor`: the answer is the composer's text.
    Text,
}

/// An image attached to a prompt, already base64-encoded.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageAttachment {
    pub name: String,
    pub mime_type: String,
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SendBehavior {
    /// Start a run, or use the configured Enter behavior while one is running.
    Default,
    /// While running, use the behavior that is not the configured one (Alt-Enter).
    Alternate,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// pi asked for text to be placed in the composer.
    SetComposerText(String),
    /// The active session changed or was renamed; refresh session lists.
    SessionChanged,
}

/// A command for pi and what to do with its reply.
#[derive(Debug, Clone)]
pub struct Request {
    pub command: Value,
    pub reply: Reply,
}

#[derive(Debug, Clone)]
pub enum Reply {
    State,
    Models,
    Messages,
    ThinkingLevels,
    Stats,
    ModelSet(PiModel),
    ThinkingSet(String),
    Switched,
    NewSession,
    /// Only errors matter (they become notices).
    Ignore,
}

#[derive(Debug, Default)]
pub struct Effects {
    pub events: Vec<SessionEvent>,
    pub requests: Vec<Request>,
}

impl Effects {
    fn request(&mut self, command: Value, reply: Reply) {
        self.requests.push(Request { command, reply });
    }
}

#[derive(Debug, Default)]
pub struct ChatSession {
    status: StatusCell,
    entries: Vec<Entry>,
    tools: HashMap<String, ToolCall>,
    streaming_entry: Option<usize>,
    state: PiState,
    models: Vec<PiModel>,
    dialog: Option<UiDialog>,
    statuses: Vec<(String, String)>,
    thinking_levels: Vec<String>,
    context_usage: Option<ContextUsage>,
    queued: usize,
    revision: u64,
}

#[derive(Debug)]
struct StatusCell(Status);

impl Default for StatusCell {
    fn default() -> Self {
        Self(Status::Starting)
    }
}

impl ChatSession {
    pub fn new() -> Self {
        Self::default()
    }

    // Reads ---------------------------------------------------------------------------------

    pub fn status(&self) -> &Status {
        &self.status.0
    }

    pub fn is_running(&self) -> bool {
        self.status.0 == Status::Running
    }

    /// Whether the composer may submit a prompt now.
    pub fn can_send(&self) -> bool {
        matches!(self.status.0, Status::Idle | Status::Running) && self.dialog.is_none()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn tool(&self, id: &str) -> Option<&ToolCall> {
        self.tools.get(id)
    }

    pub fn models(&self) -> &[PiModel] {
        &self.models
    }

    pub fn model(&self) -> Option<&PiModel> {
        self.state.model.as_ref()
    }

    pub fn session_id(&self) -> Option<&str> {
        self.state.session_id.as_deref()
    }

    pub fn session_file(&self) -> Option<PathBuf> {
        self.state.session_file.as_ref().map(PathBuf::from)
    }

    /// The session name, else the first prompt.
    pub fn title(&self) -> Option<String> {
        self.state.session_name.clone().or_else(|| {
            self.entries.iter().find_map(|entry| match entry {
                Entry::User(text) => Some(text.clone()),
                _ => None,
            })
        })
    }

    pub fn dialog(&self) -> Option<&UiDialog> {
        self.dialog.as_ref()
    }

    /// Footer statuses set by extensions (`ctx.ui.setStatus`).
    pub fn statuses(&self) -> impl Iterator<Item = &str> {
        self.statuses.iter().map(|(_, text)| text.as_str())
    }

    pub fn thinking_levels(&self) -> &[String] {
        &self.thinking_levels
    }

    pub fn thinking_level(&self) -> Option<&str> {
        self.state.thinking_level.as_deref()
    }

    pub fn context_usage(&self) -> Option<&ContextUsage> {
        self.context_usage.as_ref()
    }

    pub fn queued(&self) -> usize {
        self.queued
    }

    /// Increases on every change; cheap "did anything change" check for renderers.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    // Commands -------------------------------------------------------------------------------

    /// The first requests after pi starts. `resuming` loads the transcript of `--session`.
    pub fn initial_requests(resuming: bool) -> Vec<Request> {
        let mut effects = Effects::default();
        effects.request(json!({ "type": "get_state" }), Reply::State);
        effects.request(json!({ "type": "get_available_models" }), Reply::Models);
        if resuming {
            effects.request(json!({ "type": "get_messages" }), Reply::Messages);
        }
        effects.request(
            json!({ "type": "get_available_thinking_levels" }),
            Reply::ThinkingLevels,
        );
        effects.request(json!({ "type": "get_session_stats" }), Reply::Stats);
        effects.requests
    }

    pub fn prompt(
        &self,
        text: String,
        images: Vec<ImageAttachment>,
        behavior: SendBehavior,
        enter: EnterBehavior,
    ) -> Request {
        let mut command = json!({ "type": "prompt", "message": text });
        if !images.is_empty() {
            command["images"] = Value::Array(
                images
                    .into_iter()
                    .map(|image| json!({ "type": "image", "data": image.data, "mimeType": image.mime_type }))
                    .collect(),
            );
        }
        if self.is_running() {
            let steer = matches!(
                (enter, behavior),
                (EnterBehavior::Steer, SendBehavior::Default)
                    | (EnterBehavior::FollowUp, SendBehavior::Alternate)
            );
            command["streamingBehavior"] = json!(if steer { "steer" } else { "followUp" });
        }
        Request {
            command,
            reply: Reply::Ignore,
        }
    }

    pub fn abort() -> Request {
        Request {
            command: json!({ "type": "abort" }),
            reply: Reply::Ignore,
        }
    }

    pub fn new_session() -> Request {
        Request {
            command: json!({ "type": "new_session" }),
            reply: Reply::NewSession,
        }
    }

    /// Loads another session file into this process (same working directory).
    pub fn switch_session(path: &std::path::Path) -> Request {
        Request {
            command: json!({ "type": "switch_session", "sessionPath": path }),
            reply: Reply::Switched,
        }
    }

    pub fn set_model(model: PiModel) -> Request {
        Request {
            command: json!({ "type": "set_model", "provider": model.provider, "modelId": model.id }),
            reply: Reply::ModelSet(model),
        }
    }

    pub fn set_thinking_level(level: String) -> Request {
        Request {
            command: json!({ "type": "set_thinking_level", "level": level }),
            reply: Reply::ThinkingSet(level),
        }
    }

    pub fn refresh_models() -> Request {
        Request {
            command: json!({ "type": "get_available_models" }),
            reply: Reply::Models,
        }
    }

    /// Commands that apply queue, compaction and retry settings to a running pi.
    pub fn live_settings(settings: &LiveSettings) -> Vec<Request> {
        vec![
            Request {
                command: json!({ "type": "set_follow_up_mode", "mode": settings.follow_up_mode.wire() }),
                reply: Reply::Ignore,
            },
            Request {
                command: json!({ "type": "set_auto_compaction", "enabled": settings.auto_compaction }),
                reply: Reply::Ignore,
            },
            Request {
                command: json!({ "type": "set_auto_retry", "enabled": settings.auto_retry }),
                reply: Reply::Ignore,
            },
        ]
    }

    /// Clears the open dialog and returns the reply to send to pi.
    pub fn respond(&mut self, response: UiResponse) -> Option<(String, UiResponse)> {
        let dialog = self.dialog.take()?;
        self.changed();
        Some((dialog.id, response))
    }

    // Inputs ---------------------------------------------------------------------------------

    /// pi exited or could not start.
    pub fn stopped(&mut self, reason: String) {
        self.dialog = None;
        self.streaming_entry = None;
        self.status.0 = Status::Stopped(reason);
        self.changed();
    }

    pub fn push_notice(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.entries.push(Entry::Notice(kind, text.into()));
        self.changed();
    }

    pub fn handle_reply(&mut self, reply: Reply, result: Result<Value>) -> Effects {
        let mut effects = Effects::default();
        let data = match result {
            Ok(data) => data,
            Err(error) => {
                self.push_notice(NoticeKind::Error, error.to_string());
                return effects;
            }
        };
        match reply {
            Reply::State => {
                if let Ok(state) = serde_json::from_value::<PiState>(data) {
                    if self.status.0 == Status::Starting {
                        self.status.0 = Status::Idle;
                    }
                    if state.is_streaming {
                        self.status.0 = Status::Running;
                    }
                    self.state = state;
                    effects.events.push(SessionEvent::SessionChanged);
                }
            }
            Reply::Models => self.models = parse_models(&data),
            Reply::Messages => self.load_messages(&data),
            Reply::ThinkingLevels => {
                self.thinking_levels = data["levels"]
                    .as_array()
                    .map(|levels| {
                        levels
                            .iter()
                            .filter_map(|level| level.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
            }
            Reply::Stats => {
                self.context_usage = data
                    .get("contextUsage")
                    .and_then(|usage| serde_json::from_value(usage.clone()).ok());
            }
            Reply::ModelSet(model) => {
                self.state.model = Some(model);
                effects.request(
                    json!({ "type": "get_available_thinking_levels" }),
                    Reply::ThinkingLevels,
                );
                effects.request(json!({ "type": "get_state" }), Reply::State);
            }
            Reply::ThinkingSet(level) => self.state.thinking_level = Some(level),
            Reply::Switched => {
                if data["cancelled"] == true {
                    self.push_notice(
                        NoticeKind::Warning,
                        "An extension cancelled the session switch.",
                    );
                } else {
                    self.clear_transcript();
                    effects.request(json!({ "type": "get_state" }), Reply::State);
                    effects.request(json!({ "type": "get_messages" }), Reply::Messages);
                    effects.request(json!({ "type": "get_session_stats" }), Reply::Stats);
                }
            }
            Reply::NewSession => {
                self.clear_transcript();
                self.context_usage = None;
                effects.request(json!({ "type": "get_state" }), Reply::State);
            }
            Reply::Ignore => {}
        }
        self.changed();
        effects
    }

    pub fn apply(&mut self, record: PiRecord) -> Effects {
        let mut effects = Effects::default();
        match record {
            PiRecord::AgentStart => self.status.0 = Status::Running,
            PiRecord::AgentSettled { aborted } => {
                self.status.0 = Status::Idle;
                self.streaming_entry = None;
                if aborted {
                    self.entries
                        .push(Entry::Notice(NoticeKind::Info, "Stopped.".into()));
                }
                effects.request(json!({ "type": "get_session_stats" }), Reply::Stats);
                effects.events.push(SessionEvent::SessionChanged);
            }
            PiRecord::MessageStart { message } => match message {
                AgentMessage::Assistant { .. } => {
                    self.entries
                        .push(Entry::Assistant(AssistantEntry::default()));
                    self.streaming_entry = Some(self.entries.len() - 1);
                }
                AgentMessage::User { .. } => self.push_message(message),
                AgentMessage::ToolResult { .. } | AgentMessage::Other => {}
            },
            PiRecord::MessageUpdate {
                assistant_message_event,
            } => self.apply_delta(assistant_message_event),
            PiRecord::MessageEnd { message } => match message {
                AgentMessage::Assistant { .. } => self.finish_assistant(message),
                AgentMessage::ToolResult { .. } => self.push_message(message),
                AgentMessage::User { .. } | AgentMessage::Other => {}
            },
            PiRecord::ToolExecutionStart {
                tool_call_id,
                tool_name,
                args,
            } => self.tool_mut(tool_call_id, &tool_name, &args).status = ToolStatus::Running,
            PiRecord::ToolExecutionUpdate {
                tool_call_id,
                partial_result,
            } => {
                if let (Some(tool), Some(result)) =
                    (self.tools.get_mut(&tool_call_id), partial_result)
                {
                    tool.output = truncate(text_of(&result.content), MAX_TOOL_OUTPUT_CHARS);
                }
            }
            PiRecord::ToolExecutionEnd {
                tool_call_id,
                result,
                is_error,
            } => {
                if let Some(tool) = self.tools.get_mut(&tool_call_id) {
                    tool.status = if is_error {
                        ToolStatus::Failed
                    } else {
                        ToolStatus::Done
                    };
                    if let Some(result) = result {
                        tool.output = truncate(text_of(&result.content), MAX_TOOL_OUTPUT_CHARS);
                    }
                }
            }
            PiRecord::SessionInfoChanged { name } => {
                self.state.session_name = name;
                effects.events.push(SessionEvent::SessionChanged);
            }
            PiRecord::CompactionStart { reason } => {
                self.entries.push(Entry::Notice(
                    NoticeKind::Info,
                    format!("Compacting context ({reason})…"),
                ));
            }
            PiRecord::CompactionEnd {
                aborted,
                error_message,
            } => {
                if let Some(error) = error_message {
                    self.entries.push(Entry::Notice(
                        NoticeKind::Error,
                        format!("Compaction failed: {error}"),
                    ));
                } else if !aborted {
                    self.entries
                        .push(Entry::Notice(NoticeKind::Info, "Context compacted.".into()));
                }
            }
            PiRecord::AutoRetryStart {
                attempt,
                max_attempts,
                error_message,
            } => {
                let error = error_message.unwrap_or_default();
                self.entries.push(Entry::Notice(
                    NoticeKind::Warning,
                    format!("Retrying ({attempt}/{max_attempts}): {error}"),
                ));
            }
            PiRecord::AutoRetryEnd {
                success,
                final_error,
            } => {
                if !success {
                    let error = final_error.unwrap_or_else(|| "unknown error".into());
                    self.entries.push(Entry::Notice(
                        NoticeKind::Error,
                        format!("Gave up retrying: {error}"),
                    ));
                }
            }
            PiRecord::ExtensionError { error } => {
                self.entries.push(Entry::Notice(NoticeKind::Error, error))
            }
            PiRecord::QueueUpdate {
                steering,
                follow_up,
            } => self.queued = steering.len() + follow_up.len(),
            PiRecord::ThinkingLevelChanged { level } => self.state.thinking_level = Some(level),
            PiRecord::ExtensionUiRequest(request) => self.apply_ui_request(request, &mut effects),
            PiRecord::Response { .. } | PiRecord::Other => return effects,
        }
        self.changed();
        effects
    }

    // Internals ------------------------------------------------------------------------------

    fn changed(&mut self) {
        self.revision += 1;
    }

    fn clear_transcript(&mut self) {
        self.entries.clear();
        self.tools.clear();
        self.streaming_entry = None;
    }

    fn load_messages(&mut self, data: &Value) {
        let messages = data
            .get("messages")
            .and_then(|messages| serde_json::from_value::<Vec<AgentMessage>>(messages.clone()).ok())
            .unwrap_or_default();
        self.clear_transcript();
        for message in messages {
            match message {
                AgentMessage::Assistant { .. } => {
                    self.entries
                        .push(Entry::Assistant(AssistantEntry::default()));
                    self.streaming_entry = Some(self.entries.len() - 1);
                    self.finish_assistant(message);
                }
                message => self.push_message(message),
            }
        }
    }

    fn push_message(&mut self, message: AgentMessage) {
        match message {
            AgentMessage::User { content } => self.entries.push(Entry::User(content.text())),
            AgentMessage::ToolResult {
                tool_call_id,
                content,
                is_error,
            } => {
                let tool = self.tool_mut(tool_call_id, "tool", &Value::Null);
                if tool.output.is_empty() {
                    tool.output = truncate(text_of(&content), MAX_TOOL_OUTPUT_CHARS);
                }
                if !matches!(tool.status, ToolStatus::Done | ToolStatus::Failed) {
                    tool.status = if is_error {
                        ToolStatus::Failed
                    } else {
                        ToolStatus::Done
                    };
                }
            }
            AgentMessage::Assistant { .. } | AgentMessage::Other => {}
        }
    }

    fn apply_ui_request(&mut self, request: ExtensionUiRequest, effects: &mut Effects) {
        let dialog = match request {
            ExtensionUiRequest::Select { id, title, options } => {
                match title.strip_prefix(GUARD_TITLE_PREFIX) {
                    Some(guard) => {
                        let (tool, detail) = guard.split_once('\t').unwrap_or((guard, ""));
                        UiDialog {
                            id,
                            title: format!("Allow {tool}?"),
                            message: None,
                            kind: DialogKind::Guard {
                                tool: tool.to_string(),
                                detail: detail.to_string(),
                                options,
                            },
                        }
                    }
                    None => UiDialog {
                        id,
                        title,
                        message: None,
                        kind: DialogKind::Select(options),
                    },
                }
            }
            ExtensionUiRequest::Confirm { id, title, message } => UiDialog {
                id,
                title,
                message,
                kind: DialogKind::Confirm,
            },
            ExtensionUiRequest::Input {
                id,
                title,
                placeholder,
            } => UiDialog {
                id,
                title,
                message: placeholder,
                kind: DialogKind::Text,
            },
            ExtensionUiRequest::Editor { id, title, prefill } => {
                if let Some(prefill) = prefill {
                    effects.events.push(SessionEvent::SetComposerText(prefill));
                }
                UiDialog {
                    id,
                    title,
                    message: None,
                    kind: DialogKind::Text,
                }
            }
            ExtensionUiRequest::Notify {
                message,
                notify_type,
            } => {
                let kind = match notify_type.as_deref() {
                    Some("error") => NoticeKind::Error,
                    Some("warning") => NoticeKind::Warning,
                    _ => NoticeKind::Info,
                };
                self.entries.push(Entry::Notice(kind, message));
                return;
            }
            ExtensionUiRequest::SetStatus {
                status_key,
                status_text,
            } => {
                self.statuses.retain(|(key, _)| key != &status_key);
                if let Some(text) = status_text.filter(|text| !text.trim().is_empty()) {
                    self.statuses.push((status_key, text));
                }
                return;
            }
            ExtensionUiRequest::SetEditorText { text } => {
                effects.events.push(SessionEvent::SetComposerText(text));
                return;
            }
            ExtensionUiRequest::Other => return,
        };
        self.dialog = Some(dialog);
    }

    fn apply_delta(&mut self, event: AssistantMessageEvent) {
        let mut tool = None;
        let Some(entry) = self.streaming_assistant() else {
            return;
        };
        match event {
            AssistantMessageEvent::TextStart { content_index } => {
                entry
                    .blocks
                    .entry(content_index)
                    .or_insert_with(|| Block::Text(String::new()));
            }
            AssistantMessageEvent::TextDelta {
                content_index,
                delta,
            } => {
                match entry
                    .blocks
                    .entry(content_index)
                    .or_insert_with(|| Block::Text(String::new()))
                {
                    Block::Text(text) => text.push_str(&delta),
                    other => *other = Block::Text(delta),
                }
            }
            AssistantMessageEvent::TextEnd {
                content_index,
                content,
            } => {
                entry.blocks.insert(content_index, Block::Text(content));
            }
            AssistantMessageEvent::ThinkingStart { content_index } => {
                entry
                    .blocks
                    .entry(content_index)
                    .or_insert_with(|| Block::Thinking(String::new()));
            }
            AssistantMessageEvent::ThinkingDelta {
                content_index,
                delta,
            } => {
                if let Block::Thinking(text) = entry
                    .blocks
                    .entry(content_index)
                    .or_insert_with(|| Block::Thinking(String::new()))
                {
                    text.push_str(&delta);
                }
            }
            AssistantMessageEvent::ThinkingEnd {
                content_index,
                content,
            } => {
                entry.blocks.insert(content_index, Block::Thinking(content));
            }
            AssistantMessageEvent::ToolcallStart {
                content_index,
                id,
                tool_name,
            } => {
                entry.blocks.insert(content_index, Block::Tool(id.clone()));
                tool = Some((id, tool_name, Value::Null));
            }
            AssistantMessageEvent::ToolcallEnd {
                content_index,
                tool_call:
                    Some(ContentBlock::ToolCall {
                        id,
                        name,
                        arguments,
                    }),
            } => {
                entry.blocks.insert(content_index, Block::Tool(id.clone()));
                tool = Some((id, name, arguments));
            }
            AssistantMessageEvent::ToolcallEnd { .. } | AssistantMessageEvent::Other => {}
        }
        if let Some((id, name, args)) = tool {
            self.tool_mut(id, &name, &args);
        }
    }

    /// Replaces the streamed partial with the authoritative final message.
    fn finish_assistant(&mut self, message: AgentMessage) {
        let AgentMessage::Assistant {
            content,
            stop_reason,
            error_message,
        } = message
        else {
            return;
        };
        if self.streaming_entry.is_none() {
            self.entries
                .push(Entry::Assistant(AssistantEntry::default()));
            self.streaming_entry = Some(self.entries.len() - 1);
        }
        let mut tool_calls = Vec::new();
        if let Some(entry) = self.streaming_assistant() {
            for (index, block) in content.into_iter().enumerate() {
                match block {
                    ContentBlock::Text { text } => {
                        entry.blocks.insert(index, Block::Text(text));
                    }
                    ContentBlock::Thinking { thinking } => {
                        entry.blocks.insert(index, Block::Thinking(thinking));
                    }
                    ContentBlock::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        entry.blocks.insert(index, Block::Tool(id.clone()));
                        tool_calls.push((id, name, arguments));
                    }
                    ContentBlock::Image { .. } | ContentBlock::Other => {}
                }
            }
            if matches!(stop_reason.as_deref(), Some("error" | "aborted")) {
                let error = error_message.unwrap_or_else(|| "The model stopped early.".into());
                entry.error = Some(truncate(error, MAX_ERROR_CHARS));
            }
        }
        for (id, name, arguments) in tool_calls {
            self.tool_mut(id, &name, &arguments);
        }
        self.streaming_entry = None;
    }

    fn streaming_assistant(&mut self) -> Option<&mut AssistantEntry> {
        match self.entries.get_mut(self.streaming_entry?)? {
            Entry::Assistant(entry) => Some(entry),
            _ => None,
        }
    }

    fn tool_mut(&mut self, id: String, name: &str, args: &Value) -> &mut ToolCall {
        let tool = self.tools.entry(id).or_insert_with(|| ToolCall {
            name: name.to_string(),
            summary: String::new(),
            status: ToolStatus::Pending,
            output: String::new(),
        });
        if tool.name == "tool" && name != "tool" {
            tool.name = name.to_string();
        }
        if !args.is_null() {
            tool.summary = summarize_args(args);
        }
        tool
    }
}

fn parse_models(data: &Value) -> Vec<PiModel> {
    let mut models: Vec<PiModel> = data
        .get("models")
        .and_then(|models| serde_json::from_value(models.clone()).ok())
        .unwrap_or_default();
    models.sort_by(|a, b| (&a.provider, a.label()).cmp(&(&b.provider, b.label())));
    models
}

/// A one-line description of a tool call, e.g. the bash command or file path.
pub fn summarize_args(args: &Value) -> String {
    let summary = ["command", "path", "file_path", "pattern", "query", "url"]
        .iter()
        .find_map(|key| args.get(key)?.as_str().map(str::to_string))
        .unwrap_or_else(|| match args {
            Value::Object(map) if map.is_empty() => String::new(),
            args => args.to_string(),
        });
    truncate(summary.lines().next().unwrap_or_default().to_string(), 160)
}

fn truncate(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    format!("{}…", text.chars().take(max).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(session: &mut ChatSession, lines: &[&str]) -> Vec<Effects> {
        lines
            .iter()
            .map(|line| session.apply(serde_json::from_str(line).unwrap()))
            .collect()
    }

    #[test]
    fn streams_text_tool_calls_and_settles() {
        let mut session = ChatSession::new();
        session.handle_reply(
            Reply::State,
            Ok(json!({ "sessionId": "s1", "isStreaming": false })),
        );
        assert_eq!(session.status(), &Status::Idle);
        let effects = feed(
            &mut session,
            &[
                r#"{"type":"agent_start"}"#,
                r#"{"type":"message_start","message":{"role":"user","content":"hi","timestamp":1}}"#,
                r#"{"type":"message_start","message":{"role":"assistant","content":[]}}"#,
                r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":0,"delta":"Hel"}}"#,
                r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":0,"delta":"lo"}}"#,
                r#"{"type":"message_update","assistantMessageEvent":{"type":"toolcall_start","contentIndex":1,"id":"c1","toolName":"bash"}}"#,
                r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"Hello"},{"type":"toolCall","id":"c1","name":"bash","arguments":{"command":"ls -la"}}],"stopReason":"toolUse"}}"#,
                r#"{"type":"tool_execution_start","toolCallId":"c1","toolName":"bash","args":{"command":"ls -la"}}"#,
                r#"{"type":"tool_execution_end","toolCallId":"c1","toolName":"bash","result":{"content":[{"type":"text","text":"total 0"}]},"isError":false}"#,
                r#"{"type":"agent_settled","aborted":false}"#,
            ],
        );
        assert_eq!(session.status(), &Status::Idle);
        assert_eq!(session.entries()[0], Entry::User("hi".into()));
        let Entry::Assistant(assistant) = &session.entries()[1] else {
            panic!("expected assistant entry");
        };
        assert_eq!(assistant.blocks.get(&0), Some(&Block::Text("Hello".into())));
        assert_eq!(assistant.blocks.get(&1), Some(&Block::Tool("c1".into())));
        let tool = session.tool("c1").unwrap();
        assert_eq!(
            (
                tool.name.as_str(),
                tool.summary.as_str(),
                tool.status,
                tool.output.as_str()
            ),
            ("bash", "ls -la", ToolStatus::Done, "total 0")
        );
        let last = effects.last().unwrap();
        assert!(last.events.contains(&SessionEvent::SessionChanged));
        assert!(matches!(last.requests[0].reply, Reply::Stats));
    }

    #[test]
    fn guard_select_becomes_a_guard_dialog_and_respond_clears_it() {
        let mut session = ChatSession::new();
        feed(
            &mut session,
            &[
                r#"{"type":"extension_ui_request","id":"u1","method":"select","title":"[pi-chat-guard] bash\trm -rf build","options":["Allow once","Always allow this tool","Deny"]}"#,
            ],
        );
        let dialog = session.dialog().unwrap();
        assert_eq!(dialog.title, "Allow bash?");
        assert!(
            matches!(&dialog.kind, DialogKind::Guard { tool, detail, .. } if tool == "bash" && detail == "rm -rf build")
        );
        assert!(!session.can_send());
        let (id, _) = session.respond(UiResponse::Value("Deny".into())).unwrap();
        assert_eq!(id, "u1");
        assert!(session.dialog().is_none());
    }

    #[test]
    fn prompt_while_running_uses_the_configured_behavior() {
        let mut session = ChatSession::new();
        feed(&mut session, &[r#"{"type":"agent_start"}"#]);
        let steer = session.prompt(
            "a".into(),
            Vec::new(),
            SendBehavior::Default,
            EnterBehavior::Steer,
        );
        let follow = session.prompt(
            "a".into(),
            Vec::new(),
            SendBehavior::Alternate,
            EnterBehavior::Steer,
        );
        assert_eq!(steer.command["streamingBehavior"], "steer");
        assert_eq!(follow.command["streamingBehavior"], "followUp");
    }

    #[test]
    fn history_loads_and_errors_are_truncated() {
        let mut session = ChatSession::new();
        let long = "x".repeat(1000);
        session.handle_reply(
            Reply::Messages,
            Ok(json!({ "messages": [
                { "role": "user", "content": [{ "type": "text", "text": "q" }] },
                { "role": "assistant", "content": [], "stopReason": "error", "errorMessage": long },
            ]})),
        );
        assert_eq!(session.entries()[0], Entry::User("q".into()));
        let Entry::Assistant(assistant) = &session.entries()[1] else {
            panic!("expected assistant");
        };
        assert_eq!(
            assistant.error.as_ref().unwrap().chars().count(),
            MAX_ERROR_CHARS + 1
        );
        assert_eq!(session.title().as_deref(), Some("q"));
    }
}
