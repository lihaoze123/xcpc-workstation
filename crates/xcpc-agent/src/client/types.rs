//! Core types for the async dual-protocol streaming client and Agent Runner.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

/// Wire protocol used to talk to an AI provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientProtocol {
    #[serde(rename = "chat-completions")]
    ChatCompletions,
    #[serde(rename = "responses")]
    Responses,
}

/// Optional reasoning effort level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientReasoningEffort {
    #[default]
    #[serde(rename = "default")]
    Default,
    #[serde(rename = "none")]
    None,
    #[serde(rename = "low")]
    Low,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "high")]
    High,
}

impl ClientReasoningEffort {
    /// Returns the wire string when explicitly configured, or `None` for `Default`
    /// (so non-reasoning models receive no reasoning parameter).
    pub fn as_api_str(&self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::None => Some("none"),
            Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High => Some("high"),
        }
    }
}

/// Token usage reported by the provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens: Option<u64>,
}

impl Usage {
    pub fn accumulate(&mut self, other: &Usage) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
        if let Some(r) = other.reasoning_tokens {
            self.reasoning_tokens = Some(self.reasoning_tokens.unwrap_or(0).saturating_add(r));
        }
        if let Some(c) = other.cached_input_tokens {
            self.cached_input_tokens =
                Some(self.cached_input_tokens.unwrap_or(0).saturating_add(c));
        }
    }
}

/// Base64-encoded image attachment (e.g. from user upload or `render_page_png`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageAttachment {
    pub mime_type: String,
    pub data_base64: String,
}

impl ImageAttachment {
    pub fn new(mime_type: impl Into<String>, data_base64: impl Into<String>) -> Self {
        Self {
            mime_type: mime_type.into(),
            data_base64: data_base64.into(),
        }
    }

    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime_type, self.data_base64)
    }
}

/// Role of a conversation message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

/// Individual content part within a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text { text: String },
    ImageBase64 { mime_type: String, data: String },
}

impl ContentPart {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    pub fn image_base64(mime_type: impl Into<String>, data: impl Into<String>) -> Self {
        Self::ImageBase64 {
            mime_type: mime_type.into(),
            data: data.into(),
        }
    }
}

/// A function/tool call emitted by the assistant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments_json: String,
    /// Provider-specific extra metadata (e.g., Gemini `tool_calls[*].extra_content`
    /// thought signature) preserved verbatim and round-tripped in history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_content: Option<Value>,
}

/// Tool schema definition passed to the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// Preserved reasoning state on an assistant message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReasoningBlob {
    /// Optional provider item id (Responses API `reasoning` item id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Plaintext reasoning content (DeepSeek `reasoning_content` or Responses summary text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Opaque encrypted reasoning payload (Responses API `encrypted_content` with `store: false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_content: Option<String>,
}

impl ReasoningBlob {
    pub fn is_empty(&self) -> bool {
        self.id.is_none()
            && self.summary.as_deref().unwrap_or("").is_empty()
            && self.encrypted_content.as_deref().unwrap_or("").is_empty()
    }
}

/// Protocol-agnostic conversation message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: MessageRole,
    #[serde(default)]
    pub content: Vec<ContentPart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningBlob>,
}

impl Message {
    pub fn system(text: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: vec![ContentPart::text(text)],
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            reasoning: None,
        }
    }

    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: vec![ContentPart::text(text)],
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            reasoning: None,
        }
    }

    pub fn user_parts(parts: Vec<ContentPart>) -> Self {
        Self {
            role: MessageRole::User,
            content: parts,
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            reasoning: None,
        }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        let s = text.into();
        let content = if s.is_empty() {
            Vec::new()
        } else {
            vec![ContentPart::text(s)]
        };
        Self {
            role: MessageRole::Assistant,
            content,
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            reasoning: None,
        }
    }

    pub fn tool_result(
        tool_call_id: impl Into<String>,
        tool_name: Option<String>,
        text: impl Into<String>,
        images: Vec<ImageAttachment>,
    ) -> Self {
        let mut content = vec![ContentPart::text(text)];
        for img in images {
            content.push(ContentPart::image_base64(img.mime_type, img.data_base64));
        }
        Self {
            role: MessageRole::Tool,
            content,
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
            tool_name,
            reasoning: None,
        }
    }

    /// Concatenates all text parts of this message.
    pub fn text_content(&self) -> String {
        let mut out = String::new();
        for part in &self.content {
            if let ContentPart::Text { text } = part {
                if !out.is_empty() && !text.is_empty() {
                    out.push('\n');
                }
                out.push_str(text);
            }
        }
        out
    }

    /// Returns all image parts in this message.
    pub fn images(&self) -> Vec<ImageAttachment> {
        self.content
            .iter()
            .filter_map(|part| match part {
                ContentPart::ImageBase64 { mime_type, data } => Some(ImageAttachment {
                    mime_type: mime_type.clone(),
                    data_base64: data.clone(),
                }),
                ContentPart::Text { .. } => None,
            })
            .collect()
    }
}

/// Normalized streaming event emitted by the client and Agent Runner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentStreamEvent {
    ThinkingDelta {
        text: String,
    },
    TextDelta {
        text: String,
    },
    ToolCallStart {
        id: String,
        name: String,
    },
    ToolCallArgsDelta {
        id: String,
        delta: String,
    },
    ToolExecStart {
        id: String,
        name: String,
        arguments: Value,
    },
    ToolExecFinish {
        id: String,
        name: String,
        ok: bool,
        duration_ms: u64,
        output_text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<ImageAttachment>,
    },
    Usage {
        usage: Usage,
    },
    TurnComplete {
        assistant_message: Option<Message>,
        steps_executed: usize,
        paused_at_step_limit: bool,
        cancelled: bool,
        total_usage: Usage,
        duration_ms: u64,
    },
    Error {
        message: String,
    },
}

/// Configuration for a single provider/model request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientConfig {
    pub protocol: ClientProtocol,
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    pub model: String,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub reasoning_effort: ClientReasoningEffort,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default = "default_connect_timeout_secs")]
    pub connect_timeout_secs: u64,
    #[serde(default = "default_stall_timeout_secs")]
    pub stall_timeout_secs: u64,
}

pub const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 15;
pub const DEFAULT_STALL_TIMEOUT_SECS: u64 = 180;

fn default_connect_timeout_secs() -> u64 {
    DEFAULT_CONNECT_TIMEOUT_SECS
}

fn default_stall_timeout_secs() -> u64 {
    DEFAULT_STALL_TIMEOUT_SECS
}

impl ClientConfig {
    pub fn new(
        protocol: ClientProtocol,
        base_url: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            protocol,
            base_url: base_url.into(),
            api_key: None,
            model: model.into(),
            vision: false,
            reasoning_effort: ClientReasoningEffort::Default,
            proxy: None,
            headers: BTreeMap::new(),
            temperature: None,
            connect_timeout_secs: DEFAULT_CONNECT_TIMEOUT_SECS,
            stall_timeout_secs: DEFAULT_STALL_TIMEOUT_SECS,
        }
    }

    /// Collects sensitive strings (API key, proxy credentials, auth headers)
    /// that must be redacted from any error messages or logs.
    pub fn secrets_to_redact(&self) -> Vec<String> {
        let mut secrets = Vec::new();
        if let Some(key) = self
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            secrets.push(key.to_string());
        }
        if let Some(proxy) = self
            .proxy
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Ok(parsed) = url::Url::parse(proxy)
        {
            if !parsed.username().is_empty() {
                secrets.push(parsed.username().to_string());
            }
            if let Some(pw) = parsed.password().filter(|s| !s.is_empty()) {
                secrets.push(pw.to_string());
            }
        }
        for (k, v) in &self.headers {
            let lower = k.to_ascii_lowercase();
            if (lower.contains("auth") || lower.contains("key") || lower.contains("token"))
                && !v.trim().is_empty()
            {
                secrets.push(v.trim().to_string());
            }
        }
        secrets
    }
}

/// Cooperative + immediate async cancellation token backed by an `AtomicBool`
/// (for synchronous tool/subprocess cancellation) and `tokio::sync::Notify`
/// (for 0ms `tokio::select!` wakeup during silent streaming waits).
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self {
            cancelled: flag,
            notify: Arc::new(Notify::new()),
        }
    }

    /// Marks the token cancelled and immediately wakes all async waiters.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Returns the underlying `Arc<AtomicBool>` for synchronous tool/judge cancellation.
    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    /// Resolves immediately if already cancelled, otherwise sleeps until `cancel()` is called.
    pub async fn notified(&self) {
        let notified = self.notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

/// Model entry returned by `GET {base_url}/models`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
}

/// Result of `test_connection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionTestResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    pub latency_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Completed result of a single streaming model invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamResponse {
    pub message: Message,
    pub usage: Usage,
    pub finish_reason: Option<String>,
}

/// Errors returned by the streaming client and Agent Runner.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("stream stalled: {0}")]
    Timeout(String),
    #[error("cancelled")]
    Cancelled,
    #[error("another agent turn is already running")]
    Busy,
}

impl ClientError {
    /// Returns a stable machine-readable error code for UI localization and recovery actions.
    pub fn error_code(&self) -> &'static str {
        match self {
            Self::Http {
                status: 401 | 403, ..
            } => "auth",
            Self::Http { status: 404, .. } => "not_found",
            Self::Http { status: 429, .. } => "rate_limit",
            Self::Http {
                status: 408 | 504, ..
            } => "timeout",
            Self::Http { .. } => "http",
            Self::Network(_) => "network",
            Self::Timeout(_) => "timeout",
            Self::InvalidConfig(_) => "config",
            Self::Protocol(_) => "protocol",
            Self::Cancelled => "cancelled",
            Self::Busy => "busy",
        }
    }
}
