//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]` / `JsValue`) for the built-in AI
//! assistant settings, credentials, provider probes, sessions, streaming events, and image picker.
//!
//! Defined in `xcpc-app` so `xcpc-agent` stays free of `nsh-core` while constructing and
//! returning native NSH DTOs directly.

use std::collections::BTreeMap;

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};

#[cfg(feature = "nsh")]
use crate::types::{read_opt_field, write_opt_field};

#[cfg(feature = "nsh")]
fn read_req_field<T: JsValue>(obj: JsIn<'_>, key: &str) -> Result<T, PropError> {
    let field = obj.field(key)?;
    T::from_js(field.get()).map_err(|e| PropError(format!("`{key}`: {e}")))
}

#[cfg(feature = "nsh")]
fn write_req_field<T: JsValue>(
    host: &dyn JsHost,
    obj: nsh_core::element::JsRaw,
    key: &str,
    val: &T,
) -> Result<(), PropError> {
    host.set_field(obj, key, val.to_js(host)?.into_raw())
}

// ---- AI Settings & Provider Probes -----------------------------------------------------

/// Per-model entry under a provider in `ai.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiModelConfigJs {
    pub id: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub vision: bool,
    /// `"default" | "none" | "low" | "medium" | "high"`.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub reasoning_effort: Option<String>,
}

/// Provider entry in `ai.toml`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiProviderConfigJs {
    pub id: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub name: String,
    /// `"chat-completions" | "responses"`.
    pub protocol: String,
    pub base_url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub api_key_env: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub headers: Option<BTreeMap<String, String>>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub temperature: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub models: Vec<AiModelConfigJs>,
}

/// Top-level `ai.toml` configuration.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiConfigJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub default_provider: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub default_model: Option<String>,
    pub max_tool_steps: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub proxy: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub providers: Vec<AiProviderConfigJs>,
}

/// Per-provider credential status (never contains raw API keys).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiProviderCredentialStatusJs {
    pub has_api_key: bool,
    /// `"env" | "keyring" | "fallback_file" | "none"`.
    pub source: String,
}

/// Built-in provider preset metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiProviderPresetJs {
    pub id: String,
    pub name: String,
    /// `"chat-completions" | "responses"`.
    pub protocol: String,
    pub base_url: String,
    pub requires_api_key: bool,
}

/// Snapshot returned by `ai_get_settings_async` and `ai_save_config_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSettingsSnapshotJs {
    pub config: AiConfigJs,
    pub config_path: String,
    pub credentials: BTreeMap<String, AiProviderCredentialStatusJs>,
    pub fallback_credentials_path: String,
    pub using_fallback_credentials: bool,
    pub presets: Vec<AiProviderPresetJs>,
}

/// Result of `ai_get_settings_async` and `ai_save_config_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSettingsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub snapshot: Option<AiSettingsSnapshotJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiSettingsResultJs {
    pub fn ok(snapshot: AiSettingsSnapshotJs) -> Self {
        Self {
            ok: true,
            snapshot: Some(snapshot),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            snapshot: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Payload returned by `ai_set_api_key_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSetApiKeyResponseJs {
    pub provider_id: String,
    pub has_api_key: bool,
    /// `"keyring" | "fallback_file" | "none"`.
    pub backend: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub fallback_path: Option<String>,
}

/// Result of `ai_set_api_key_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSetApiKeyResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<AiSetApiKeyResponseJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiSetApiKeyResultJs {
    pub fn ok(data: AiSetApiKeyResponseJs) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Request payload for `ai_test_connection_async` and `ai_fetch_models_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiProbeRequestJs {
    pub provider_id: String,
    pub protocol: String,
    pub base_url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub api_key_override: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub api_key_env: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub proxy: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub headers: Option<BTreeMap<String, String>>,
}

/// Connection probe payload returned by `ai_test_connection_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiConnectionTestResponseJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub status: Option<u32>,
    pub latency_ms: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub model_count: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error_code: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of `ai_test_connection_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiConnectionTestResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<AiConnectionTestResponseJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiConnectionTestResultJs {
    pub fn ok(data: AiConnectionTestResponseJs) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Model entry returned by `ai_fetch_models_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiFetchedModelJs {
    pub id: String,
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub owned_by: Option<String>,
    pub vision: bool,
}

/// Result of `ai_fetch_models_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiFetchModelsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub models: Vec<AiFetchedModelJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiFetchModelsResultJs {
    pub fn ok(models: Vec<AiFetchedModelJs>) -> Self {
        Self {
            ok: true,
            models,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            models: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- AI Sessions, Skills, Files, Streaming & Image Picker ------------------------------

/// Summary of one AI chat session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSessionSummaryJs {
    pub session_id: String,
    pub bucket_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub provider_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub model_id: Option<String>,
}

/// Result of `ai_list_sessions_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSessionListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub sessions: Vec<AiSessionSummaryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiSessionListResultJs {
    pub fn ok(sessions: Vec<AiSessionSummaryJs>) -> Self {
        Self {
            ok: true,
            sessions,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            sessions: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `ai_create_session_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSessionSummaryResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub session: Option<AiSessionSummaryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiSessionSummaryResultJs {
    pub fn ok(session: AiSessionSummaryJs) -> Self {
        Self {
            ok: true,
            session: Some(session),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            session: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Content-addressed image blob reference inside a session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiBlobRefJs {
    pub sha256: String,
    pub ext: String,
    pub mime: String,
    pub rel_path: String,
}

/// Silent snapshot of the object currently focused in the left main window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiActiveViewContextJs {
    pub kind: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_code: Option<String>,
}

/// Stored tool call inside an assistant message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiStoredToolCallJs {
    pub id: String,
    pub name: String,
    pub arguments_json: String,
}

/// One persisted event in a session JSONL record.
#[derive(Debug, Clone, PartialEq)]
pub enum AiSessionEventJs {
    Header {
        session_id: String,
        bucket_id: String,
        title: String,
        created_at: String,
        provider_id: Option<String>,
        model_id: Option<String>,
    },
    UserMessage {
        id: String,
        text: String,
        images: Vec<AiBlobRefJs>,
        view_context: Option<AiActiveViewContextJs>,
        created_at: String,
    },
    AssistantMessage {
        id: String,
        text: String,
        thinking: Option<String>,
        encrypted_content: Option<String>,
        tool_calls: Vec<AiStoredToolCallJs>,
        created_at: String,
    },
    ToolResult {
        tool_call_id: String,
        name: String,
        output: String,
        blob: Option<AiBlobRefJs>,
        duration_ms: f64,
        is_error: bool,
        created_at: String,
    },
    Usage {
        input_tokens: f64,
        output_tokens: f64,
        duration_ms: f64,
        created_at: String,
    },
    CompactCheckpoint {
        summary: String,
        created_at: String,
    },
}

#[cfg(feature = "nsh")]
impl JsValue for AiSessionEventJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("AiSessionEventJs", |types| {
            let blob_ty = AiBlobRefJs::ts_type(types);
            let view_ty = AiActiveViewContextJs::ts_type(types);
            let tc_ty = AiStoredToolCallJs::ts_type(types);
            format!(
                "export type AiSessionEventJs =\n  \
  | {{ type: \"header\"; sessionId: string; bucketId: string; title: string; createdAt: string; providerId?: string; modelId?: string }}\n  \
  | {{ type: \"user_message\"; id: string; text: string; images?: {blob_ty}[]; viewContext?: {view_ty}; createdAt: string }}\n  \
  | {{ type: \"assistant_message\"; id: string; text: string; thinking?: string; encryptedContent?: string; toolCalls?: {tc_ty}[]; createdAt: string }}\n  \
  | {{ type: \"tool_result\"; toolCallId: string; name: string; output: string; blob?: {blob_ty}; durationMs: number; isError: boolean; createdAt: string }}\n  \
  | {{ type: \"usage\"; inputTokens: number; outputTokens: number; durationMs: number; createdAt: string }}\n  \
  | {{ type: \"compact_checkpoint\"; summary: string; createdAt: string }};"
            )
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an AiSessionEventJs object"));
        }
        let kind: String = read_req_field(value, "type")?;
        match kind.as_str() {
            "header" => Ok(Self::Header {
                session_id: read_req_field(value, "sessionId")?,
                bucket_id: read_req_field(value, "bucketId")?,
                title: read_req_field(value, "title")?,
                created_at: read_req_field(value, "createdAt")?,
                provider_id: read_opt_field(value, "providerId")?,
                model_id: read_opt_field(value, "modelId")?,
            }),
            "user_message" => Ok(Self::UserMessage {
                id: read_req_field(value, "id")?,
                text: read_req_field(value, "text")?,
                images: read_opt_field(value, "images")?.unwrap_or_default(),
                view_context: read_opt_field(value, "viewContext")?,
                created_at: read_req_field(value, "createdAt")?,
            }),
            "assistant_message" => Ok(Self::AssistantMessage {
                id: read_req_field(value, "id")?,
                text: read_req_field(value, "text")?,
                thinking: read_opt_field(value, "thinking")?,
                encrypted_content: read_opt_field(value, "encryptedContent")?,
                tool_calls: read_opt_field(value, "toolCalls")?.unwrap_or_default(),
                created_at: read_req_field(value, "createdAt")?,
            }),
            "tool_result" => Ok(Self::ToolResult {
                tool_call_id: read_req_field(value, "toolCallId")?,
                name: read_req_field(value, "name")?,
                output: read_req_field(value, "output")?,
                blob: read_opt_field(value, "blob")?,
                duration_ms: read_req_field(value, "durationMs")?,
                is_error: read_req_field(value, "isError")?,
                created_at: read_req_field(value, "createdAt")?,
            }),
            "usage" => Ok(Self::Usage {
                input_tokens: read_req_field(value, "inputTokens")?,
                output_tokens: read_req_field(value, "outputTokens")?,
                duration_ms: read_req_field(value, "durationMs")?,
                created_at: read_req_field(value, "createdAt")?,
            }),
            "compact_checkpoint" => Ok(Self::CompactCheckpoint {
                summary: read_req_field(value, "summary")?,
                created_at: read_req_field(value, "createdAt")?,
            }),
            other => Err(PropError(format!(
                "unknown AiSessionEventJs type: {other:?}"
            ))),
        }
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        match self {
            Self::Header {
                session_id,
                bucket_id,
                title,
                created_at,
                provider_id,
                model_id,
            } => {
                write_req_field(host, obj, "type", &"header".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "bucketId", bucket_id)?;
                write_req_field(host, obj, "title", title)?;
                write_req_field(host, obj, "createdAt", created_at)?;
                write_opt_field(host, obj, "providerId", provider_id)?;
                write_opt_field(host, obj, "modelId", model_id)?;
            }
            Self::UserMessage {
                id,
                text,
                images,
                view_context,
                created_at,
            } => {
                write_req_field(host, obj, "type", &"user_message".to_owned())?;
                write_req_field(host, obj, "id", id)?;
                write_req_field(host, obj, "text", text)?;
                if !images.is_empty() {
                    write_req_field(host, obj, "images", images)?;
                }
                write_opt_field(host, obj, "viewContext", view_context)?;
                write_req_field(host, obj, "createdAt", created_at)?;
            }
            Self::AssistantMessage {
                id,
                text,
                thinking,
                encrypted_content,
                tool_calls,
                created_at,
            } => {
                write_req_field(host, obj, "type", &"assistant_message".to_owned())?;
                write_req_field(host, obj, "id", id)?;
                write_req_field(host, obj, "text", text)?;
                write_opt_field(host, obj, "thinking", thinking)?;
                write_opt_field(host, obj, "encryptedContent", encrypted_content)?;
                if !tool_calls.is_empty() {
                    write_req_field(host, obj, "toolCalls", tool_calls)?;
                }
                write_req_field(host, obj, "createdAt", created_at)?;
            }
            Self::ToolResult {
                tool_call_id,
                name,
                output,
                blob,
                duration_ms,
                is_error,
                created_at,
            } => {
                write_req_field(host, obj, "type", &"tool_result".to_owned())?;
                write_req_field(host, obj, "toolCallId", tool_call_id)?;
                write_req_field(host, obj, "name", name)?;
                write_req_field(host, obj, "output", output)?;
                write_opt_field(host, obj, "blob", blob)?;
                write_req_field(host, obj, "durationMs", duration_ms)?;
                write_req_field(host, obj, "isError", is_error)?;
                write_req_field(host, obj, "createdAt", created_at)?;
            }
            Self::Usage {
                input_tokens,
                output_tokens,
                duration_ms,
                created_at,
            } => {
                write_req_field(host, obj, "type", &"usage".to_owned())?;
                write_req_field(host, obj, "inputTokens", input_tokens)?;
                write_req_field(host, obj, "outputTokens", output_tokens)?;
                write_req_field(host, obj, "durationMs", duration_ms)?;
                write_req_field(host, obj, "createdAt", created_at)?;
            }
            Self::CompactCheckpoint {
                summary,
                created_at,
            } => {
                write_req_field(host, obj, "type", &"compact_checkpoint".to_owned())?;
                write_req_field(host, obj, "summary", summary)?;
                write_req_field(host, obj, "createdAt", created_at)?;
            }
        }
        Ok(owned)
    }
}

/// Persisted session record (`summary` + `events`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSessionRecordJs {
    pub summary: AiSessionSummaryJs,
    pub events: Vec<AiSessionEventJs>,
}

/// Loaded session record plus resolved `data:<mime>;base64,...` image blobs.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiLoadedSessionPayloadJs {
    pub record: AiSessionRecordJs,
    pub blobs: BTreeMap<String, String>,
}

/// Result of `ai_load_session_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiLoadedSessionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<AiLoadedSessionPayloadJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiLoadedSessionResultJs {
    pub fn ok(data: AiLoadedSessionPayloadJs) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `ai_delete_session_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiDeleteSessionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub deleted: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiDeleteSessionResultJs {
    pub fn ok() -> Self {
        Self {
            ok: true,
            deleted: true,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            deleted: false,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Available AI skill entry for the `/` slash menu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSkillSummaryJs {
    pub name: String,
    pub description: String,
    pub tier: String,
}

/// Result of `ai_list_skills_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiSkillListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub skills: Vec<AiSkillSummaryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiSkillListResultJs {
    pub fn ok(skills: Vec<AiSkillSummaryJs>) -> Self {
        Self {
            ok: true,
            skills,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            skills: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `ai_list_files_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiFileListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub files: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiFileListResultJs {
    pub fn ok(files: Vec<String>) -> Self {
        Self {
            ok: true,
            files,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            files: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Incoming base64 image attachment from the AI composer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiIncomingImageJs {
    pub mime_type: String,
    pub data_base64: String,
}

/// Request payload for `ai_start_turn_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiStartTurnRequestJs {
    pub session_id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub user_text: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub images: Vec<AiIncomingImageJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub edit_message_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub mode: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub provider_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub model_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub reasoning_effort: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub active_view: Option<AiActiveViewContextJs>,
}

/// Result of `ai_start_turn_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiStartTurnResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub session_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiStartTurnResultJs {
    pub fn ok(session_id: String) -> Self {
        Self {
            ok: true,
            session_id: Some(session_id),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            session_id: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Streaming event returned by `ai_next_event_async`.
#[derive(Debug, Clone, PartialEq)]
pub enum AiDesktopEventJs {
    ThinkingDelta {
        session_id: String,
        delta: String,
    },
    TextDelta {
        session_id: String,
        delta: String,
    },
    ToolCallStart {
        session_id: String,
        id: String,
        name: String,
    },
    ToolCallArgsDelta {
        session_id: String,
        id: String,
        delta: String,
    },
    ToolExecStart {
        session_id: String,
        id: String,
        name: String,
        args_json: String,
    },
    ToolExecFinish {
        session_id: String,
        id: String,
        name: String,
        ok: bool,
        output_text: String,
        duration_ms: f64,
        image_data_uri: Option<String>,
    },
    Usage {
        session_id: String,
        input_tokens: f64,
        output_tokens: f64,
    },
    TurnComplete {
        session_id: String,
        steps_executed: u32,
        paused_at_step_limit: bool,
        cancelled: bool,
        duration_ms: f64,
        input_tokens: f64,
        output_tokens: f64,
    },
    Error {
        session_id: String,
        code: String,
        message: String,
    },
}

#[cfg(feature = "nsh")]
impl JsValue for AiDesktopEventJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("AiDesktopEventJs", |_| {
            "export type AiDesktopEventJs =\n  \
  | { type: \"thinking_delta\"; sessionId: string; delta: string }\n  \
  | { type: \"text_delta\"; sessionId: string; delta: string }\n  \
  | { type: \"tool_call_start\"; sessionId: string; id: string; name: string }\n  \
  | { type: \"tool_call_args_delta\"; sessionId: string; id: string; delta: string }\n  \
  | { type: \"tool_exec_start\"; sessionId: string; id: string; name: string; argsJson: string }\n  \
  | { type: \"tool_exec_finish\"; sessionId: string; id: string; name: string; ok: boolean; outputText: string; durationMs: number; imageDataUri?: string }\n  \
  | { type: \"usage\"; sessionId: string; inputTokens: number; outputTokens: number }\n  \
  | { type: \"turn_complete\"; sessionId: string; stepsExecuted: number; pausedAtStepLimit: boolean; cancelled: boolean; durationMs: number; inputTokens: number; outputTokens: number }\n  \
  | { type: \"error\"; sessionId: string; code?: string; message: string };"
                .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an AiDesktopEventJs object"));
        }
        let kind: String = read_req_field(value, "type")?;
        match kind.as_str() {
            "thinking_delta" => Ok(Self::ThinkingDelta {
                session_id: read_req_field(value, "sessionId")?,
                delta: read_req_field(value, "delta")?,
            }),
            "text_delta" => Ok(Self::TextDelta {
                session_id: read_req_field(value, "sessionId")?,
                delta: read_req_field(value, "delta")?,
            }),
            "tool_call_start" => Ok(Self::ToolCallStart {
                session_id: read_req_field(value, "sessionId")?,
                id: read_req_field(value, "id")?,
                name: read_req_field(value, "name")?,
            }),
            "tool_call_args_delta" => Ok(Self::ToolCallArgsDelta {
                session_id: read_req_field(value, "sessionId")?,
                id: read_req_field(value, "id")?,
                delta: read_req_field(value, "delta")?,
            }),
            "tool_exec_start" => Ok(Self::ToolExecStart {
                session_id: read_req_field(value, "sessionId")?,
                id: read_req_field(value, "id")?,
                name: read_req_field(value, "name")?,
                args_json: read_req_field(value, "argsJson")?,
            }),
            "tool_exec_finish" => Ok(Self::ToolExecFinish {
                session_id: read_req_field(value, "sessionId")?,
                id: read_req_field(value, "id")?,
                name: read_req_field(value, "name")?,
                ok: read_req_field(value, "ok")?,
                output_text: read_req_field(value, "outputText")?,
                duration_ms: read_req_field(value, "durationMs")?,
                image_data_uri: read_opt_field(value, "imageDataUri")?,
            }),
            "usage" => Ok(Self::Usage {
                session_id: read_req_field(value, "sessionId")?,
                input_tokens: read_req_field(value, "inputTokens")?,
                output_tokens: read_req_field(value, "outputTokens")?,
            }),
            "turn_complete" => Ok(Self::TurnComplete {
                session_id: read_req_field(value, "sessionId")?,
                steps_executed: read_req_field(value, "stepsExecuted")?,
                paused_at_step_limit: read_req_field(value, "pausedAtStepLimit")?,
                cancelled: read_req_field(value, "cancelled")?,
                duration_ms: read_req_field(value, "durationMs")?,
                input_tokens: read_req_field(value, "inputTokens")?,
                output_tokens: read_req_field(value, "outputTokens")?,
            }),
            "error" => Ok(Self::Error {
                session_id: read_req_field(value, "sessionId")?,
                code: read_opt_field::<String>(value, "code")?.unwrap_or_default(),
                message: read_req_field(value, "message")?,
            }),
            other => Err(PropError(format!(
                "unknown AiDesktopEventJs type: {other:?}"
            ))),
        }
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        match self {
            Self::ThinkingDelta { session_id, delta } => {
                write_req_field(host, obj, "type", &"thinking_delta".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "delta", delta)?;
            }
            Self::TextDelta { session_id, delta } => {
                write_req_field(host, obj, "type", &"text_delta".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "delta", delta)?;
            }
            Self::ToolCallStart {
                session_id,
                id,
                name,
            } => {
                write_req_field(host, obj, "type", &"tool_call_start".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "id", id)?;
                write_req_field(host, obj, "name", name)?;
            }
            Self::ToolCallArgsDelta {
                session_id,
                id,
                delta,
            } => {
                write_req_field(host, obj, "type", &"tool_call_args_delta".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "id", id)?;
                write_req_field(host, obj, "delta", delta)?;
            }
            Self::ToolExecStart {
                session_id,
                id,
                name,
                args_json,
            } => {
                write_req_field(host, obj, "type", &"tool_exec_start".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "id", id)?;
                write_req_field(host, obj, "name", name)?;
                write_req_field(host, obj, "argsJson", args_json)?;
            }
            Self::ToolExecFinish {
                session_id,
                id,
                name,
                ok,
                output_text,
                duration_ms,
                image_data_uri,
            } => {
                write_req_field(host, obj, "type", &"tool_exec_finish".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "id", id)?;
                write_req_field(host, obj, "name", name)?;
                write_req_field(host, obj, "ok", ok)?;
                write_req_field(host, obj, "outputText", output_text)?;
                write_req_field(host, obj, "durationMs", duration_ms)?;
                write_opt_field(host, obj, "imageDataUri", image_data_uri)?;
            }
            Self::Usage {
                session_id,
                input_tokens,
                output_tokens,
            } => {
                write_req_field(host, obj, "type", &"usage".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "inputTokens", input_tokens)?;
                write_req_field(host, obj, "outputTokens", output_tokens)?;
            }
            Self::TurnComplete {
                session_id,
                steps_executed,
                paused_at_step_limit,
                cancelled,
                duration_ms,
                input_tokens,
                output_tokens,
            } => {
                write_req_field(host, obj, "type", &"turn_complete".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                write_req_field(host, obj, "stepsExecuted", steps_executed)?;
                write_req_field(host, obj, "pausedAtStepLimit", paused_at_step_limit)?;
                write_req_field(host, obj, "cancelled", cancelled)?;
                write_req_field(host, obj, "durationMs", duration_ms)?;
                write_req_field(host, obj, "inputTokens", input_tokens)?;
                write_req_field(host, obj, "outputTokens", output_tokens)?;
            }
            Self::Error {
                session_id,
                code,
                message,
            } => {
                write_req_field(host, obj, "type", &"error".to_owned())?;
                write_req_field(host, obj, "sessionId", session_id)?;
                if !code.is_empty() {
                    write_req_field(host, obj, "code", code)?;
                }
                write_req_field(host, obj, "message", message)?;
            }
        }
        Ok(owned)
    }
}

/// Request payload for `ai_compact_session_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiCompactSessionRequestJs {
    pub session_id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub provider_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub model_id: Option<String>,
}

/// Result of `ai_compact_session_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiCompactSessionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub summary: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub created_at: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiCompactSessionResultJs {
    pub fn ok(summary: String, created_at: String) -> Self {
        Self {
            ok: true,
            summary: Some(summary),
            created_at: Some(created_at),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            summary: None,
            created_at: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `ai_pick_image_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AiPickImageResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub cancelled: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub mime_type: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data_base64: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AiPickImageResultJs {
    pub fn cancelled() -> Self {
        Self {
            ok: true,
            cancelled: true,
            ..Default::default()
        }
    }

    pub fn ok(name: String, mime_type: String, data_base64: String) -> Self {
        Self {
            ok: true,
            cancelled: false,
            name: Some(name),
            mime_type: Some(mime_type),
            data_base64: Some(data_base64),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            cancelled: false,
            name: None,
            mime_type: None,
            data_base64: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}
