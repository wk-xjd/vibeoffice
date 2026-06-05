use serde::{Deserialize, Serialize};

// === Method names ===

pub const METHOD_CHAT: &str = "agent.chat";
pub const METHOD_STOP: &str = "agent.stop";
pub const METHOD_USER_REPLY: &str = "agent.user_reply";

// Agent -> Gateway notifications
pub const NOTIFY_STREAM_TEXT: &str = "agent.notify.stream_text";
pub const NOTIFY_TOOL_CALL: &str = "agent.notify.tool_call";
pub const NOTIFY_TOOL_RESULT: &str = "agent.notify.tool_result";
pub const NOTIFY_ASK_USER: &str = "agent.notify.ask_user";
pub const NOTIFY_DONE: &str = "agent.notify.done";
pub const NOTIFY_ERROR: &str = "agent.notify.error";
pub const NOTIFY_PROGRESS: &str = "agent.notify.progress";
pub const NOTIFY_REASONING: &str = "agent.notify.reasoning";

// === Request params ===

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatParams {
    pub session_id: String,
    pub message: String,
    #[serde(default)]
    pub llm_base_url: String,
    #[serde(default)]
    pub llm_api_key: String,
    #[serde(default)]
    pub llm_model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<ChatContext>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatContext {
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_properties: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserReplyParams {
    pub req_id: String,
    pub reply: String,
}

// === Notification payloads ===

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamTextPayload {
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallPayload {
    pub call_id: String,
    pub tool_name: String,
    pub args: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResultPayload {
    pub call_id: String,
    pub tool_name: String,
    pub output: String,
    pub success: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskUserPayload {
    pub req_id: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorPayload {
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressPayload {
    pub step: u32,
    pub total: u32,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningPayload {
    pub content: String,
}
