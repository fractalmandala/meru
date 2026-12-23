//! Typed view of the records pi writes on stdout in `--mode rpc`.
//! See `docs/rpc.md`, `docs/json.md` and `docs/message-types.md` in the pi package.

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PiRecord {
    Response {
        id: Option<String>,
        command: String,
        success: bool,
        #[serde(default)]
        data: Value,
        error: Option<String>,
    },
    AgentStart,
    AgentSettled {
        #[serde(default)]
        aborted: bool,
    },
    MessageStart {
        message: AgentMessage,
    },
    MessageUpdate {
        assistant_message_event: AssistantMessageEvent,
    },
    MessageEnd {
        message: AgentMessage,
    },
    ToolExecutionStart {
        tool_call_id: String,
        tool_name: String,
        #[serde(default)]
        args: Value,
    },
    ToolExecutionUpdate {
        tool_call_id: String,
        partial_result: Option<ToolResult>,
    },
    ToolExecutionEnd {
        tool_call_id: String,
        result: Option<ToolResult>,
        #[serde(default)]
        is_error: bool,
    },
    SessionInfoChanged {
        name: Option<String>,
    },
    CompactionStart {
        reason: String,
    },
    CompactionEnd {
        #[serde(default)]
        aborted: bool,
        error_message: Option<String>,
    },
    AutoRetryStart {
        attempt: u32,
        max_attempts: u32,
        error_message: Option<String>,
    },
    AutoRetryEnd {
        success: bool,
        final_error: Option<String>,
    },
    ExtensionError {
        error: String,
    },
    QueueUpdate {
        #[serde(default)]
        steering: Vec<String>,
        #[serde(default)]
        follow_up: Vec<String>,
    },
    ThinkingLevelChanged {
        level: String,
    },
    ExtensionUiRequest(ExtensionUiRequest),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "role",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentMessage {
    User {
        content: UserContent,
    },
    Assistant {
        #[serde(default)]
        content: Vec<ContentBlock>,
        stop_reason: Option<String>,
        error_message: Option<String>,
    },
    ToolResult {
        tool_call_id: String,
        #[serde(default)]
        content: Vec<ContentBlock>,
        #[serde(default)]
        is_error: bool,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum UserContent {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

impl UserContent {
    pub fn text(&self) -> String {
        match self {
            UserContent::Text(text) => text.clone(),
            UserContent::Blocks(blocks) => text_of(blocks),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ContentBlock {
    Text {
        text: String,
    },
    Thinking {
        #[serde(default)]
        thinking: String,
    },
    Image {
        mime_type: String,
    },
    ToolCall {
        id: String,
        name: String,
        #[serde(default)]
        arguments: Value,
    },
    #[serde(other)]
    Other,
}

pub fn text_of(blocks: &[ContentBlock]) -> String {
    let mut text = String::new();
    for block in blocks {
        match block {
            ContentBlock::Text { text: chunk } => {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(chunk);
            }
            ContentBlock::Image { mime_type } => {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&format!("[{mime_type} image]"));
            }
            _ => {}
        }
    }
    text
}

#[derive(Debug, Deserialize)]
pub struct ToolResult {
    #[serde(default)]
    pub content: Vec<ContentBlock>,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum AssistantMessageEvent {
    TextStart {
        content_index: usize,
    },
    TextDelta {
        content_index: usize,
        delta: String,
    },
    TextEnd {
        content_index: usize,
        content: String,
    },
    ThinkingStart {
        content_index: usize,
    },
    ThinkingDelta {
        content_index: usize,
        delta: String,
    },
    ThinkingEnd {
        content_index: usize,
        content: String,
    },
    ToolcallStart {
        content_index: usize,
        id: String,
        tool_name: String,
    },
    ToolcallEnd {
        content_index: usize,
        tool_call: Option<ContentBlock>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "method", rename_all_fields = "camelCase")]
pub enum ExtensionUiRequest {
    #[serde(rename = "select")]
    Select {
        id: String,
        title: String,
        #[serde(default)]
        options: Vec<String>,
    },
    #[serde(rename = "confirm")]
    Confirm {
        id: String,
        title: String,
        message: Option<String>,
    },
    #[serde(rename = "input")]
    Input {
        id: String,
        title: String,
        placeholder: Option<String>,
    },
    #[serde(rename = "editor")]
    Editor {
        id: String,
        title: String,
        prefill: Option<String>,
    },
    #[serde(rename = "notify")]
    Notify {
        message: String,
        notify_type: Option<String>,
    },
    #[serde(rename = "setStatus")]
    SetStatus {
        status_key: String,
        status_text: Option<String>,
    },
    #[serde(rename = "set_editor_text")]
    SetEditorText { text: String },
    #[serde(other)]
    Other,
}

/// One model from `get_available_models` / `get_state`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PiModel {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub provider: String,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub reasoning: bool,
}

impl PiModel {
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.id.clone())
    }

    pub fn context_label(&self) -> Option<String> {
        let tokens = self.context_window?;
        Some(if tokens >= 1_000_000 {
            format!("{}M", tokens / 1_000_000)
        } else {
            format!("{}K", tokens / 1_000)
        })
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PiState {
    pub model: Option<PiModel>,
    #[serde(default)]
    pub is_streaming: bool,
    pub session_file: Option<String>,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub thinking_level: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub tokens: Option<u64>,
    pub context_window: Option<u64>,
    pub percent: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> PiRecord {
        serde_json::from_str(line).unwrap()
    }

    #[test]
    fn parses_text_delta() {
        let record = parse(
            r#"{"type":"message_update","usage":{},"assistantMessageEvent":{"type":"text_delta","contentIndex":2,"delta":"Hi"}}"#,
        );
        let PiRecord::MessageUpdate {
            assistant_message_event:
                AssistantMessageEvent::TextDelta {
                    content_index,
                    delta,
                },
        } = record
        else {
            panic!("unexpected {record:?}");
        };
        assert_eq!((content_index, delta.as_str()), (2, "Hi"));
    }

    #[test]
    fn parses_extension_ui_select() {
        let record = parse(
            r#"{"type":"extension_ui_request","id":"u1","method":"select","title":"Allow?","options":["Allow","Block"],"timeout":10}"#,
        );
        let PiRecord::ExtensionUiRequest(ExtensionUiRequest::Select { id, title, options }) =
            record
        else {
            panic!("unexpected {record:?}");
        };
        assert_eq!(
            (id.as_str(), title.as_str(), options),
            ("u1", "Allow?", vec!["Allow".into(), "Block".into()])
        );
    }

    #[test]
    fn parses_user_and_tool_messages() {
        let PiRecord::MessageEnd {
            message: AgentMessage::User { content },
        } = parse(
            r#"{"type":"message_end","message":{"role":"user","content":"hello","timestamp":1}}"#,
        )
        else {
            panic!("expected user message");
        };
        assert_eq!(content.text(), "hello");

        let PiRecord::MessageEnd {
            message:
                AgentMessage::ToolResult {
                    tool_call_id,
                    is_error,
                    ..
                },
        } = parse(
            r#"{"type":"message_end","message":{"role":"toolResult","toolCallId":"c1","toolName":"bash","content":[{"type":"text","text":"ok"}],"isError":true,"timestamp":1}}"#,
        )
        else {
            panic!("expected tool result");
        };
        assert_eq!((tool_call_id.as_str(), is_error), ("c1", true));
    }

    #[test]
    fn unknown_records_fall_through() {
        assert!(matches!(parse(r#"{"type":"turn_start"}"#), PiRecord::Other));
        let PiRecord::QueueUpdate {
            steering,
            follow_up,
        } = parse(r#"{"type":"queue_update","steering":["a"],"followUp":["b","c"]}"#)
        else {
            panic!("expected queue update");
        };
        assert_eq!((steering.len(), follow_up.len()), (1, 2));
        assert!(matches!(
            parse(r#"{"type":"message_start","message":{"role":"bashExecution","command":"ls"}}"#),
            PiRecord::MessageStart {
                message: AgentMessage::Other
            }
        ));
    }
}
