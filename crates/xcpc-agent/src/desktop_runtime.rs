//! Stateful desktop runtime orchestrating AI sessions, streaming turns, 0ms cancellation,
//! skill/file discovery, and `/compact` summarization for `apps/desktop` (Phase 12C).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use xcpc_app::JsonReportResultJs;
use xcpc_engine::FontOptions;
use xcpc_storage::Workspace;

use crate::bridge::runner_bridge::{WorkspaceToolExecutor, fixed_client_tool_definitions};
use crate::client::{
    AgentRunner, AgentStreamEvent, AgentTurnRequest, CancelToken, ClientConfig, ClientProtocol,
    ClientReasoningEffort, ContentPart, ImageAttachment, Message, MessageRole, ReasoningBlob,
    ToolCall, compact_conversation,
};
use crate::config::{AiConfig, ReasoningEffort, WireProtocol, load_ai_config};
use crate::credentials::AiCredentialStore;
use crate::dispatcher::{ToolDispatcher, tool_group_index};
use crate::primitives::{AgentMode, SandboxConfig};
use crate::session::{
    BlobRef, SessionEvent, SessionRecord, SessionStore, StoredToolCall, effective_events,
    new_message_id,
};
use crate::skills::{
    SkillRegistry, SystemPromptOptions, build_system_prompt, load_workspace_agents_md,
};

const MAX_TOOL_OUTPUT_PERSIST_CHARS: usize = 16_000;

/// Incoming image attachment from the desktop composer (base64 encoded).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingImage {
    pub mime_type: String,
    pub data_base64: String,
}

/// Request payload for starting, continuing, or editing-and-resending a turn.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTurnRequest {
    pub session_id: String,
    #[serde(default)]
    pub user_text: Option<String>,
    #[serde(default)]
    pub images: Vec<IncomingImage>,
    /// When set, truncates the session from this user message ID and replaces it with `user_text`.
    #[serde(default)]
    pub edit_message_id: Option<String>,
    /// `"ask"` or `"agent"`.
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

/// Request payload for `/compact` session summarization.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactSessionRequest {
    pub session_id: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
}

/// Loaded session plus resolved `data:<mime>;base64,...` URIs for all referenced image blobs.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedSessionPayload {
    pub record: SessionRecord,
    pub blobs: BTreeMap<String, String>,
}

/// Event emitted over the async stream to the desktop UI.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesktopAgentEvent {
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
        duration_ms: u64,
        image_data_uri: Option<String>,
    },
    Usage {
        session_id: String,
        input_tokens: u64,
        output_tokens: u64,
    },
    TurnComplete {
        session_id: String,
        steps_executed: usize,
        paused_at_step_limit: bool,
        cancelled: bool,
        duration_ms: u64,
        input_tokens: u64,
        output_tokens: u64,
    },
    Error {
        session_id: String,
        message: String,
    },
}

struct ActiveTurnHandle {
    cancel: CancelToken,
    abort: tokio::task::AbortHandle,
}

/// Shared runtime held by the desktop `Preview` controller.
pub struct DesktopAgentRuntime {
    runner: AgentRunner,
    active_turn: Mutex<Option<ActiveTurnHandle>>,
    events_rx: tokio::sync::Mutex<Option<mpsc::UnboundedReceiver<String>>>,
}

impl Default for DesktopAgentRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopAgentRuntime {
    pub fn new() -> Self {
        Self {
            runner: AgentRunner::new(),
            active_turn: Mutex::new(None),
            events_rx: tokio::sync::Mutex::new(None),
        }
    }

    fn is_turn_active(&self) -> bool {
        self.active_turn
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    /// Cancels any currently running turn immediately (0ms): signals the `CancelToken`
    /// (for subprocesses) AND aborts the spawned tokio task so the event channel closes at once.
    pub fn cancel_active(&self) {
        if let Ok(mut guard) = self.active_turn.lock()
            && let Some(handle) = guard.take()
        {
            handle.cancel.cancel();
            handle.abort.abort();
        }
    }

    /// Awaits the next JSON-encoded [`DesktopAgentEvent`] from the active turn, or `None`
    /// when the turn finishes and the channel closes.
    pub async fn next_event_json(&self) -> Option<String> {
        let mut rx_guard = self.events_rx.lock().await;
        let rx = rx_guard.as_mut()?;
        match rx.recv().await {
            Some(msg) => Some(msg),
            None => {
                *rx_guard = None;
                None
            }
        }
    }

    pub fn list_sessions(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> JsonReportResultJs {
        let Some(dir) = data_dir else {
            return JsonReportResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        match store.list_sessions(workspace_root) {
            Ok(list) => ok_json(&list),
            Err(e) => JsonReportResultJs::err("io", format!("读取会话列表失败：{e}")),
        }
    }

    pub fn create_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        provider_id: Option<&str>,
        model_id: Option<&str>,
    ) -> JsonReportResultJs {
        let Some(dir) = data_dir else {
            return JsonReportResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        match store.create_session(workspace_root, provider_id, model_id) {
            Ok(summary) => ok_json(&summary),
            Err(e) => JsonReportResultJs::err("io", format!("创建会话失败：{e}")),
        }
    }

    pub fn load_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        session_id: &str,
    ) -> JsonReportResultJs {
        let Some(dir) = data_dir else {
            return JsonReportResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        let bucket = match store.ensure_bucket(workspace_root) {
            Ok(b) => b,
            Err(e) => return JsonReportResultJs::err("io", format!("定位会话目录失败：{e}")),
        };
        let record = match store.load_session(&bucket, session_id) {
            Ok(r) => r,
            Err(e) => return JsonReportResultJs::err("io", format!("读取会话失败：{e}")),
        };
        let blobs = collect_session_blobs(&store, &bucket, &record);
        ok_json(&LoadedSessionPayload { record, blobs })
    }

    pub fn delete_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        session_id: &str,
    ) -> JsonReportResultJs {
        let Some(dir) = data_dir else {
            return JsonReportResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        let bucket = match store.ensure_bucket(workspace_root) {
            Ok(b) => b,
            Err(e) => return JsonReportResultJs::err("io", format!("定位会话目录失败：{e}")),
        };
        match store.delete_session(&bucket, session_id) {
            Ok(()) => ok_json(&serde_json::json!({ "deleted": true })),
            Err(e) => JsonReportResultJs::err("io", format!("删除会话失败：{e}")),
        }
    }

    pub fn list_skills(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> JsonReportResultJs {
        let registry = SkillRegistry::discover(workspace_root, data_dir);
        ok_json(&registry.list())
    }

    pub fn list_workspace_files(
        &self,
        workspace_root: Option<&Path>,
        practice_root: Option<&Path>,
        query: &str,
        limit: usize,
    ) -> JsonReportResultJs {
        let q = query.trim().to_lowercase();
        let cap = limit.clamp(1, 50);
        let mut results: Vec<String> = Vec::new();
        if let Some(ws) = workspace_root {
            collect_relative_files(ws, ws, "", &q, cap, &mut results);
        }
        if results.len() < cap
            && let Some(pr) = practice_root
        {
            collect_relative_files(pr, pr, "@practice/", &q, cap, &mut results);
        }
        ok_json(&results)
    }

    /// Starts an asynchronous streaming turn on the tokio runtime and sets up the event channel.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_turn(
        self: &Arc<Self>,
        data_dir: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        practice_root: Option<PathBuf>,
        fonts: FontOptions,
        req_json: String,
    ) -> JsonReportResultJs {
        if self.is_turn_active() {
            return JsonReportResultJs::err("busy", "当前已有正在执行的 AI 回合");
        }
        let Some(dir) = data_dir else {
            return JsonReportResultJs::err("io", "application data directory unavailable");
        };
        let req: StartTurnRequest = match serde_json::from_str(&req_json) {
            Ok(r) => r,
            Err(e) => return JsonReportResultJs::err("invalid_input", format!("无效请求：{e}")),
        };

        let ai_cfg = match load_ai_config(&dir) {
            Ok(c) => c,
            Err(e) => return JsonReportResultJs::err("config", format!("读取 ai.toml 失败：{e}")),
        };
        let (client_cfg, vision_enabled, max_tool_steps) = match resolve_client_config(
            &dir,
            &ai_cfg,
            req.provider_id.as_deref(),
            req.model_id.as_deref(),
            req.reasoning_effort.as_deref(),
        ) {
            Ok(v) => v,
            Err(msg) => return JsonReportResultJs::err("config", msg),
        };

        let store = SessionStore::new(&dir);
        let bucket = match store.ensure_bucket(workspace_root.as_deref()) {
            Ok(b) => b,
            Err(e) => return JsonReportResultJs::err("io", format!("初始化会话目录失败：{e}")),
        };

        // Store attached images as content-hashed blobs.
        let mut blob_refs: Vec<BlobRef> = Vec::new();
        for img in &req.images {
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&img.data_base64)
            else {
                continue;
            };
            if let Ok(bref) = store.store_blob(&bucket, &bytes, &img.mime_type) {
                blob_refs.push(bref);
            }
        }

        // Persist user message (or truncate-and-edit).
        if let Some(edit_id) = req.edit_message_id.as_deref() {
            let new_text = req.user_text.clone().unwrap_or_default();
            if let Err(e) = store.truncate_from_user_message(
                &bucket,
                &req.session_id,
                edit_id,
                new_text,
                blob_refs,
            ) {
                return JsonReportResultJs::err("io", format!("编辑历史消息失败：{e}"));
            }
        } else if let Some(text) = req.user_text.as_deref()
            && (!text.trim().is_empty() || !blob_refs.is_empty())
        {
            let ev = SessionEvent::UserMessage {
                id: new_message_id(),
                text: text.to_owned(),
                images: blob_refs,
                created_at: chrono::Utc::now().to_rfc3339(),
            };
            if let Err(e) = store.append_event(&bucket, &req.session_id, &ev) {
                return JsonReportResultJs::err("io", format!("写入用户消息失败：{e}"));
            }
        }

        // Load effective session history and convert to wire messages.
        let record = match store.load_session(&bucket, &req.session_id) {
            Ok(r) => r,
            Err(e) => return JsonReportResultJs::err("io", format!("读取会话失败：{e}")),
        };
        let history = session_to_messages(&store, &bucket, &record, vision_enabled);

        let mode = match req.mode.as_deref() {
            Some("ask") => AgentMode::Ask,
            _ => AgentMode::Agent,
        };
        let skills = SkillRegistry::discover(workspace_root.as_deref(), Some(&dir));
        let workspace_agents_md = workspace_root
            .as_deref()
            .and_then(|ws| load_workspace_agents_md(ws).ok().flatten())
            .map(|loaded| loaded.content);
        let workspace_label = workspace_root
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(str::to_owned);
        let system_prompt = build_system_prompt(
            &skills,
            &SystemPromptOptions {
                workspace_open: workspace_root.is_some(),
                workspace_label,
                practice_root_enabled: practice_root.is_some(),
                read_only: mode == AgentMode::Ask,
                xcpc_group_index: tool_group_index(),
                workspace_agents_md,
            },
        );

        let dispatcher = workspace_root.as_deref().and_then(|ws_path| {
            Workspace::open(ws_path, mode == AgentMode::Ask)
                .ok()
                .map(|ws| ToolDispatcher::with_fonts(ws, &fonts))
        });

        let executor = Arc::new(WorkspaceToolExecutor::new(
            mode,
            SandboxConfig {
                workspace_root: workspace_root.clone(),
                practice_root,
                vision_enabled,
            },
            skills,
            dispatcher,
        ));

        let (tx, rx) = mpsc::unbounded_channel::<String>();
        {
            let mut rx_slot = self.events_rx.lock().await;
            *rx_slot = Some(rx);
        }

        let cancel = CancelToken::new();
        let cancel_bg = cancel.clone();

        let runtime = Arc::clone(self);
        let session_id = req.session_id.clone();
        let data_dir_bg = dir.clone();
        let bucket_bg = bucket.clone();

        let join_handle = tokio::spawn(async move {
            let mut turn_req = AgentTurnRequest::new(client_cfg, history);
            turn_req.system_prompt = Some(system_prompt);
            turn_req.tools = fixed_client_tool_definitions();
            turn_req.max_tool_steps = max_tool_steps;

            let tx_cb = tx.clone();
            let sid_cb = session_id.clone();
            let res = runtime
                .runner
                .run_turn(turn_req, executor, cancel_bg, move |ev| {
                    if let Some(desktop_ev) = map_stream_event(&sid_cb, ev)
                        && let Ok(line) = serde_json::to_string(&desktop_ev)
                    {
                        let _ = tx_cb.send(line);
                    }
                })
                .await;

            // Clear active turn handle.
            if let Ok(mut c_guard) = runtime.active_turn.lock() {
                *c_guard = None;
            }

            match res {
                Ok(turn_result) => {
                    let store_bg = SessionStore::new(&data_dir_bg);
                    persist_turn_messages(
                        &store_bg,
                        &bucket_bg,
                        &session_id,
                        &turn_result.new_messages,
                    );
                    if turn_result.total_usage.input_tokens > 0
                        || turn_result.total_usage.output_tokens > 0
                    {
                        let _ = store_bg.append_event(
                            &bucket_bg,
                            &session_id,
                            &SessionEvent::Usage {
                                input_tokens: turn_result.total_usage.input_tokens,
                                output_tokens: turn_result.total_usage.output_tokens,
                                duration_ms: turn_result.duration_ms,
                                created_at: chrono::Utc::now().to_rfc3339(),
                            },
                        );
                    }
                    let done = DesktopAgentEvent::TurnComplete {
                        session_id: session_id.clone(),
                        steps_executed: turn_result.steps_executed,
                        paused_at_step_limit: turn_result.paused_at_step_limit,
                        cancelled: turn_result.cancelled,
                        duration_ms: turn_result.duration_ms,
                        input_tokens: turn_result.total_usage.input_tokens,
                        output_tokens: turn_result.total_usage.output_tokens,
                    };
                    if let Ok(line) = serde_json::to_string(&done) {
                        let _ = tx.send(line);
                    }
                }
                Err(e) => {
                    let err_ev = DesktopAgentEvent::Error {
                        session_id: session_id.clone(),
                        message: e.to_string(),
                    };
                    if let Ok(line) = serde_json::to_string(&err_ev) {
                        let _ = tx.send(line);
                    }
                }
            }
        });

        {
            let mut c_guard = self.active_turn.lock().unwrap_or_else(|p| p.into_inner());
            *c_guard = Some(ActiveTurnHandle {
                cancel,
                abort: join_handle.abort_handle(),
            });
        }

        ok_json(&serde_json::json!({ "started": true, "sessionId": req.session_id }))
    }

    /// Summarizes prior conversation via the active model and appends a `CompactCheckpoint`.
    pub async fn compact_session(
        &self,
        data_dir: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        req_json: String,
    ) -> JsonReportResultJs {
        if self.is_turn_active() {
            return JsonReportResultJs::err("busy", "请先等待当前回合完成或停止后再压缩上下文");
        }
        let Some(dir) = data_dir else {
            return JsonReportResultJs::err("io", "application data directory unavailable");
        };
        let req: CompactSessionRequest = match serde_json::from_str(&req_json) {
            Ok(r) => r,
            Err(e) => return JsonReportResultJs::err("invalid_input", format!("无效请求：{e}")),
        };
        let ai_cfg = match load_ai_config(&dir) {
            Ok(c) => c,
            Err(e) => return JsonReportResultJs::err("config", format!("读取 ai.toml 失败：{e}")),
        };
        let (client_cfg, vision_enabled, _) = match resolve_client_config(
            &dir,
            &ai_cfg,
            req.provider_id.as_deref(),
            req.model_id.as_deref(),
            None,
        ) {
            Ok(v) => v,
            Err(msg) => return JsonReportResultJs::err("config", msg),
        };

        let store = SessionStore::new(&dir);
        let bucket = match store.ensure_bucket(workspace_root.as_deref()) {
            Ok(b) => b,
            Err(e) => return JsonReportResultJs::err("io", format!("定位会话目录失败：{e}")),
        };
        let record = match store.load_session(&bucket, &req.session_id) {
            Ok(r) => r,
            Err(e) => return JsonReportResultJs::err("io", format!("读取会话失败：{e}")),
        };
        let history = session_to_messages(&store, &bucket, &record, vision_enabled);
        if history.is_empty() {
            return JsonReportResultJs::err("invalid_input", "当前会话暂无可压缩的历史消息");
        }

        let cancel = CancelToken::new();
        match compact_conversation(&client_cfg, &history, &cancel).await {
            Ok((summary, _usage)) => {
                let created_at = chrono::Utc::now().to_rfc3339();
                let ev = SessionEvent::CompactCheckpoint {
                    summary: summary.clone(),
                    created_at: created_at.clone(),
                };
                if let Err(e) = store.append_event(&bucket, &req.session_id, &ev) {
                    return JsonReportResultJs::err("io", format!("写入压缩检查点失败：{e}"));
                }
                ok_json(&serde_json::json!({
                    "summary": summary,
                    "createdAt": created_at,
                }))
            }
            Err(e) => JsonReportResultJs::err("network", format!("压缩上下文失败：{e}")),
        }
    }
}

fn ok_json<T: Serialize>(value: &T) -> JsonReportResultJs {
    match serde_json::to_string(value) {
        Ok(json) => JsonReportResultJs::ok(Some(json), None),
        Err(e) => JsonReportResultJs::err("io", format!("序列化失败：{e}")),
    }
}

fn resolve_client_config(
    data_dir: &Path,
    ai_cfg: &AiConfig,
    provider_override: Option<&str>,
    model_override: Option<&str>,
    effort_override: Option<&str>,
) -> Result<(ClientConfig, bool, usize), String> {
    let provider_id = provider_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(ai_cfg.default_provider.as_deref())
        .or_else(|| ai_cfg.providers.first().map(|p| p.id.as_str()))
        .ok_or_else(|| "尚未配置模型服务商，请前往「设置 → AI」添加".to_owned())?;

    let provider = ai_cfg
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .ok_or_else(|| format!("未找到服务商 `{provider_id}`"))?;

    let model_id = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(ai_cfg.default_model.as_deref())
        .or_else(|| provider.models.first().map(|m| m.id.as_str()))
        .ok_or_else(|| format!("服务商 `{}` 下尚未配置可用模型", provider.name))?;

    let model_cfg = provider.models.iter().find(|m| m.id == model_id);
    let vision = model_cfg.map(|m| m.vision).unwrap_or(false);
    let effort = match effort_override.map(str::trim) {
        Some("default") => ClientReasoningEffort::Default,
        Some("none") => ClientReasoningEffort::None,
        Some("low") => ClientReasoningEffort::Low,
        Some("medium") => ClientReasoningEffort::Medium,
        Some("high") => ClientReasoningEffort::High,
        _ => match model_cfg
            .map(|m| m.reasoning_effort)
            .unwrap_or(ReasoningEffort::Default)
        {
            ReasoningEffort::Default => ClientReasoningEffort::Default,
            ReasoningEffort::None => ClientReasoningEffort::None,
            ReasoningEffort::Low => ClientReasoningEffort::Low,
            ReasoningEffort::Medium => ClientReasoningEffort::Medium,
            ReasoningEffort::High => ClientReasoningEffort::High,
        },
    };

    let protocol = match provider.protocol {
        WireProtocol::ChatCompletions => ClientProtocol::ChatCompletions,
        WireProtocol::Responses => ClientProtocol::Responses,
    };

    let mut cfg = ClientConfig::new(protocol, &provider.base_url, model_id);
    cfg.vision = vision;
    cfg.reasoning_effort = effort;
    cfg.proxy = ai_cfg.proxy.clone();
    cfg.headers = provider.headers.clone();
    cfg.temperature = provider.temperature;

    let store = AiCredentialStore::new(data_dir);
    if let Ok(resolved) = store.resolve_api_key(&provider.id, provider.api_key_env.as_deref()) {
        cfg.api_key = resolved.api_key;
    }

    Ok((cfg, vision, ai_cfg.max_tool_steps.clamp(1, 200)))
}

fn collect_session_blobs(
    store: &SessionStore,
    bucket: &str,
    record: &SessionRecord,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut load_one = |bref: &BlobRef| {
        if map.contains_key(&bref.sha256) {
            return;
        }
        if let Ok(bytes) = store.load_blob(bucket, bref) {
            let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
            map.insert(
                bref.sha256.clone(),
                format!("data:{};base64,{b64}", bref.mime),
            );
        }
    };
    for ev in &record.events {
        match ev {
            SessionEvent::UserMessage { images, .. } => {
                for img in images {
                    load_one(img);
                }
            }
            SessionEvent::ToolResult {
                blob: Some(img), ..
            } => load_one(img),
            _ => {}
        }
    }
    map
}

fn session_to_messages(
    store: &SessionStore,
    bucket: &str,
    record: &SessionRecord,
    vision_enabled: bool,
) -> Vec<Message> {
    let slice = effective_events(&record.events);
    let mut out = Vec::new();
    for ev in slice {
        match ev {
            SessionEvent::CompactCheckpoint { summary, .. } => {
                out.push(Message::user(format!(
                    "[Previous conversation summary]\n{summary}"
                )));
            }
            SessionEvent::UserMessage { text, images, .. } => {
                if !vision_enabled || images.is_empty() {
                    out.push(Message::user(text.clone()));
                } else {
                    let mut parts = Vec::new();
                    if !text.is_empty() {
                        parts.push(ContentPart::Text { text: text.clone() });
                    }
                    for bref in images {
                        if let Ok(bytes) = store.load_blob(bucket, bref) {
                            parts.push(ContentPart::ImageBase64 {
                                mime_type: bref.mime.clone(),
                                data: base64::engine::general_purpose::STANDARD.encode(bytes),
                            });
                        }
                    }
                    out.push(Message::user_parts(parts));
                }
            }
            SessionEvent::AssistantMessage {
                text,
                thinking,
                encrypted_content,
                tool_calls,
                ..
            } => {
                let mut msg = Message::assistant(text.clone());
                if thinking.is_some() || encrypted_content.is_some() {
                    msg.reasoning = Some(ReasoningBlob {
                        id: None,
                        summary: thinking.clone(),
                        encrypted_content: encrypted_content.clone(),
                    });
                }
                msg.tool_calls = tool_calls
                    .iter()
                    .map(|tc| ToolCall {
                        id: tc.id.clone(),
                        name: tc.name.clone(),
                        arguments_json: tc.arguments_json.clone(),
                        extra_content: tc.extra_content.clone(),
                    })
                    .collect();
                out.push(msg);
            }
            SessionEvent::ToolResult {
                tool_call_id,
                name,
                output,
                blob,
                ..
            } => {
                let mut imgs = Vec::new();
                if vision_enabled
                    && let Some(bref) = blob
                    && let Ok(bytes) = store.load_blob(bucket, bref)
                {
                    imgs.push(ImageAttachment {
                        mime_type: bref.mime.clone(),
                        data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                    });
                }
                out.push(Message::tool_result(
                    tool_call_id.clone(),
                    Some(name.clone()),
                    output.clone(),
                    imgs,
                ));
            }
            SessionEvent::Header { .. } | SessionEvent::Usage { .. } => {}
        }
    }
    out
}

fn persist_turn_messages(
    store: &SessionStore,
    bucket: &str,
    session_id: &str,
    messages: &[Message],
) {
    let now = chrono::Utc::now().to_rfc3339();
    for msg in messages {
        match msg.role {
            MessageRole::Assistant => {
                let thinking = msg.reasoning.as_ref().and_then(|r| r.summary.clone());
                let encrypted_content = msg
                    .reasoning
                    .as_ref()
                    .and_then(|r| r.encrypted_content.clone());
                let ev = SessionEvent::AssistantMessage {
                    id: new_message_id(),
                    text: msg.text_content(),
                    thinking,
                    encrypted_content,
                    tool_calls: msg
                        .tool_calls
                        .iter()
                        .map(|tc| StoredToolCall {
                            id: tc.id.clone(),
                            name: tc.name.clone(),
                            arguments_json: tc.arguments_json.clone(),
                            extra_content: tc.extra_content.clone(),
                        })
                        .collect(),
                    created_at: now.clone(),
                };
                let _ = store.append_event(bucket, session_id, &ev);
            }
            MessageRole::Tool => {
                let raw_out = msg.text_content();
                let output = truncate_chars(&raw_out, MAX_TOOL_OUTPUT_PERSIST_CHARS);
                let blob = msg.content.iter().find_map(|part| match part {
                    ContentPart::ImageBase64 { mime_type, data } => {
                        let bytes = base64::engine::general_purpose::STANDARD
                            .decode(data)
                            .ok()?;
                        store.store_blob(bucket, &bytes, mime_type).ok()
                    }
                    ContentPart::Text { .. } => None,
                });
                let ev = SessionEvent::ToolResult {
                    tool_call_id: msg.tool_call_id.clone().unwrap_or_default(),
                    name: msg.tool_name.clone().unwrap_or_default(),
                    output,
                    blob,
                    duration_ms: 0,
                    is_error: false,
                    created_at: now.clone(),
                };
                let _ = store.append_event(bucket, session_id, &ev);
            }
            MessageRole::System | MessageRole::User => {}
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push_str("\n...[truncated]");
    out
}

fn map_stream_event(session_id: &str, ev: AgentStreamEvent) -> Option<DesktopAgentEvent> {
    let sid = session_id.to_owned();
    match ev {
        AgentStreamEvent::ThinkingDelta { text } => Some(DesktopAgentEvent::ThinkingDelta {
            session_id: sid,
            delta: text,
        }),
        AgentStreamEvent::TextDelta { text } => Some(DesktopAgentEvent::TextDelta {
            session_id: sid,
            delta: text,
        }),
        AgentStreamEvent::ToolCallStart { id, name } => Some(DesktopAgentEvent::ToolCallStart {
            session_id: sid,
            id,
            name,
        }),
        AgentStreamEvent::ToolCallArgsDelta { id, delta } => {
            Some(DesktopAgentEvent::ToolCallArgsDelta {
                session_id: sid,
                id,
                delta,
            })
        }
        AgentStreamEvent::ToolExecStart {
            id,
            name,
            arguments,
        } => Some(DesktopAgentEvent::ToolExecStart {
            session_id: sid,
            id,
            name,
            args_json: arguments.to_string(),
        }),
        AgentStreamEvent::ToolExecFinish {
            id,
            name,
            ok,
            output_text,
            duration_ms,
            images,
        } => {
            let image_data_uri = images
                .into_iter()
                .next()
                .map(|img| format!("data:{};base64,{}", img.mime_type, img.data_base64));
            Some(DesktopAgentEvent::ToolExecFinish {
                session_id: sid,
                id,
                name,
                ok,
                output_text,
                duration_ms,
                image_data_uri,
            })
        }
        AgentStreamEvent::Usage { usage } => Some(DesktopAgentEvent::Usage {
            session_id: sid,
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
        }),
        AgentStreamEvent::Error { message } => Some(DesktopAgentEvent::Error {
            session_id: sid,
            message,
        }),
        AgentStreamEvent::TurnComplete { .. } => None,
    }
}

fn collect_relative_files(
    root: &Path,
    dir: &Path,
    prefix: &str,
    query: &str,
    limit: usize,
    out: &mut Vec<String>,
) {
    if out.len() >= limit {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= limit {
            break;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if matches!(
            name,
            ".git" | ".jj" | "build" | "target" | "node_modules" | ".xcpc"
        ) {
            continue;
        }
        if path.is_dir() {
            collect_relative_files(root, &path, prefix, query, limit, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            let rel_str = format!("{prefix}{}", rel.to_string_lossy().replace('\\', "/"));
            if query.is_empty() || rel_str.to_lowercase().contains(query) {
                out.push(rel_str);
            }
        }
    }
}
