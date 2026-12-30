//! Stateful desktop runtime orchestrating AI sessions, streaming turns, 0ms cancellation,
//! skill/file discovery, and `/compact` summarization for `apps/desktop` (Phase 12C).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use tokio::sync::mpsc;
use xcpc_app::{
    AiActiveViewContextJs, AiBlobRefJs, AiCompactSessionRequestJs, AiCompactSessionResultJs,
    AiConfigJs, AiConnectionTestResultJs, AiDeleteSessionResultJs, AiDesktopEventJs,
    AiFetchModelsResultJs, AiFileListResultJs, AiLoadedSessionPayloadJs, AiLoadedSessionResultJs,
    AiProbeRequestJs, AiSessionEventJs, AiSessionListResultJs, AiSessionRecordJs,
    AiSessionSummaryJs, AiSessionSummaryResultJs, AiSetApiKeyResultJs, AiSettingsResultJs,
    AiSkillListResultJs, AiSkillSummaryJs, AiStartTurnRequestJs, AiStartTurnResultJs,
    AiStoredToolCallJs,
};
use xcpc_engine::FontOptions;
use xcpc_storage::Workspace;

use crate::bridge::runner_bridge::{WorkspaceToolExecutor, fixed_client_tool_definitions};
use crate::client::{
    AgentRunner, AgentStreamEvent, AgentTurnRequest, CancelToken, ClientConfig, ClientProtocol,
    ClientReasoningEffort, ContentPart, ImageAttachment, Message, MessageRole, ReasoningBlob,
    ToolCall, compact_conversation,
};
use crate::config::{AiConfig, ReasoningEffort, WireProtocol, load_ai_config};
use crate::credentials::{AiCredentialStore, KeyringBackend};
use crate::dispatcher::{ToolDispatcher, tool_group_index};
use crate::primitives::{AgentMode, SandboxConfig};
use crate::session::{
    ActiveViewContext, BlobRef, SessionEvent, SessionRecord, SessionStore, SessionSummary,
    StoredToolCall, effective_events, new_message_id,
};
use crate::skills::{
    SkillRegistry, SkillTier, SystemPromptOptions, build_system_prompt, load_workspace_agents_md,
};

const MAX_TOOL_OUTPUT_PERSIST_CHARS: usize = 16_000;

fn session_summary_to_js(s: SessionSummary) -> AiSessionSummaryJs {
    AiSessionSummaryJs {
        session_id: s.session_id,
        bucket_id: s.bucket_id,
        title: s.title,
        created_at: s.created_at,
        updated_at: s.updated_at,
        message_count: u32::try_from(s.message_count).unwrap_or(u32::MAX),
        provider_id: s.provider_id,
        model_id: s.model_id,
    }
}

fn blob_ref_to_js(b: BlobRef) -> AiBlobRefJs {
    AiBlobRefJs {
        sha256: b.sha256,
        ext: b.ext,
        mime: b.mime,
        rel_path: b.rel_path,
    }
}

fn active_view_to_js(v: ActiveViewContext) -> AiActiveViewContextJs {
    AiActiveViewContextJs {
        kind: v.kind,
        id: v.id,
        path: v.path,
        title: v.title,
        problem_code: v.problem_code,
    }
}

fn active_view_from_js(v: AiActiveViewContextJs) -> ActiveViewContext {
    ActiveViewContext {
        kind: v.kind,
        id: v.id,
        path: v.path,
        title: v.title,
        problem_code: v.problem_code,
    }
}

fn session_event_to_js(ev: SessionEvent) -> AiSessionEventJs {
    match ev {
        SessionEvent::Header {
            session_id,
            bucket_id,
            title,
            created_at,
            provider_id,
            model_id,
        } => AiSessionEventJs::Header {
            session_id,
            bucket_id,
            title,
            created_at,
            provider_id,
            model_id,
        },
        SessionEvent::UserMessage {
            id,
            text,
            images,
            view_context,
            created_at,
        } => AiSessionEventJs::UserMessage {
            id,
            text,
            images: images.into_iter().map(blob_ref_to_js).collect(),
            view_context: view_context.map(active_view_to_js),
            created_at,
        },
        SessionEvent::AssistantMessage {
            id,
            text,
            thinking,
            encrypted_content,
            tool_calls,
            created_at,
        } => AiSessionEventJs::AssistantMessage {
            id,
            text,
            thinking,
            encrypted_content,
            tool_calls: tool_calls
                .into_iter()
                .map(|tc| AiStoredToolCallJs {
                    id: tc.id,
                    name: tc.name,
                    arguments_json: tc.arguments_json,
                })
                .collect(),
            created_at,
        },
        SessionEvent::ToolResult {
            tool_call_id,
            name,
            output,
            blob,
            duration_ms,
            is_error,
            created_at,
        } => AiSessionEventJs::ToolResult {
            tool_call_id,
            name,
            output,
            blob: blob.map(blob_ref_to_js),
            duration_ms: duration_ms as f64,
            is_error,
            created_at,
        },
        SessionEvent::Usage {
            input_tokens,
            output_tokens,
            duration_ms,
            created_at,
        } => AiSessionEventJs::Usage {
            input_tokens: input_tokens as f64,
            output_tokens: output_tokens as f64,
            duration_ms: duration_ms as f64,
            created_at,
        },
        SessionEvent::CompactCheckpoint {
            summary,
            created_at,
        } => AiSessionEventJs::CompactCheckpoint {
            summary,
            created_at,
        },
    }
}

fn skill_tier_str(tier: SkillTier) -> &'static str {
    match tier {
        SkillTier::Workspace => "workspace",
        SkillTier::UserGlobal => "user-global",
        SkillTier::Builtin => "builtin",
    }
}

struct SharedKeyringBackend(Arc<dyn KeyringBackend>);

impl KeyringBackend for SharedKeyringBackend {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>, String> {
        self.0.get(service, user)
    }

    fn set(&self, service: &str, user: &str, secret: &str) -> Result<(), String> {
        self.0.set(service, user, secret)
    }

    fn delete(&self, service: &str, user: &str) -> Result<(), String> {
        self.0.delete(service, user)
    }
}

struct ActiveTurnHandle {
    id: u64,
    cancel: CancelToken,
    abort: Option<tokio::task::AbortHandle>,
}

struct ActiveTurnReservation<'a> {
    runtime: &'a DesktopAgentRuntime,
    turn_id: u64,
    armed: bool,
}

impl<'a> ActiveTurnReservation<'a> {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ActiveTurnReservation<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut guard = self
            .runtime
            .active_turn
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if guard.as_ref().is_some_and(|h| h.id == self.turn_id) {
            *guard = None;
        }
    }
}

type SharedEventReceiver = Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<AiDesktopEventJs>>>;

struct PreparedTurn {
    client_cfg: ClientConfig,
    max_tool_steps: usize,
    bucket: String,
    history: Vec<Message>,
    system_prompt: String,
    executor: Arc<WorkspaceToolExecutor>,
}

struct PreparedCompact {
    client_cfg: ClientConfig,
    bucket: String,
    history: Vec<Message>,
}

/// Shared runtime held by the desktop `Preview` controller.
pub struct DesktopAgentRuntime {
    runner: AgentRunner,
    next_turn_id: AtomicU64,
    active_turn: Mutex<Option<ActiveTurnHandle>>,
    events_rx: Mutex<Option<SharedEventReceiver>>,
    keyring_backend: Option<Arc<dyn KeyringBackend>>,
}

/// Lazy handle owning [`DesktopAgentRuntime`] lifecycle and unifying settings/session APIs
/// for thin desktop shells.
///
/// Guarantees zero background state or threads until the first AI interaction, and cancels
/// any active turn immediately when dropped.
pub struct DesktopAgentHandle {
    runtime: std::sync::OnceLock<Arc<DesktopAgentRuntime>>,
}

impl Default for DesktopAgentHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DesktopAgentHandle {
    fn drop(&mut self) {
        self.cancel_active();
    }
}

impl DesktopAgentHandle {
    pub fn new() -> Self {
        Self {
            runtime: std::sync::OnceLock::new(),
        }
    }

    /// Returns the shared runtime, lazily initializing it on first use.
    pub fn runtime(&self) -> Arc<DesktopAgentRuntime> {
        Arc::clone(
            self.runtime
                .get_or_init(|| Arc::new(DesktopAgentRuntime::new())),
        )
    }

    /// Returns the runtime only if already initialized (never spawns state when AI is unused).
    pub fn initialized_runtime(&self) -> Option<Arc<DesktopAgentRuntime>> {
        self.runtime.get().cloned()
    }

    /// Cancels any active turn immediately. Safe no-op when the runtime was never initialized.
    pub fn cancel_active(&self) {
        if let Some(rt) = self.runtime.get() {
            rt.cancel_active();
        }
    }

    /// Loads `<dataDir>/ai/ai.toml` and per-provider credential status (no raw keys returned).
    pub fn get_settings(data_dir: Option<&Path>) -> AiSettingsResultJs {
        crate::settings_api::get_settings(data_dir)
    }

    /// Validates and atomically persists `<dataDir>/ai/ai.toml`.
    pub fn save_settings(data_dir: Option<&Path>, config: AiConfigJs) -> AiSettingsResultJs {
        crate::settings_api::save_settings(data_dir, config)
    }

    /// Stores (or clears, when empty) a provider's API key.
    pub fn set_provider_api_key(
        data_dir: Option<&Path>,
        provider_id: &str,
        api_key: &str,
    ) -> AiSetApiKeyResultJs {
        crate::settings_api::set_provider_api_key(data_dir, provider_id, api_key)
    }

    /// Probes connectivity to `{base_url}/models` asynchronously.
    pub async fn test_provider_connection(
        data_dir: Option<PathBuf>,
        req: AiProbeRequestJs,
    ) -> AiConnectionTestResultJs {
        crate::settings_api::test_provider_connection(data_dir, req).await
    }

    /// Fetches `{base_url}/models` asynchronously with vision capability heuristics.
    pub async fn fetch_provider_models(
        data_dir: Option<PathBuf>,
        req: AiProbeRequestJs,
    ) -> AiFetchModelsResultJs {
        crate::settings_api::fetch_provider_models(data_dir, req).await
    }

    /// Ensures `<dataDir>/ai/ai.toml` exists on disk and returns its path.
    pub fn ensure_config_file(data_dir: Option<&Path>) -> Result<PathBuf, String> {
        crate::settings_api::ensure_config_file(data_dir)
    }

    pub fn list_sessions(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> AiSessionListResultJs {
        self.runtime().list_sessions(data_dir, workspace_root)
    }

    pub fn create_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        provider_id: Option<&str>,
        model_id: Option<&str>,
    ) -> AiSessionSummaryResultJs {
        self.runtime()
            .create_session(data_dir, workspace_root, provider_id, model_id)
    }

    pub fn load_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        session_id: &str,
    ) -> AiLoadedSessionResultJs {
        self.runtime()
            .load_session(data_dir, workspace_root, session_id)
    }

    pub fn delete_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        session_id: &str,
    ) -> AiDeleteSessionResultJs {
        self.runtime()
            .delete_session(data_dir, workspace_root, session_id)
    }

    pub fn list_skills(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> AiSkillListResultJs {
        self.runtime().list_skills(data_dir, workspace_root)
    }

    pub fn list_workspace_files(
        &self,
        workspace_root: Option<&Path>,
        practice_root: Option<&Path>,
        query: &str,
        limit: usize,
    ) -> AiFileListResultJs {
        self.runtime()
            .list_workspace_files(workspace_root, practice_root, query, limit)
    }

    pub async fn start_turn(
        &self,
        data_dir: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        practice_root: Option<PathBuf>,
        fonts: FontOptions,
        req: AiStartTurnRequestJs,
    ) -> AiStartTurnResultJs {
        self.runtime()
            .start_turn(data_dir, workspace_root, practice_root, fonts, req)
            .await
    }

    pub async fn next_event(&self) -> Option<AiDesktopEventJs> {
        let rt = self.initialized_runtime()?;
        rt.next_event().await
    }

    pub async fn compact_session(
        &self,
        data_dir: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        req: AiCompactSessionRequestJs,
    ) -> AiCompactSessionResultJs {
        self.runtime()
            .compact_session(data_dir, workspace_root, req)
            .await
    }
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
            next_turn_id: AtomicU64::new(1),
            active_turn: Mutex::new(None),
            events_rx: Mutex::new(None),
            keyring_backend: None,
        }
    }

    #[cfg(test)]
    fn with_keyring_backend(keyring_backend: Arc<dyn KeyringBackend>) -> Self {
        Self {
            runner: AgentRunner::new(),
            next_turn_id: AtomicU64::new(1),
            active_turn: Mutex::new(None),
            events_rx: Mutex::new(None),
            keyring_backend: Some(keyring_backend),
        }
    }

    fn is_turn_active(&self) -> bool {
        self.active_turn
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    fn reserve_active_turn(&self) -> Option<(u64, CancelToken, ActiveTurnReservation<'_>)> {
        let mut guard = self.active_turn.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_some() {
            return None;
        }
        let turn_id = self.next_turn_id.fetch_add(1, Ordering::Relaxed);
        let cancel = CancelToken::new();
        *guard = Some(ActiveTurnHandle {
            id: turn_id,
            cancel: cancel.clone(),
            abort: None,
        });
        Some((
            turn_id,
            cancel,
            ActiveTurnReservation {
                runtime: self,
                turn_id,
                armed: true,
            },
        ))
    }

    /// Cancels any currently running turn immediately (0ms): signals the `CancelToken`
    /// (for subprocesses) AND aborts the spawned tokio task so the event channel closes at once.
    pub fn cancel_active(&self) {
        if let Ok(mut guard) = self.active_turn.lock()
            && let Some(handle) = guard.take()
        {
            handle.cancel.cancel();
            if let Some(abort) = handle.abort {
                abort.abort();
            }
        }
    }

    /// Awaits the next [`AiDesktopEventJs`] from the active turn, or `None`
    /// when the turn finishes and the channel closes.
    pub async fn next_event(&self) -> Option<AiDesktopEventJs> {
        let rx = {
            let guard = self.events_rx.lock().unwrap_or_else(|p| p.into_inner());
            guard.as_ref().map(Arc::clone)?
        };
        let msg = {
            let mut rx_guard = rx.lock().await;
            rx_guard.recv().await
        };
        if msg.is_none() {
            let mut guard = self.events_rx.lock().unwrap_or_else(|p| p.into_inner());
            if guard.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &rx)) {
                *guard = None;
            }
        }
        msg
    }

    pub fn list_sessions(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> AiSessionListResultJs {
        let Some(dir) = data_dir else {
            return AiSessionListResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        match store.list_sessions(workspace_root) {
            Ok(list) => {
                AiSessionListResultJs::ok(list.into_iter().map(session_summary_to_js).collect())
            }
            Err(e) => AiSessionListResultJs::err("io", format!("读取会话列表失败：{e}")),
        }
    }

    pub fn create_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        provider_id: Option<&str>,
        model_id: Option<&str>,
    ) -> AiSessionSummaryResultJs {
        let Some(dir) = data_dir else {
            return AiSessionSummaryResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        match store.create_session(workspace_root, provider_id, model_id) {
            Ok(header) => AiSessionSummaryResultJs::ok(AiSessionSummaryJs {
                session_id: header.session_id,
                bucket_id: header.bucket_id,
                title: header.title,
                updated_at: header.created_at.clone(),
                created_at: header.created_at,
                message_count: 0,
                provider_id: header.provider_id,
                model_id: header.model_id,
            }),
            Err(e) => AiSessionSummaryResultJs::err("io", format!("创建会话失败：{e}")),
        }
    }

    pub fn load_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        session_id: &str,
    ) -> AiLoadedSessionResultJs {
        let Some(dir) = data_dir else {
            return AiLoadedSessionResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        let bucket = match store.ensure_bucket(workspace_root) {
            Ok(b) => b,
            Err(e) => return AiLoadedSessionResultJs::err("io", format!("定位会话目录失败：{e}")),
        };
        let record = match store.load_session(&bucket, session_id) {
            Ok(r) => r,
            Err(e) => return AiLoadedSessionResultJs::err("io", format!("读取会话失败：{e}")),
        };
        let blobs = collect_session_blobs(&store, &bucket, &record);
        AiLoadedSessionResultJs::ok(AiLoadedSessionPayloadJs {
            record: AiSessionRecordJs {
                summary: session_summary_to_js(record.summary),
                events: record.events.into_iter().map(session_event_to_js).collect(),
            },
            blobs,
        })
    }

    pub fn delete_session(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
        session_id: &str,
    ) -> AiDeleteSessionResultJs {
        let Some(dir) = data_dir else {
            return AiDeleteSessionResultJs::err("io", "application data directory unavailable");
        };
        let store = SessionStore::new(dir);
        let bucket = match store.ensure_bucket(workspace_root) {
            Ok(b) => b,
            Err(e) => return AiDeleteSessionResultJs::err("io", format!("定位会话目录失败：{e}")),
        };
        match store.delete_session(&bucket, session_id) {
            Ok(()) => AiDeleteSessionResultJs::ok(),
            Err(e) => AiDeleteSessionResultJs::err("io", format!("删除会话失败：{e}")),
        }
    }

    pub fn list_skills(
        &self,
        data_dir: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> AiSkillListResultJs {
        let registry = SkillRegistry::discover(workspace_root, data_dir);
        let skills = registry
            .list()
            .into_iter()
            .map(|s| AiSkillSummaryJs {
                name: s.name,
                description: s.description,
                tier: skill_tier_str(s.tier).to_owned(),
            })
            .collect();
        AiSkillListResultJs::ok(skills)
    }

    pub fn list_workspace_files(
        &self,
        workspace_root: Option<&Path>,
        practice_root: Option<&Path>,
        query: &str,
        limit: usize,
    ) -> AiFileListResultJs {
        let q = query.trim().to_lowercase();
        let cap = limit.clamp(1, 50);
        let mut candidates: Vec<(String, std::time::SystemTime)> = Vec::new();
        if let Some(ws) = workspace_root {
            let root_rules = parse_gitignore(ws);
            collect_relative_files(ws, ws, "", &q, &root_rules, &mut candidates);
        }
        if let Some(pr) = practice_root {
            let root_rules = parse_gitignore(pr);
            collect_relative_files(pr, pr, "@practice/", &q, &root_rules, &mut candidates);
        }
        candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        candidates.truncate(cap);
        let results: Vec<String> = candidates.into_iter().map(|(path, _)| path).collect();
        AiFileListResultJs::ok(results)
    }

    /// Starts an asynchronous streaming turn on the tokio runtime and sets up the event channel.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_turn(
        self: &Arc<Self>,
        data_dir: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        practice_root: Option<PathBuf>,
        fonts: FontOptions,
        req: AiStartTurnRequestJs,
    ) -> AiStartTurnResultJs {
        let Some((turn_id, cancel, mut reservation)) = self.reserve_active_turn() else {
            return AiStartTurnResultJs::err("busy", "当前已有正在执行的 AI 回合");
        };
        let Some(dir) = data_dir else {
            return AiStartTurnResultJs::err("io", "application data directory unavailable");
        };
        let session_id = req.session_id.clone();

        let dir_prep = dir.clone();
        let keyring_backend = self.keyring_backend.clone();
        let prepared = match tokio::task::spawn_blocking(move || {
            prepare_start_turn(
                &dir_prep,
                workspace_root,
                practice_root,
                fonts,
                req,
                keyring_backend,
            )
        })
        .await
        {
            Ok(Ok(p)) => p,
            Ok(Err(err_res)) => return err_res,
            Err(e) => {
                return AiStartTurnResultJs::err("io", format!("准备 AI 回合失败：{e}"));
            }
        };

        if cancel.is_cancelled() {
            return AiStartTurnResultJs::err("cancelled", "AI 回合已取消");
        }

        let PreparedTurn {
            client_cfg,
            max_tool_steps,
            bucket,
            history,
            system_prompt,
            executor,
        } = prepared;

        let (tx, rx) = mpsc::unbounded_channel::<AiDesktopEventJs>();
        let rx_arc: SharedEventReceiver = Arc::new(tokio::sync::Mutex::new(rx));
        {
            let mut rx_slot = self.events_rx.lock().unwrap_or_else(|p| p.into_inner());
            *rx_slot = Some(Arc::clone(&rx_arc));
        }

        let cancel_bg = cancel.clone();
        let runtime = Arc::clone(self);
        let session_id_bg = session_id.clone();
        let data_dir_bg = dir;
        let bucket_bg = bucket;

        let join_handle = tokio::spawn(async move {
            let mut turn_req = AgentTurnRequest::new(client_cfg, history);
            turn_req.system_prompt = Some(system_prompt);
            turn_req.tools = fixed_client_tool_definitions();
            turn_req.max_tool_steps = max_tool_steps;

            let tx_cb = tx.clone();
            let sid_cb = session_id_bg.clone();
            let res = runtime
                .runner
                .run_turn(turn_req, executor, cancel_bg, move |ev| {
                    if let Some(desktop_ev) = map_stream_event(&sid_cb, ev) {
                        let _ = tx_cb.send(desktop_ev);
                    }
                })
                .await;

            // Clear active turn handle only if it still belongs to this turn.
            if let Ok(mut c_guard) = runtime.active_turn.lock()
                && c_guard.as_ref().is_some_and(|h| h.id == turn_id)
            {
                *c_guard = None;
            }

            match res {
                Ok(turn_result) => {
                    let new_messages = turn_result.new_messages;
                    let input_tokens = turn_result.total_usage.input_tokens;
                    let output_tokens = turn_result.total_usage.output_tokens;
                    let duration_ms = turn_result.duration_ms;
                    let session_id_persist = session_id_bg.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let store_bg = SessionStore::new(&data_dir_bg);
                        persist_turn_messages(
                            &store_bg,
                            &bucket_bg,
                            &session_id_persist,
                            &new_messages,
                        );
                        if input_tokens > 0 || output_tokens > 0 {
                            let _ = store_bg.append_event(
                                &bucket_bg,
                                &session_id_persist,
                                &SessionEvent::Usage {
                                    input_tokens,
                                    output_tokens,
                                    duration_ms,
                                    created_at: chrono::Utc::now().to_rfc3339(),
                                },
                            );
                        }
                    })
                    .await;
                    let done = AiDesktopEventJs::TurnComplete {
                        session_id: session_id_bg,
                        steps_executed: u32::try_from(turn_result.steps_executed)
                            .unwrap_or(u32::MAX),
                        paused_at_step_limit: turn_result.paused_at_step_limit,
                        cancelled: turn_result.cancelled,
                        duration_ms: duration_ms as f64,
                        input_tokens: input_tokens as f64,
                        output_tokens: output_tokens as f64,
                    };
                    let _ = tx.send(done);
                }
                Err(e) => {
                    let err_ev = AiDesktopEventJs::Error {
                        session_id: session_id_bg,
                        code: e.error_code().to_owned(),
                        message: e.to_string(),
                    };
                    let _ = tx.send(err_ev);
                }
            }
        });

        let cancelled_during_handoff = {
            let mut c_guard = self.active_turn.lock().unwrap_or_else(|p| p.into_inner());
            if cancel.is_cancelled() {
                if c_guard.as_ref().is_some_and(|h| h.id == turn_id) {
                    *c_guard = None;
                }
                true
            } else {
                if let Some(handle) = c_guard.as_mut()
                    && handle.id == turn_id
                {
                    handle.abort = Some(join_handle.abort_handle());
                }
                false
            }
        };

        if cancelled_during_handoff {
            join_handle.abort();
            let mut rx_slot = self.events_rx.lock().unwrap_or_else(|p| p.into_inner());
            if rx_slot
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, &rx_arc))
            {
                *rx_slot = None;
            }
            return AiStartTurnResultJs::err("cancelled", "AI 回合已取消");
        }

        reservation.disarm();
        AiStartTurnResultJs::ok(session_id)
    }

    /// Summarizes prior conversation via the active model and appends a `CompactCheckpoint`.
    pub async fn compact_session(
        &self,
        data_dir: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        req: AiCompactSessionRequestJs,
    ) -> AiCompactSessionResultJs {
        if self.is_turn_active() {
            return AiCompactSessionResultJs::err(
                "busy",
                "请先等待当前回合完成或停止后再压缩上下文",
            );
        }
        let Some(dir) = data_dir else {
            return AiCompactSessionResultJs::err("io", "application data directory unavailable");
        };
        let session_id = req.session_id.clone();

        let dir_prep = dir.clone();
        let keyring_backend = self.keyring_backend.clone();
        let prepared = match tokio::task::spawn_blocking(move || {
            prepare_compact_session(&dir_prep, workspace_root.as_deref(), &req, keyring_backend)
        })
        .await
        {
            Ok(Ok(p)) => p,
            Ok(Err(err_res)) => return err_res,
            Err(e) => {
                return AiCompactSessionResultJs::err("io", format!("准备压缩会话失败：{e}"));
            }
        };

        let PreparedCompact {
            client_cfg,
            bucket,
            history,
        } = prepared;

        let cancel = CancelToken::new();
        match compact_conversation(&client_cfg, &history, &cancel).await {
            Ok((summary, _usage)) => {
                let created_at = chrono::Utc::now().to_rfc3339();
                let ev = SessionEvent::CompactCheckpoint {
                    summary: summary.clone(),
                    created_at: created_at.clone(),
                };
                match tokio::task::spawn_blocking(move || {
                    let store = SessionStore::new(&dir);
                    store.append_event(&bucket, &session_id, &ev)
                })
                .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        return AiCompactSessionResultJs::err(
                            "io",
                            format!("写入压缩检查点失败：{e}"),
                        );
                    }
                    Err(e) => {
                        return AiCompactSessionResultJs::err(
                            "io",
                            format!("写入压缩检查点失败：{e}"),
                        );
                    }
                }
                AiCompactSessionResultJs::ok(summary, created_at)
            }
            Err(e) => AiCompactSessionResultJs::err(e.error_code(), e.to_string()),
        }
    }
}

fn prepare_start_turn(
    dir: &Path,
    workspace_root: Option<PathBuf>,
    practice_root: Option<PathBuf>,
    fonts: FontOptions,
    req: AiStartTurnRequestJs,
    keyring_backend: Option<Arc<dyn KeyringBackend>>,
) -> Result<PreparedTurn, AiStartTurnResultJs> {
    let ai_cfg = load_ai_config(dir)
        .map_err(|e| AiStartTurnResultJs::err("config", format!("读取 ai.toml 失败：{e}")))?;
    let (client_cfg, vision_enabled, max_tool_steps) = resolve_client_config(
        dir,
        &ai_cfg,
        req.provider_id.as_deref(),
        req.model_id.as_deref(),
        req.reasoning_effort.as_deref(),
        keyring_backend,
    )
    .map_err(|msg| AiStartTurnResultJs::err("config", msg))?;

    let store = SessionStore::new(dir);
    let bucket = store
        .ensure_bucket(workspace_root.as_deref())
        .map_err(|e| AiStartTurnResultJs::err("io", format!("初始化会话目录失败：{e}")))?;

    // Store attached images as content-hashed blobs.
    let mut blob_refs: Vec<BlobRef> = Vec::new();
    for img in &req.images {
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&img.data_base64) else {
            continue;
        };
        if let Ok(bref) = store.store_blob(&bucket, &bytes, &img.mime_type) {
            blob_refs.push(bref);
        }
    }

    let view_context = req
        .active_view
        .map(active_view_from_js)
        .and_then(ActiveViewContext::normalized);

    // Persist user message (or truncate-and-edit).
    if let Some(edit_id) = req.edit_message_id.as_deref() {
        let new_text = req.user_text.clone().unwrap_or_default();
        store
            .truncate_from_user_message(
                &bucket,
                &req.session_id,
                edit_id,
                new_text,
                blob_refs,
                view_context,
            )
            .map_err(|e| AiStartTurnResultJs::err("io", format!("编辑历史消息失败：{e}")))?;
    } else if let Some(text) = req.user_text.as_deref()
        && (!text.trim().is_empty() || !blob_refs.is_empty())
    {
        let ev = SessionEvent::UserMessage {
            id: new_message_id(),
            text: text.to_owned(),
            images: blob_refs,
            view_context,
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        store
            .append_event(&bucket, &req.session_id, &ev)
            .map_err(|e| AiStartTurnResultJs::err("io", format!("写入用户消息失败：{e}")))?;
    }

    // Load effective session history and convert to wire messages.
    let record = store
        .load_session(&bucket, &req.session_id)
        .map_err(|e| AiStartTurnResultJs::err("io", format!("读取会话失败：{e}")))?;
    let history = session_to_messages(&store, &bucket, &record, vision_enabled);

    let mode = match req.mode.as_deref() {
        Some("ask") => AgentMode::Ask,
        _ => AgentMode::Agent,
    };
    let skills = SkillRegistry::discover(workspace_root.as_deref(), Some(dir));
    let workspace_agents_md = workspace_root
        .as_deref()
        .and_then(|ws| load_workspace_agents_md(ws).ok().flatten())
        .map(|loaded| loaded.content);
    let workspace_label = workspace_root
        .as_deref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(str::to_owned);
    let mut system_prompt = build_system_prompt(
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
    if let Some(text) = req.user_text.as_deref()
        && let Some(skill_name) = extract_slash_skill_prefix(text, &skills)
        && let Ok(loaded) = skills.load_skill(&skill_name, None)
    {
        system_prompt.push_str("\n\n## Active Skill: ");
        system_prompt.push_str(&loaded.name);
        system_prompt.push_str("\n\n");
        system_prompt.push_str(&loaded.content);
    }

    let dispatcher = workspace_root.as_deref().and_then(|ws_path| {
        Workspace::open(ws_path, mode == AgentMode::Ask)
            .ok()
            .map(|ws| ToolDispatcher::with_fonts(ws, &fonts))
    });

    let executor = Arc::new(WorkspaceToolExecutor::new(
        mode,
        SandboxConfig {
            workspace_root,
            practice_root,
            vision_enabled,
        },
        skills,
        dispatcher,
    ));

    Ok(PreparedTurn {
        client_cfg,
        max_tool_steps,
        bucket,
        history,
        system_prompt,
        executor,
    })
}

fn prepare_compact_session(
    dir: &Path,
    workspace_root: Option<&Path>,
    req: &AiCompactSessionRequestJs,
    keyring_backend: Option<Arc<dyn KeyringBackend>>,
) -> Result<PreparedCompact, AiCompactSessionResultJs> {
    let ai_cfg = load_ai_config(dir)
        .map_err(|e| AiCompactSessionResultJs::err("config", format!("读取 ai.toml 失败：{e}")))?;
    let (client_cfg, vision_enabled, _) = resolve_client_config(
        dir,
        &ai_cfg,
        req.provider_id.as_deref(),
        req.model_id.as_deref(),
        None,
        keyring_backend,
    )
    .map_err(|msg| AiCompactSessionResultJs::err("config", msg))?;

    let store = SessionStore::new(dir);
    let bucket = store
        .ensure_bucket(workspace_root)
        .map_err(|e| AiCompactSessionResultJs::err("io", format!("定位会话目录失败：{e}")))?;
    let record = store
        .load_session(&bucket, &req.session_id)
        .map_err(|e| AiCompactSessionResultJs::err("io", format!("读取会话失败：{e}")))?;
    let history = session_to_messages(&store, &bucket, &record, vision_enabled);
    if history.is_empty() {
        return Err(AiCompactSessionResultJs::err(
            "invalid_input",
            "当前会话暂无可压缩的历史消息",
        ));
    }

    Ok(PreparedCompact {
        client_cfg,
        bucket,
        history,
    })
}

fn resolve_client_config(
    data_dir: &Path,
    ai_cfg: &AiConfig,
    provider_override: Option<&str>,
    model_override: Option<&str>,
    effort_override: Option<&str>,
    keyring_backend: Option<Arc<dyn KeyringBackend>>,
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

    let store = match keyring_backend {
        Some(backend) => {
            AiCredentialStore::with_backend(data_dir, Box::new(SharedKeyringBackend(backend)))
        }
        None => AiCredentialStore::new(data_dir),
    };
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

fn assemble_user_message_text(text: &str, view_context: Option<&ActiveViewContext>) -> String {
    let Some(ctx) = view_context else {
        return text.to_owned();
    };
    let tag = ctx.to_prompt_tag();
    if text.is_empty() {
        tag
    } else {
        format!("{tag}\n{text}")
    }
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
            SessionEvent::UserMessage {
                text,
                images,
                view_context,
                ..
            } => {
                let wire_text = assemble_user_message_text(text, view_context.as_ref());
                if !vision_enabled || images.is_empty() {
                    out.push(Message::user(wire_text));
                } else {
                    let mut parts = Vec::new();
                    if !wire_text.is_empty() {
                        parts.push(ContentPart::Text { text: wire_text });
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

fn map_stream_event(session_id: &str, ev: AgentStreamEvent) -> Option<AiDesktopEventJs> {
    let sid = session_id.to_owned();
    match ev {
        AgentStreamEvent::ThinkingDelta { text } => Some(AiDesktopEventJs::ThinkingDelta {
            session_id: sid,
            delta: text,
        }),
        AgentStreamEvent::TextDelta { text } => Some(AiDesktopEventJs::TextDelta {
            session_id: sid,
            delta: text,
        }),
        AgentStreamEvent::ToolCallStart { id, name } => Some(AiDesktopEventJs::ToolCallStart {
            session_id: sid,
            id,
            name,
        }),
        AgentStreamEvent::ToolCallArgsDelta { id, delta } => {
            Some(AiDesktopEventJs::ToolCallArgsDelta {
                session_id: sid,
                id,
                delta,
            })
        }
        AgentStreamEvent::ToolExecStart {
            id,
            name,
            arguments,
        } => Some(AiDesktopEventJs::ToolExecStart {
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
            Some(AiDesktopEventJs::ToolExecFinish {
                session_id: sid,
                id,
                name,
                ok,
                output_text,
                duration_ms: duration_ms as f64,
                image_data_uri,
            })
        }
        AgentStreamEvent::Usage { usage } => Some(AiDesktopEventJs::Usage {
            session_id: sid,
            input_tokens: usage.input_tokens as f64,
            output_tokens: usage.output_tokens as f64,
        }),
        AgentStreamEvent::Error { message } => Some(AiDesktopEventJs::Error {
            session_id: sid,
            code: "unknown".to_owned(),
            message,
        }),
        AgentStreamEvent::TurnComplete { .. } => None,
    }
}

/// Recognizes a leading `/<skill-name>` token (followed by whitespace or end of string)
/// that matches a registered skill, so the runtime can auto-load the skill without
/// polluting the user message with meta-instructions.
fn extract_slash_skill_prefix(text: &str, skills: &SkillRegistry) -> Option<String> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    let name = rest.split_whitespace().next()?;
    if name.is_empty() {
        return None;
    }
    if skills.list().iter().any(|s| s.name == name) {
        Some(name.to_owned())
    } else {
        None
    }
}

#[derive(Debug, Clone)]
struct GitignoreRule {
    pattern: String,
    dir_only: bool,
    anchored: bool,
    negated: bool,
}

fn parse_gitignore(dir: &Path) -> Vec<GitignoreRule> {
    let Ok(raw) = std::fs::read_to_string(dir.join(".gitignore")) else {
        return Vec::new();
    };
    let mut rules = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (negated, body) = match trimmed.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, trimmed),
        };
        let dir_only = body.ends_with('/');
        let body = body.trim_end_matches('/');
        let anchored = body.starts_with('/') || body.contains('/');
        let pattern = body.trim_start_matches('/').to_owned();
        if pattern.is_empty() {
            continue;
        }
        rules.push(GitignoreRule {
            pattern,
            dir_only,
            anchored,
            negated,
        });
    }
    rules
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn is_gitignored(rel_posix: &str, name: &str, is_dir: bool, rules: &[GitignoreRule]) -> bool {
    let mut ignored = false;
    for rule in rules {
        if rule.dir_only && !is_dir {
            continue;
        }
        let matched = if rule.anchored {
            glob_match(&rule.pattern, rel_posix)
        } else {
            glob_match(&rule.pattern, name) || glob_match(&rule.pattern, rel_posix)
        };
        if matched {
            ignored = !rule.negated;
        }
    }
    ignored
}

const MAX_SCAN_CANDIDATES: usize = 1000;

fn collect_relative_files(
    root: &Path,
    dir: &Path,
    prefix: &str,
    query: &str,
    rules: &[GitignoreRule],
    out: &mut Vec<(String, std::time::SystemTime)>,
) {
    if out.len() >= MAX_SCAN_CANDIDATES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_SCAN_CANDIDATES {
            break;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        // Filter dotfiles / dot-directories (e.g. .git, .jj, .clangd, .gitignore, .vscode)
        // and common build output directories.
        if name.starts_with('.') || matches!(name, "build" | "target" | "node_modules") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_posix = rel.to_string_lossy().replace('\\', "/");
        let is_dir = path.is_dir();
        if is_gitignored(&rel_posix, name, is_dir, rules) {
            continue;
        }
        if is_dir {
            let sub_rules = parse_gitignore(&path);
            if sub_rules.is_empty() {
                collect_relative_files(root, &path, prefix, query, rules, out);
            } else {
                let mut combined = rules.to_vec();
                combined.extend(sub_rules);
                collect_relative_files(root, &path, prefix, query, &combined, out);
            }
        } else {
            let rel_str = format!("{prefix}{rel_posix}");
            if query.is_empty() || rel_str.to_lowercase().contains(query) {
                let mtime = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                out.push((rel_str, mtime));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ClientError;

    #[test]
    fn client_error_codes_cover_all_user_facing_cases() {
        assert_eq!(
            ClientError::Http {
                status: 401,
                message: "Unauthorized".into(),
            }
            .error_code(),
            "auth"
        );
        assert_eq!(
            ClientError::Http {
                status: 403,
                message: "Forbidden".into(),
            }
            .error_code(),
            "auth"
        );
        assert_eq!(
            ClientError::Http {
                status: 404,
                message: "Not Found".into(),
            }
            .error_code(),
            "not_found"
        );
        assert_eq!(
            ClientError::Http {
                status: 429,
                message: "Too Many Requests".into(),
            }
            .error_code(),
            "rate_limit"
        );
        assert_eq!(ClientError::Network("dns".into()).error_code(), "network");
        assert_eq!(
            ClientError::Timeout("stalled".into()).error_code(),
            "timeout"
        );
        assert_eq!(
            ClientError::InvalidConfig("bad url".into()).error_code(),
            "config"
        );
    }

    #[test]
    fn extract_slash_skill_prefix_recognizes_registered_skills() {
        let registry = SkillRegistry::discover(None, None);
        let first_skill = registry.list().into_iter().next().expect("builtin skill");
        assert_eq!(
            extract_slash_skill_prefix(&format!("/{} 请帮我写数据", first_skill.name), &registry),
            Some(first_skill.name.clone())
        );
        assert_eq!(
            extract_slash_skill_prefix(&format!("  /{}", first_skill.name), &registry),
            Some(first_skill.name)
        );
        assert_eq!(
            extract_slash_skill_prefix("/nonexistent-skill hello", &registry),
            None
        );
        assert_eq!(extract_slash_skill_prefix("normal prompt", &registry), None);
    }

    #[test]
    fn list_workspace_files_filters_dotfiles_gitignore_and_sorts_by_mtime() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".gitignore"), "*.log\nignored_dir/\n").unwrap();
        std::fs::write(dir.path().join(".clangd"), "CompileFlags:").unwrap();
        std::fs::create_dir_all(dir.path().join(".vscode")).unwrap();
        std::fs::write(dir.path().join(".vscode/settings.json"), "{}").unwrap();
        std::fs::create_dir_all(dir.path().join("ignored_dir")).unwrap();
        std::fs::write(dir.path().join("ignored_dir/a.cpp"), "").unwrap();
        std::fs::write(dir.path().join("debug.log"), "noise").unwrap();
        std::fs::write(dir.path().join("older.cpp"), "int a;").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::create_dir_all(dir.path().join("problems/a")).unwrap();
        std::fs::write(dir.path().join("problems/a/statement.md"), "# A").unwrap();

        let runtime = DesktopAgentRuntime::new();
        let res = runtime.list_workspace_files(Some(dir.path()), None, "", 20);
        assert!(res.ok);
        assert_eq!(res.files, vec!["problems/a/statement.md", "older.cpp"]);
    }

    #[test]
    fn start_turn_request_normalizes_optional_active_view() {
        let with_view = AiStartTurnRequestJs {
            session_id: "s-1".into(),
            user_text: Some("检查一下这道题".into()),
            mode: Some("agent".into()),
            active_view: Some(AiActiveViewContextJs {
                kind: "studio:contest".into(),
                id: Some("round-1".into()),
                path: Some("contests/round-1/".into()),
                title: Some("Round 1".into()),
                problem_code: Some("C".into()),
            }),
            ..Default::default()
        };
        let ctx = active_view_from_js(with_view.active_view.unwrap())
            .normalized()
            .unwrap();
        assert_eq!(ctx.kind, "studio:contest");
        assert_eq!(ctx.id.as_deref(), Some("round-1"));
        assert_eq!(ctx.path.as_deref(), Some("contests/round-1/"));
        assert_eq!(ctx.problem_code.as_deref(), Some("C"));

        let without_view = AiStartTurnRequestJs {
            session_id: "s-1".into(),
            user_text: Some("hello".into()),
            ..Default::default()
        };
        assert!(without_view.active_view.is_none());
    }

    #[test]
    fn session_to_messages_prepends_single_line_view_tag_without_mutating_raw_user_text() {
        let data_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());
        let header = store
            .create_session(None, Some("openai"), Some("gpt-5"))
            .unwrap();

        let ctx = ActiveViewContext {
            kind: "snippet".to_owned(),
            id: Some("dsu".to_owned()),
            path: Some("snippets/dsu/".to_owned()),
            title: Some("Disjoint Set Union".to_owned()),
            problem_code: None,
        };
        store
            .append_event(
                &header.bucket_id,
                &header.session_id,
                &SessionEvent::UserMessage {
                    id: "u-1".to_owned(),
                    text: "给这个板子补注释".to_owned(),
                    images: Vec::new(),
                    view_context: Some(ctx.clone()),
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                },
            )
            .unwrap();
        store
            .append_event(
                &header.bucket_id,
                &header.session_id,
                &SessionEvent::UserMessage {
                    id: "u-2".to_owned(),
                    text: "不用看左侧，随便聊聊".to_owned(),
                    images: Vec::new(),
                    view_context: None,
                    created_at: "2026-12-09T00:01:00Z".to_owned(),
                },
            )
            .unwrap();

        let record = store
            .load_session(&header.bucket_id, &header.session_id)
            .unwrap();

        // Persisted event text stays strictly raw user text.
        match &record.events[1] {
            SessionEvent::UserMessage { text, .. } => assert_eq!(text, "给这个板子补注释"),
            other => panic!("unexpected event: {other:?}"),
        }

        // Wire messages prepend the single-line `<current_view ... />` tag only when present.
        let msgs = session_to_messages(&store, &header.bucket_id, &record, false);
        assert_eq!(msgs.len(), 2);
        let first = msgs[0].text_content();
        let (first_line, rest) = first.split_once('\n').expect("tag followed by newline");
        assert!(first_line.starts_with("<current_view kind=\"snippet\" "));
        assert!(first_line.contains("path=\"snippets/dsu/\""));
        assert!(first_line.ends_with(" />"));
        assert_eq!(rest, "给这个板子补注释");

        assert_eq!(msgs[1].text_content(), "不用看左侧，随便聊聊");
    }

    #[test]
    fn static_system_prompt_is_byte_identical_across_active_views() {
        let skills = SkillRegistry::discover(None, None);
        let opts = SystemPromptOptions {
            workspace_open: true,
            workspace_label: Some("demo".to_owned()),
            practice_root_enabled: true,
            read_only: false,
            xcpc_group_index: tool_group_index(),
            workspace_agents_md: None,
        };
        let prompt_a = build_system_prompt(&skills, &opts);
        let prompt_b = build_system_prompt(&skills, &opts);
        assert_eq!(prompt_a, prompt_b);
        assert!(!prompt_a.contains("<current_view"));

        // 6 fixed tool schemas remain invariant as well.
        let tools_a = serde_json::to_string(&fixed_client_tool_definitions()).unwrap();
        let tools_b = serde_json::to_string(&fixed_client_tool_definitions()).unwrap();
        assert_eq!(tools_a, tools_b);
        assert_eq!(fixed_client_tool_definitions().len(), 6);
    }

    struct SlowKeyringBackend {
        delay: std::time::Duration,
        secret: String,
    }

    impl KeyringBackend for SlowKeyringBackend {
        fn get(&self, _service: &str, _user: &str) -> Result<Option<String>, String> {
            std::thread::sleep(self.delay);
            Ok(Some(self.secret.clone()))
        }

        fn set(&self, _service: &str, _user: &str, _secret: &str) -> Result<(), String> {
            Ok(())
        }

        fn delete(&self, _service: &str, _user: &str) -> Result<(), String> {
            Ok(())
        }
    }

    struct GatedKeyringBackend {
        entered: tokio::sync::mpsc::UnboundedSender<()>,
        release: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        secret: String,
    }

    impl KeyringBackend for GatedKeyringBackend {
        fn get(&self, _service: &str, _user: &str) -> Result<Option<String>, String> {
            let _ = self.entered.send(());
            if let Ok(guard) = self.release.lock()
                && let Some(rx) = guard.as_ref()
            {
                let _ = rx.recv();
            }
            Ok(Some(self.secret.clone()))
        }

        fn set(&self, _service: &str, _user: &str, _secret: &str) -> Result<(), String> {
            Ok(())
        }

        fn delete(&self, _service: &str, _user: &str) -> Result<(), String> {
            Ok(())
        }
    }

    async fn spawn_mock_openai_server() -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    if first_line.starts_with("GET ") && first_line.contains("/models") {
                        let body = r#"{"object":"list","data":[{"id":"gpt-4o","owned_by":"mock"},{"id":"deepseek-chat","owned_by":"mock"}]}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else {
                        let body = concat!(
                            "data: {\"id\":\"cmpl-mock\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Mock reply\"},\"finish_reason\":\"stop\"}]}\n\n",
                            "data: {\"id\":\"cmpl-mock\",\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":4}}\n\n",
                            "data: [DONE]\n\n"
                        );
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    }
                });
            }
        });
        (addr, handle)
    }

    fn setup_populated_fixture(data_dir: &Path, ws_dir: &Path, base_url: &str) -> (String, String) {
        use crate::config::{ModelConfig, ProviderConfig, save_ai_config};

        let _ = xcpc_storage::init_workspace(ws_dir).unwrap();
        std::fs::write(
            ws_dir.join("AGENTS.md"),
            "# Workspace Agent Rules\nBe fast.\n",
        )
        .unwrap();

        // Populate disk skills in both <dataDir>/skills and <workspace>/.agents/skills.
        for i in 0..8 {
            let skill_dir = data_dir.join("skills").join(format!("user-skill-{i}"));
            std::fs::create_dir_all(skill_dir.join("references")).unwrap();
            std::fs::write(
                skill_dir.join("SKILL.md"),
                format!(
                    "---\nname: user-skill-{i}\ndescription: fixture skill {i}\n---\nBody {i}\n"
                ),
            )
            .unwrap();
            std::fs::write(
                skill_dir.join("references/ref.md"),
                format!("Reference material {i}\n"),
            )
            .unwrap();
        }
        for i in 0..6 {
            let skill_dir = ws_dir.join(".agents/skills").join(format!("ws-skill-{i}"));
            std::fs::create_dir_all(&skill_dir).unwrap();
            std::fs::write(
                skill_dir.join("SKILL.md"),
                format!(
                    "---\nname: ws-skill-{i}\ndescription: workspace skill {i}\n---\nBody {i}\n"
                ),
            )
            .unwrap();
        }

        let cfg = AiConfig {
            default_provider: Some("mock".into()),
            default_model: Some("gpt-4o".into()),
            max_tool_steps: 10,
            proxy: None,
            providers: vec![ProviderConfig {
                id: "mock".into(),
                name: "Mock Provider".into(),
                protocol: WireProtocol::ChatCompletions,
                base_url: base_url.to_owned(),
                api_key_env: None,
                headers: BTreeMap::new(),
                temperature: None,
                models: vec![ModelConfig {
                    id: "gpt-4o".into(),
                    name: "GPT-4o".into(),
                    vision: true,
                    reasoning_effort: ReasoningEffort::Default,
                }],
            }],
        };
        save_ai_config(data_dir, &cfg).unwrap();

        let store = SessionStore::new(data_dir);
        let header = store
            .create_session(Some(ws_dir), Some("mock"), Some("gpt-4o"))
            .unwrap();
        let img_blob = store
            .store_blob(
                &header.bucket_id,
                &[0x89, b'P', b'N', b'G', 0, 1, 2, 3],
                "png",
            )
            .unwrap();
        for i in 0..10 {
            store
                .append_event(
                    &header.bucket_id,
                    &header.session_id,
                    &SessionEvent::UserMessage {
                        id: format!("u-{i}"),
                        text: format!("Question {i}"),
                        images: if i % 3 == 0 {
                            vec![img_blob.clone()]
                        } else {
                            Vec::new()
                        },
                        view_context: None,
                        created_at: "2026-12-22T00:00:00Z".to_owned(),
                    },
                )
                .unwrap();
            store
                .append_event(
                    &header.bucket_id,
                    &header.session_id,
                    &SessionEvent::AssistantMessage {
                        id: format!("a-{i}"),
                        text: format!("Answer {i}"),
                        thinking: None,
                        encrypted_content: None,
                        tool_calls: Vec::new(),
                        created_at: "2026-12-22T00:00:01Z".to_owned(),
                    },
                )
                .unwrap();
        }
        (header.bucket_id, header.session_id)
    }

    async fn measure_max_tick_lag<F, T>(fut: F) -> (T, std::time::Duration)
    where
        F: std::future::Future<Output = T>,
    {
        use std::sync::atomic::AtomicBool;
        use std::time::{Duration, Instant};

        let period = Duration::from_millis(5);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();

        let monitor = tokio::spawn(async move {
            let mut interval = tokio::time::interval(period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            interval.tick().await;
            let mut last = Instant::now();
            let _ = ready_tx.send(());
            let mut max_lag = Duration::ZERO;
            loop {
                interval.tick().await;
                let now = Instant::now();
                let lag = now.saturating_duration_since(last).saturating_sub(period);
                if lag > max_lag {
                    max_lag = lag;
                }
                last = now;
                if stop_bg.load(Ordering::Relaxed) {
                    break;
                }
            }
            max_lag
        });

        // Ensure the monitor task has armed its interval and parked on the next tick.
        let _ = ready_rx.await;
        tokio::task::yield_now().await;
        let out = fut.await;
        stop.store(true, Ordering::Relaxed);
        let max_lag = monitor.await.unwrap();
        (out, max_lag)
    }

    #[test]
    fn single_worker_runtime_poll_lag_drops_from_blocking_baseline_for_turns_compact_and_probes() {
        use std::time::Duration;

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async {
            let data_dir = tempfile::tempdir().unwrap();
            let ws_dir = tempfile::tempdir().unwrap();
            let (addr, server_handle) = spawn_mock_openai_server().await;
            let base_url = format!("http://{addr}/v1");
            let (bucket_id, session_id) =
                setup_populated_fixture(data_dir.path(), ws_dir.path(), &base_url);

            let slow_keyring: Arc<dyn KeyringBackend> = Arc::new(SlowKeyringBackend {
                delay: Duration::from_millis(110),
                secret: "sk-bench-secret".to_owned(),
            });

            // 1. Baseline: running synchronous startup/compact/probe work directly on the single
            // Tokio worker thread stalls the 5ms interval monitor by >= 100ms.
            let (_, baseline_start_lag) = measure_max_tick_lag(async {
                let req = AiStartTurnRequestJs {
                    session_id: session_id.clone(),
                    user_text: Some("baseline turn".into()),
                    mode: Some("agent".into()),
                    ..Default::default()
                };
                let res = prepare_start_turn(
                    data_dir.path(),
                    Some(ws_dir.path().to_path_buf()),
                    None,
                    FontOptions::default(),
                    req,
                    Some(Arc::clone(&slow_keyring)),
                );
                assert!(res.is_ok());
            })
            .await;

            let (_, baseline_compact_lag) = measure_max_tick_lag(async {
                let req = AiCompactSessionRequestJs {
                    session_id: session_id.clone(),
                    provider_id: None,
                    model_id: None,
                };
                let res = prepare_compact_session(
                    data_dir.path(),
                    Some(ws_dir.path()),
                    &req,
                    Some(Arc::clone(&slow_keyring)),
                );
                assert!(res.is_ok());
            })
            .await;

            let probe_req = AiProbeRequestJs {
                provider_id: "mock".into(),
                protocol: "chat-completions".into(),
                base_url: base_url.clone(),
                ..Default::default()
            };
            let (_, baseline_probe_lag) = measure_max_tick_lag(async {
                let cfg = crate::settings_api::build_probe_client_config_for_test(
                    Some(data_dir.path()),
                    &probe_req,
                    Some(Arc::clone(&slow_keyring)),
                );
                assert!(cfg.is_ok());
            })
            .await;

            assert!(
                baseline_start_lag >= Duration::from_millis(100),
                "expected baseline start_turn lag >= 100ms, got {:?}",
                baseline_start_lag
            );
            assert!(
                baseline_compact_lag >= Duration::from_millis(100),
                "expected baseline compact_session lag >= 100ms, got {:?}",
                baseline_compact_lag
            );
            assert!(
                baseline_probe_lag >= Duration::from_millis(100),
                "expected baseline probe lag >= 100ms, got {:?}",
                baseline_probe_lag
            );

            // 2. Post-fix: start_turn (including post-turn persistence), compact_session,
            // test_provider_connection, and fetch_provider_models all keep lag < 15ms.
            let runtime = Arc::new(DesktopAgentRuntime::with_keyring_backend(Arc::clone(
                &slow_keyring,
            )));

            let (start_res, post_start_lag) = measure_max_tick_lag(async {
                let res = runtime
                    .start_turn(
                        Some(data_dir.path().to_path_buf()),
                        Some(ws_dir.path().to_path_buf()),
                        None,
                        FontOptions::default(),
                        AiStartTurnRequestJs {
                            session_id: session_id.clone(),
                            user_text: Some("async turn".into()),
                            mode: Some("agent".into()),
                            ..Default::default()
                        },
                    )
                    .await;
                assert!(res.ok, "{:?}", res.error);
                let mut saw_complete = false;
                while let Some(ev) = runtime.next_event().await {
                    if matches!(ev, AiDesktopEventJs::TurnComplete { .. }) {
                        saw_complete = true;
                        break;
                    }
                }
                assert!(saw_complete, "expected turn_complete event");
                res
            })
            .await;
            assert!(start_res.ok);

            // Verify post-turn persistence wrote the assistant reply and usage before TurnComplete.
            let store = SessionStore::new(data_dir.path());
            let record = store.load_session(&bucket_id, &session_id).unwrap();
            assert!(record.events.iter().any(|ev| matches!(
                ev,
                SessionEvent::AssistantMessage { text, .. } if text == "Mock reply"
            )));
            assert!(
                record
                    .events
                    .iter()
                    .any(|ev| matches!(ev, SessionEvent::Usage { input_tokens: 12, .. }))
            );

            let (compact_res, post_compact_lag) = measure_max_tick_lag(async {
                runtime
                    .compact_session(
                        Some(data_dir.path().to_path_buf()),
                        Some(ws_dir.path().to_path_buf()),
                        AiCompactSessionRequestJs {
                            session_id: session_id.clone(),
                            provider_id: None,
                            model_id: None,
                        },
                    )
                    .await
            })
            .await;
            assert!(compact_res.ok, "{:?}", compact_res.error);
            let record_after_compact = store.load_session(&bucket_id, &session_id).unwrap();
            assert!(record_after_compact.events.iter().any(|ev| matches!(
                ev,
                SessionEvent::CompactCheckpoint { summary, .. } if summary == "Mock reply"
            )));

            let (conn_res, post_conn_lag) = measure_max_tick_lag(async {
                crate::settings_api::test_provider_connection_with_keyring(
                    Some(data_dir.path().to_path_buf()),
                    probe_req.clone(),
                    Some(Arc::clone(&slow_keyring)),
                )
                .await
            })
            .await;
            assert!(conn_res.ok, "{:?}", conn_res.error);

            let (models_res, post_models_lag) = measure_max_tick_lag(async {
                crate::settings_api::fetch_provider_models_with_keyring(
                    Some(data_dir.path().to_path_buf()),
                    probe_req,
                    Some(Arc::clone(&slow_keyring)),
                )
                .await
            })
            .await;
            assert!(models_res.ok, "{:?}", models_res.error);

            eprintln!(
                "single-worker 5ms interval max lag: baseline(start={:?}, compact={:?}, probe={:?}) -> post-fix(start={:?}, compact={:?}, test_conn={:?}, fetch_models={:?})",
                baseline_start_lag,
                baseline_compact_lag,
                baseline_probe_lag,
                post_start_lag,
                post_compact_lag,
                post_conn_lag,
                post_models_lag
            );

            let budget = Duration::from_millis(15);
            assert!(
                post_start_lag < budget,
                "expected post-fix start_turn lag < 15ms, got {:?}",
                post_start_lag
            );
            assert!(
                post_compact_lag < budget,
                "expected post-fix compact_session lag < 15ms, got {:?}",
                post_compact_lag
            );
            assert!(
                post_conn_lag < budget,
                "expected post-fix test_provider_connection lag < 15ms, got {:?}",
                post_conn_lag
            );
            assert!(
                post_models_lag < budget,
                "expected post-fix fetch_provider_models lag < 15ms, got {:?}",
                post_models_lag
            );

            server_handle.abort();
        });
    }

    #[tokio::test]
    async fn start_turn_swaps_receiver_without_waiting_for_pending_next_event() {
        use std::time::Duration;

        let data_dir = tempfile::tempdir().unwrap();
        let ws_dir = tempfile::tempdir().unwrap();
        let (addr, server_handle) = spawn_mock_openai_server().await;
        let base_url = format!("http://{addr}/v1");
        let (_bucket_id, session_id) =
            setup_populated_fixture(data_dir.path(), ws_dir.path(), &base_url);

        let fast_keyring: Arc<dyn KeyringBackend> = Arc::new(SlowKeyringBackend {
            delay: Duration::ZERO,
            secret: "sk-fast".to_owned(),
        });
        let runtime = Arc::new(DesktopAgentRuntime::with_keyring_backend(fast_keyring));

        // Install an open prior channel and hold a pending next_event() read on it.
        let (old_tx, old_rx) = mpsc::unbounded_channel::<AiDesktopEventJs>();
        {
            let mut slot = runtime.events_rx.lock().unwrap();
            *slot = Some(Arc::new(tokio::sync::Mutex::new(old_rx)));
        }

        let rt_reader = Arc::clone(&runtime);
        let old_reader = tokio::spawn(async move { rt_reader.next_event().await });
        // Yield so old_reader acquires the inner receiver lock and suspends at recv().await.
        tokio::time::sleep(Duration::from_millis(15)).await;

        // Starting a new turn must complete immediately without waiting for old_reader.
        let start_res = tokio::time::timeout(
            Duration::from_secs(2),
            runtime.start_turn(
                Some(data_dir.path().to_path_buf()),
                Some(ws_dir.path().to_path_buf()),
                None,
                FontOptions::default(),
                AiStartTurnRequestJs {
                    session_id: session_id.clone(),
                    user_text: Some("new turn".into()),
                    mode: Some("agent".into()),
                    ..Default::default()
                },
            ),
        )
        .await
        .expect("start_turn must not block on pending next_event");
        assert!(start_res.ok, "{:?}", start_res.error);

        // Close the old channel so old_reader wakes up with None; it must NOT clear the new slot.
        drop(old_tx);
        assert_eq!(old_reader.await.unwrap(), None);

        // The new turn's receiver must remain installed and deliver events through TurnComplete.
        let mut saw_complete = false;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), runtime.next_event())
            .await
            .expect("new receiver should deliver events")
        {
            if matches!(ev, AiDesktopEventJs::TurnComplete { .. }) {
                saw_complete = true;
                break;
            }
        }
        assert!(
            saw_complete,
            "expected turn_complete from new turn receiver"
        );

        server_handle.abort();
    }

    #[tokio::test]
    async fn concurrent_start_turn_returns_busy_during_blocking_prep_and_clears_on_error_or_cancel()
    {
        use std::time::Duration;

        let data_dir = tempfile::tempdir().unwrap();
        let ws_dir = tempfile::tempdir().unwrap();
        let (addr, server_handle) = spawn_mock_openai_server().await;
        let base_url = format!("http://{addr}/v1");
        let (_bucket_id, session_id) =
            setup_populated_fixture(data_dir.path(), ws_dir.path(), &base_url);

        // Part 1: Concurrent start_turn during spawn_blocking preparation returns "busy",
        // and failing preparation clears the active-turn reservation.
        let (entered_tx, mut entered_rx) = mpsc::unbounded_channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let gated_keyring: Arc<dyn KeyringBackend> = Arc::new(GatedKeyringBackend {
            entered: entered_tx,
            release: std::sync::Mutex::new(Some(release_rx)),
            secret: "sk-gated".to_owned(),
        });
        let runtime = Arc::new(DesktopAgentRuntime::with_keyring_backend(gated_keyring));

        let rt1 = Arc::clone(&runtime);
        let d1 = data_dir.path().to_path_buf();
        let w1 = ws_dir.path().to_path_buf();
        // Use a non-existent session ID so preparation fails after passing the keyring gate.
        let first_task = tokio::spawn(async move {
            rt1.start_turn(
                Some(d1),
                Some(w1),
                None,
                FontOptions::default(),
                AiStartTurnRequestJs {
                    session_id: "missing-session".into(),
                    user_text: Some("hi".into()),
                    mode: Some("agent".into()),
                    ..Default::default()
                },
            )
            .await
        });

        // Wait until first_task is actively executing inside spawn_blocking.
        tokio::time::timeout(Duration::from_secs(2), entered_rx.recv())
            .await
            .expect("first start_turn should enter spawn_blocking")
            .unwrap();

        // Second concurrent start_turn must immediately return "busy".
        let second_res = runtime
            .start_turn(
                Some(data_dir.path().to_path_buf()),
                Some(ws_dir.path().to_path_buf()),
                None,
                FontOptions::default(),
                AiStartTurnRequestJs {
                    session_id: session_id.clone(),
                    user_text: Some("second".into()),
                    mode: Some("agent".into()),
                    ..Default::default()
                },
            )
            .await;
        assert!(!second_res.ok);
        assert_eq!(second_res.code.as_deref(), Some("busy"));

        // Release first_task; it fails on missing session and must clear active_turn.
        release_tx.send(()).unwrap();
        let first_res = first_task.await.unwrap();
        assert!(!first_res.ok);
        assert_eq!(first_res.code.as_deref(), Some("io"));
        assert!(!runtime.is_turn_active());

        // Part 2: Cancelling while start_turn is preparing clears active_turn and returns "cancelled".
        let (entered_tx2, mut entered_rx2) = mpsc::unbounded_channel();
        let (release_tx2, release_rx2) = std::sync::mpsc::channel();
        let gated_keyring2: Arc<dyn KeyringBackend> = Arc::new(GatedKeyringBackend {
            entered: entered_tx2,
            release: std::sync::Mutex::new(Some(release_rx2)),
            secret: "sk-gated-2".to_owned(),
        });
        let runtime2 = Arc::new(DesktopAgentRuntime::with_keyring_backend(gated_keyring2));

        let rt2 = Arc::clone(&runtime2);
        let d2 = data_dir.path().to_path_buf();
        let w2 = ws_dir.path().to_path_buf();
        let sid2 = session_id.clone();
        let cancel_task = tokio::spawn(async move {
            rt2.start_turn(
                Some(d2),
                Some(w2),
                None,
                FontOptions::default(),
                AiStartTurnRequestJs {
                    session_id: sid2,
                    user_text: Some("will cancel".into()),
                    mode: Some("agent".into()),
                    ..Default::default()
                },
            )
            .await
        });

        tokio::time::timeout(Duration::from_secs(2), entered_rx2.recv())
            .await
            .expect("cancel_task should enter spawn_blocking")
            .unwrap();

        runtime2.cancel_active();
        release_tx2.send(()).unwrap();

        let cancel_res = cancel_task.await.unwrap();
        assert!(!cancel_res.ok);
        assert_eq!(cancel_res.code.as_deref(), Some("cancelled"));
        assert!(!runtime2.is_turn_active());

        // Subsequent start_turn on runtime (with no blocking gate left) succeeds cleanly.
        let fast_keyring: Arc<dyn KeyringBackend> = Arc::new(SlowKeyringBackend {
            delay: Duration::ZERO,
            secret: "sk-ok".to_owned(),
        });
        let runtime3 = Arc::new(DesktopAgentRuntime::with_keyring_backend(fast_keyring));
        let ok_res = runtime3
            .start_turn(
                Some(data_dir.path().to_path_buf()),
                Some(ws_dir.path().to_path_buf()),
                None,
                FontOptions::default(),
                AiStartTurnRequestJs {
                    session_id,
                    user_text: Some("after recovery".into()),
                    mode: Some("agent".into()),
                    ..Default::default()
                },
            )
            .await;
        assert!(ok_res.ok, "{:?}", ok_res.error);
        while runtime3.next_event().await.is_some() {}

        server_handle.abort();
    }

    #[test]
    fn desktop_agent_handle_is_lazy_and_cancels_on_drop() {
        let handle = DesktopAgentHandle::new();
        assert!(handle.initialized_runtime().is_none());
        // Safe no-op before initialization.
        handle.cancel_active();
        assert!(handle.initialized_runtime().is_none());

        let rt = handle.runtime();
        assert!(handle.initialized_runtime().is_some());

        let (_turn_id, cancel, mut reservation) = rt.reserve_active_turn().unwrap();
        reservation.disarm();
        assert!(!cancel.is_cancelled());
        drop(handle);
        assert!(cancel.is_cancelled());
        assert!(!rt.is_turn_active());
    }

    #[test]
    fn desktop_agent_handle_settings_delegation_works() {
        let dir = tempfile::tempdir().unwrap();
        let res = DesktopAgentHandle::get_settings(Some(dir.path()));
        assert!(res.ok, "{:?}", res.error);
        let cfg_path = DesktopAgentHandle::ensure_config_file(Some(dir.path())).unwrap();
        assert!(cfg_path.is_file());
    }
}
