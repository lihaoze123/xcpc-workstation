//! Dual-protocol (OpenAI Chat Completions & Responses API) SSE streaming client
//! and cancellable Agent Runner loop (gated behind `#[cfg(feature = "client")]`).

pub mod chat_completions;
pub mod http;
pub mod responses;
pub mod runner;
pub mod sse;
pub mod types;

#[cfg(test)]
mod tests;

pub use chat_completions::stream_chat_completions;
pub use http::{
    MAX_ERROR_BODY_CHARS, build_http_client, fetch_models, format_error_body, normalize_base_url,
    redact_secrets, test_connection,
};
pub use responses::stream_responses;
pub use runner::{
    AgentRunner, AgentTurnRequest, AgentTurnResult, DEFAULT_MAX_TOOL_STEPS, ToolExecOutput,
    ToolExecutor, compact_conversation, stream_once,
};
pub use sse::{SseEvent, SseParser};
pub use types::{
    AgentStreamEvent, CancelToken, ClientConfig, ClientError, ClientProtocol,
    ClientReasoningEffort, ConnectionTestResult, ContentPart, DEFAULT_CONNECT_TIMEOUT_SECS,
    DEFAULT_STALL_TIMEOUT_SECS, ImageAttachment, Message, MessageRole, ModelInfo, ReasoningBlob,
    StreamResponse, ToolCall, ToolDefinition, Usage,
};
