/// Domain events emitted by the agent during processing.
/// Will be used when event-sourcing is added for conversation replay.
#[derive(Debug)]
#[allow(dead_code)]
pub enum DomainEvent {
    StreamTextChunk { content: String },
    ToolCallRequested { call_id: String, tool: String, args: serde_json::Value },
    ToolCallCompleted { call_id: String, output: String, success: bool },
    AskUserRequested { req_id: String, question: String, options: Vec<String> },
    ConversationCompleted,
    Error { message: String },
    ProgressUpdated { step: u32, total: u32, description: String },
}
