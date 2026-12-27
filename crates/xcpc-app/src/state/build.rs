//! Toolchain diagnostics, package build runner, async batch build, and Phase 3D audit/sanitizer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use xcpc_domain::check_id;
use xcpc_storage::{Workspace, WorkspaceIndex};

use super::{BatchTaskSlot, PackageBuildSlot, State};
use crate::types::{
    ActionResult, AdoptSolutionResultJs, BatchStartResultJs, BatchTaskEventJs, BatchTaskItemJs,
    BatchTaskSnapshotJs, JsonReportResultJs, PackageBuildStatusJs, ToolchainStatusJs,
};

impl State {
    /// Cancels any active background batch task and immediately resolves waiting
    /// `next_batch_event` receivers with `"closed"`.
    pub fn stop_batch_task(&self) {
        let Ok(mut slot) = self.jobs.batch_task.lock() else {
            return;
        };
        if let Some(ref flag) = slot.cancel_flag {
            flag.store(true, Ordering::Relaxed);
        }
        let old_id = slot.task_id;
        slot.running = false;
        slot.snapshot.running = false;
        slot.snapshot.cancelled = true;
        slot.cancel_flag = None;
        if let Some(tx) = slot.close_tx.take() {
            let _ = tx.send(BatchTaskEventJs::closed(old_id, slot.snapshot.clone()));
        }
        slot.event_rx = None;
        let next_id = slot.task_id.wrapping_add(1).max(1);
        slot.task_id = next_id;
        slot.kind = "idle".to_owned();
        slot.snapshot = BatchTaskSnapshotJs {
            task_id: next_id,
            kind: "idle".to_owned(),
            ..Default::default()
        };
    }

    // ---- Phase 3A: Local Polygon toolchain & package build -----------------------------

    pub fn toolchain_status(&self) -> ToolchainStatusJs {
        let override_path = {
            let core = self.session.core.lock().unwrap();
            core.prefs.app.cxx_override.clone()
        };
        let status = xcpc_judge::detect_toolchain(override_path.as_deref().map(Path::new));
        status.into()
    }

    pub fn set_cxx_override(&self, path: Option<String>) -> ToolchainStatusJs {
        let trimmed = path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if let Some(ref candidate) = trimmed
            && let Err(e) = xcpc_judge::validate_compiler_path(Path::new(candidate))
        {
            let existing = {
                let core = self.session.core.lock().unwrap();
                core.prefs.app.cxx_override.clone()
            };
            let mut status: ToolchainStatusJs =
                xcpc_judge::detect_toolchain(existing.as_deref().map(Path::new)).into();
            status.error = Some(e.to_string());
            return status;
        }
        let override_path = {
            let mut core = self.session.core.lock().unwrap();
            core.prefs.set_cxx_override(trimmed.as_deref());
            core.prefs.persist(self.data_dir.as_deref());
            core.prefs.app.cxx_override.clone()
        };
        xcpc_judge::detect_toolchain(override_path.as_deref().map(Path::new)).into()
    }

    /// Validates and persists global C++ compile defaults (`defaultCppStd`, `defineLocal`,
    /// `extraCompileFlags`) into `prefs.json`.
    pub fn set_compile_defaults(
        &self,
        default_cpp_std: Option<String>,
        define_local: bool,
        extra_flags_raw: String,
    ) -> JsonReportResultJs {
        let std_normalized = match default_cpp_std
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => match xcpc_judge::CppStd::parse(raw) {
                Some(std) => Some(std.as_str().to_owned()),
                None => {
                    return JsonReportResultJs::err(
                        "invalid_cpp_std",
                        format!("不支持的 C++ 标准：{raw}"),
                    );
                }
            },
            None => None,
        };
        let extra_flags = match xcpc_judge::parse_extra_flags(&extra_flags_raw) {
            Ok(flags) => flags,
            Err(e) => {
                return JsonReportResultJs::err("invalid_compile_flags", e.human_message());
            }
        };
        let saved = {
            let mut core = self.session.core.lock().unwrap();
            core.prefs
                .set_compile_defaults(std_normalized.as_deref(), define_local, extra_flags);
            core.prefs.persist(self.data_dir.as_deref());
            crate::prefs::CompileDefaults::from_app_prefs(&core.prefs.app)
        };
        match serde_json::to_string(&saved) {
            Ok(json) => JsonReportResultJs::ok(Some(json), None),
            Err(e) => JsonReportResultJs::err("internal", format!("序列化编译设置失败：{e}")),
        }
    }

    // ---- Phase 11A: Competitor C++ environment assistant (`xcpc env`) ------------------

    fn env_context(
        &self,
    ) -> (
        Option<PathBuf>,
        Option<PathBuf>,
        Option<PathBuf>,
        crate::prefs::ResolvedCompileSettings,
    ) {
        let core = self.session.core.lock().unwrap();
        let cxx_override = core.prefs.app.cxx_override.clone().map(PathBuf::from);
        let ws_root = core.workspace.as_ref().map(|ws| ws.root().to_path_buf());
        let snippets_dir = ws_root.as_ref().map(|r| r.join("snippets"));
        let global = crate::prefs::CompileDefaults::from_app_prefs(&core.prefs.app);
        let compile = crate::prefs::resolve_compile_settings(None, None, &global);
        (cxx_override, ws_root, snippets_dir, compile)
    }

    pub fn env_doctor(
        &self,
        target_dir: Option<String>,
        companion_port: Option<u16>,
    ) -> JsonReportResultJs {
        let (cxx_override, ws_root, _, compile) = self.env_context();
        let resolved_target = target_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or(ws_root);
        // Probe the receiver's own port, and do not call it occupied while we are the listener.
        let port = companion_port.unwrap_or_else(|| {
            self.practice_config()
                .effective_companion_ports()
                .first()
                .copied()
                .unwrap_or(xcpc_judge::DEFAULT_COMPANION_PORT)
        });
        let companion_listening = self
            .services
            .companion
            .status()
            .ports
            .iter()
            .any(|p| p.port == port && p.ok);
        let opts = xcpc_judge::EnvDoctorOptions {
            cxx_override,
            cache_root: None,
            target_dir: resolved_target,
            companion_port: port,
            companion_listening,
            pch_spec: compile.to_pch_spec(false),
        };
        let report = xcpc_judge::run_env_doctor(&opts);
        match serde_json::to_string(&report) {
            Ok(json) => JsonReportResultJs::ok(Some(json), None),
            Err(e) => JsonReportResultJs::err("internal", format!("序列化环境体检报告失败：{e}")),
        }
    }

    pub fn env_pch_status(&self) -> JsonReportResultJs {
        let (cxx_override, _, _, compile) = self.env_context();
        let opts = xcpc_judge::PchOptions {
            cxx_override,
            spec: compile.to_pch_spec(false),
            ..Default::default()
        };
        let report = xcpc_judge::pch_status(&opts);
        match serde_json::to_string(&report) {
            Ok(json) => JsonReportResultJs::ok(Some(json), None),
            Err(e) => JsonReportResultJs::err("internal", format!("序列化 PCH 状态失败：{e}")),
        }
    }

    pub fn env_pch_build(&self, force: bool) -> JsonReportResultJs {
        let (cxx_override, _, _, compile) = self.env_context();
        let opts = xcpc_judge::PchOptions {
            cxx_override,
            spec: compile.to_pch_spec(false),
            force,
            ..Default::default()
        };
        match xcpc_judge::build_pch(&opts) {
            Ok(res) => match serde_json::to_string(&res) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(e) => JsonReportResultJs::err("internal", format!("序列化 PCH 结果失败：{e}")),
            },
            Err(e) => JsonReportResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn env_pch_clean(&self, fingerprint: Option<String>) -> JsonReportResultJs {
        let fp = fingerprint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match xcpc_judge::clean_pch(None, fp) {
            Ok(res) => match serde_json::to_string(&res) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(e) => {
                    JsonReportResultJs::err("internal", format!("序列化 PCH 清理结果失败：{e}"))
                }
            },
            Err(e) => JsonReportResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn env_setup(
        &self,
        target_dir: Option<String>,
        editor: Option<String>,
    ) -> JsonReportResultJs {
        let (cxx_override, ws_root, snippets_dir, compile) = self.env_context();
        let Some(resolved_target) = target_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or(ws_root)
        else {
            return JsonReportResultJs::err(
                "invalid_config",
                "请先打开工作区或指定编辑器配置目标目录。",
            );
        };
        let editor_raw = editor.as_deref().unwrap_or("all");
        let Some(target) = xcpc_judge::EditorTarget::parse(editor_raw) else {
            return JsonReportResultJs::err(
                "invalid_config",
                format!("不支持的编辑器目标：{editor_raw}（可选 vscode、clangd、all）"),
            );
        };
        let mut opts = xcpc_judge::EditorSetupOptions::new(resolved_target);
        opts.target = target;
        opts.std = compile.std;
        opts.define_local = compile.define_local;
        opts.extra_flags = compile.extra_flags;
        opts.cxx_override = cxx_override;
        opts.snippets_dir = snippets_dir;
        match xcpc_judge::setup_editor_configs(&opts) {
            Ok(report) => match serde_json::to_string(&report) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(e) => {
                    JsonReportResultJs::err("internal", format!("序列化编辑器配置结果失败：{e}"))
                }
            },
            Err(e) => JsonReportResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn start_package_build(
        &self,
        slug: &str,
        mode: &str,
        tests: Option<Vec<String>>,
        solutions: Option<Vec<String>>,
        contest_id: Option<String>,
    ) -> ActionResult {
        let (ws, cxx_override) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace.clone(), core.prefs.app.cxx_override.clone())
        };
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        if let Err(e) = check_id(slug) {
            return ActionResult::err("invalid_id", e.to_string());
        }

        let is_sanitize = mode.eq_ignore_ascii_case("sanitize");
        let build_mode = if mode.eq_ignore_ascii_case("verify") {
            xcpc_judge::BuildMode::Verify
        } else {
            xcpc_judge::BuildMode::Debug
        };
        let mode_label = if is_sanitize {
            "sanitize"
        } else {
            match build_mode {
                xcpc_judge::BuildMode::Verify => "verify",
                xcpc_judge::BuildMode::Debug => "debug",
            }
        };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let my_seq = match self.claim_package_build_slot(slug, mode_label, cancel_flag.clone()) {
            Ok(seq) => seq,
            Err(err) => return err,
        };

        let tests_vec = tests.unwrap_or_default();
        let solutions_vec = solutions.unwrap_or_default();
        let cxx_path = cxx_override.map(PathBuf::from);
        let opts = xcpc_judge::BuildOptions {
            mode: build_mode,
            tests: tests_vec.clone(),
            solutions: solutions_vec.clone(),
            cxx_override: cxx_path.clone(),
            contest: contest_id,
            ..Default::default()
        };
        let sanitize_opts = xcpc_judge::SanitizeOptions {
            tests: tests_vec,
            solutions: solutions_vec,
            cxx_override: cxx_path,
            ..Default::default()
        };
        let slot_arc = self.jobs.package_build.clone();
        let revision_arc = self.session.revision.clone();
        let slug_owned = slug.to_owned();

        let spawned = std::thread::Builder::new()
            .name("xcpc-pkg-build".into())
            .spawn(move || {
                let slot_for_cb = slot_arc.clone();
                let progress_cb = move |ev: xcpc_judge::ProgressEvent| {
                    let Ok(mut slot) = slot_for_cb.lock() else {
                        return;
                    };
                    if slot.seq == my_seq {
                        apply_package_build_progress(&mut slot, ev);
                    }
                };

                let serialized_result = run_package_build_or_sanitize(
                    &ws,
                    &slug_owned,
                    is_sanitize,
                    &opts,
                    &sanitize_opts,
                    cancel_flag,
                    &progress_cb,
                );

                if let Ok(mut slot) = slot_arc.lock()
                    && slot.seq == my_seq
                {
                    finish_package_build_slot(&mut slot, serialized_result);
                }
                revision_arc.fetch_add(1, Ordering::AcqRel);
            });

        if let Err(e) = spawned {
            let mut slot = self.jobs.package_build.lock().unwrap();
            if slot.seq == my_seq {
                slot.running = false;
                slot.cancel_flag = None;
                slot.error = Some(format!("spawn build thread failed: {e}"));
            }
            return ActionResult::err("io", format!("spawn build thread failed: {e}"));
        }

        ActionResult::ok()
    }

    /// Spawns a background thread to run `xcpc_judge::stress_package_observed` using the shared
    /// `PackageBuildSlot` with mode `"stress"`. Reuses `cancel_package_build` and
    /// `package_build_status` for live seed progress and cancellation.
    pub fn start_package_stress(
        &self,
        slug: &str,
        generator: &str,
        args: &str,
        solutions: Option<Vec<String>>,
        max_iter: Option<u32>,
        timeout_secs: Option<u64>,
    ) -> ActionResult {
        let (ws, cxx_override) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace.clone(), core.prefs.app.cxx_override.clone())
        };
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return ActionResult::err("read_only", "workspace is read-only");
        }
        if let Err(e) = check_id(slug) {
            return ActionResult::err("invalid_id", e.to_string());
        }
        let gen_name = generator.trim();
        if gen_name.is_empty() {
            return ActionResult::err("invalid_config", "stress testing requires a generator");
        }

        let max_iter_val = max_iter.unwrap_or(100).clamp(1, 100_000);
        let timeout_val = timeout_secs.unwrap_or(30).clamp(1, 600);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let my_seq = match self.claim_package_build_slot(slug, "stress", cancel_flag.clone()) {
            Ok(seq) => seq,
            Err(err) => return err,
        };
        {
            let mut slot = self.jobs.package_build.lock().unwrap();
            if slot.seq == my_seq {
                slot.phase = Some("stress".to_owned());
                slot.total = max_iter_val;
                slot.stress_progress = Some(progress.clone());
            }
        }

        let opts = xcpc_judge::StressOptions {
            generator: gen_name.to_owned(),
            args: args.to_owned(),
            solutions: solutions.unwrap_or_default(),
            max_iter: max_iter_val,
            timeout_secs: timeout_val,
            cxx_override: cxx_override.map(PathBuf::from),
            cache_dir: None,
        };
        let slot_arc = self.jobs.package_build.clone();
        let revision_arc = self.session.revision.clone();
        let slug_owned = slug.to_owned();

        let spawned = std::thread::Builder::new()
            .name("xcpc-pkg-stress".into())
            .spawn(move || {
                let result = xcpc_judge::stress_package_observed(
                    &ws,
                    &slug_owned,
                    &opts,
                    Some(cancel_flag),
                    Some(progress),
                );
                let final_iterations = result.as_ref().map(|r| r.iterations_run).ok();
                let serialized_result = result.and_then(|res| {
                    serde_json::to_string(&res).map_err(|e| {
                        xcpc_judge::JudgeError::InvalidConfig(format!(
                            "serialize stress report failed: {e}"
                        ))
                    })
                });
                if let Ok(mut slot) = slot_arc.lock()
                    && slot.seq == my_seq
                {
                    if let Some(iters) = final_iterations {
                        slot.completed = iters;
                    }
                    finish_package_build_slot(&mut slot, serialized_result);
                }
                revision_arc.fetch_add(1, Ordering::AcqRel);
            });

        if let Err(e) = spawned {
            let mut slot = self.jobs.package_build.lock().unwrap();
            if slot.seq == my_seq {
                slot.running = false;
                slot.cancel_flag = None;
                slot.stress_progress = None;
                slot.error = Some(format!("spawn stress thread failed: {e}"));
            }
            return ActionResult::err("io", format!("spawn stress thread failed: {e}"));
        }

        ActionResult::ok()
    }

    pub fn cancel_package_build(&self) -> ActionResult {
        let mut slot = self.jobs.package_build.lock().unwrap();
        if let Some(ref flag) = slot.cancel_flag {
            flag.store(true, Ordering::Relaxed);
            slot.cancelled = true;
        }
        ActionResult::ok()
    }

    pub fn package_build_status(&self) -> PackageBuildStatusJs {
        let mut slot = self.jobs.package_build.lock().unwrap();
        let live_cells_json = if slot.live_cells.is_empty() {
            None
        } else {
            if slot.live_cells_json_cache.is_none() {
                slot.live_cells_json_cache = serde_json::to_string(&slot.live_cells).ok();
            }
            slot.live_cells_json_cache.clone()
        };
        let completed = slot
            .stress_progress
            .as_ref()
            .map_or(slot.completed, |p| p.load(Ordering::Relaxed) as u32);
        PackageBuildStatusJs {
            seq: slot.seq,
            running: slot.running,
            slug: slot.slug.clone(),
            mode: slot.mode.clone(),
            cancelled: slot.cancelled,
            phase: slot.phase.clone(),
            detail: slot.detail.clone(),
            completed,
            total: slot.total,
            report_json: slot.report_json.clone(),
            live_cells_json,
            error: slot.error.clone(),
        }
    }

    // ---- Phase 3B+: Polling-free async batch task streaming ----------------------------

    pub fn start_batch_build(
        self: &Arc<Self>,
        ids: Vec<String>,
        mode: String,
        contest_id: Option<String>,
    ) -> BatchStartResultJs {
        let unique_ids = dedup_ids_preserve_order(&ids);
        if unique_ids.is_empty() {
            return BatchStartResultJs::err("invalid_argument", "请至少选择一道题目。");
        }
        let is_sanitize = mode.eq_ignore_ascii_case("sanitize");
        let (build_mode, kind) = if is_sanitize {
            (xcpc_judge::BuildMode::Verify, "build_sanitize")
        } else if mode.eq_ignore_ascii_case("verify") {
            (xcpc_judge::BuildMode::Verify, "build_verify")
        } else if mode.eq_ignore_ascii_case("debug") {
            (xcpc_judge::BuildMode::Debug, "build_debug")
        } else {
            return BatchStartResultJs::err(
                "invalid_mode",
                format!("不支持的构建模式：{mode}（期望 verify、debug 或 sanitize）"),
            );
        };

        let (ws, cxx_override) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace.clone(), core.prefs.app.cxx_override.clone())
        };
        let Some(ws) = ws else {
            return BatchStartResultJs::err("no_workspace", "没有打开的工作区。");
        };
        if ws.is_read_only() {
            return BatchStartResultJs::err(
                "read_only",
                xcpc_storage::Error::ReadOnly.human_message(),
            );
        }

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<BatchTaskEventJs>();
        let my_task_id = match self.claim_batch_task_slot(
            kind,
            &unique_ids,
            cancel_flag.clone(),
            tx.clone(),
            rx,
        ) {
            Ok(id) => id,
            Err(err) => return err,
        };

        let cxx_path = cxx_override.map(PathBuf::from);
        let opts = xcpc_judge::BuildOptions {
            mode: build_mode,
            cxx_override: cxx_path.clone(),
            contest: contest_id,
            ..Default::default()
        };
        let sanitize_opts = xcpc_judge::SanitizeOptions {
            cxx_override: cxx_path,
            ..Default::default()
        };
        let slot_arc = self.jobs.batch_task.clone();
        let weak_state = Arc::downgrade(self);
        let revision_arc = self.session.revision.clone();

        let spawned = std::thread::Builder::new()
            .name("xcpc-batch-build".into())
            .spawn(move || {
                run_batch_build_worker(
                    &ws,
                    &unique_ids,
                    is_sanitize,
                    &opts,
                    &sanitize_opts,
                    cancel_flag,
                    my_task_id,
                    slot_arc,
                    weak_state,
                    revision_arc,
                    tx,
                );
            });

        if let Err(e) = spawned {
            return self.fail_batch_task_spawn(my_task_id, "spawn batch build thread failed", e);
        }

        BatchStartResultJs::ok(my_task_id)
    }

    fn claim_package_build_slot(
        &self,
        slug: &str,
        mode_label: &str,
        cancel_flag: Arc<AtomicBool>,
    ) -> Result<u32, ActionResult> {
        let mut slot = self.jobs.package_build.lock().unwrap();
        if slot.running {
            return Err(ActionResult::err(
                "build_in_progress",
                "package build already running",
            ));
        }
        let next_seq = slot.seq.wrapping_add(1);
        *slot = PackageBuildSlot {
            seq: next_seq,
            running: true,
            slug: Some(slug.to_owned()),
            mode: Some(mode_label.to_owned()),
            cancel_flag: Some(cancel_flag),
            cancelled: false,
            phase: Some("compiling".to_owned()),
            detail: None,
            completed: 0,
            total: 0,
            stress_progress: None,
            live_cells: Vec::new(),
            live_cells_index: HashMap::new(),
            live_cells_json_cache: None,
            report_json: None,
            error: None,
        };
        Ok(next_seq)
    }

    pub(super) fn claim_batch_task_slot(
        &self,
        kind: &str,
        unique_ids: &[String],
        cancel_flag: Arc<AtomicBool>,
        tx: mpsc::Sender<BatchTaskEventJs>,
        rx: mpsc::Receiver<BatchTaskEventJs>,
    ) -> Result<u32, BatchStartResultJs> {
        let initial_items: Vec<BatchTaskItemJs> = unique_ids
            .iter()
            .map(|id| BatchTaskItemJs {
                problem_id: id.clone(),
                status: "pending".to_owned(),
                ..Default::default()
            })
            .collect();
        let total = initial_items.len() as u32;
        let mut slot = self.jobs.batch_task.lock().unwrap();
        if slot.running {
            return Err(BatchStartResultJs::err(
                "batch_task_in_progress",
                "已有批量任务正在运行，请等待完成或先取消。",
            ));
        }
        let next_id = slot.task_id.wrapping_add(1).max(1);
        let snapshot = BatchTaskSnapshotJs {
            task_id: next_id,
            running: true,
            kind: kind.to_owned(),
            total,
            items: initial_items,
            ..Default::default()
        };
        *slot = BatchTaskSlot {
            task_id: next_id,
            running: true,
            kind: kind.to_owned(),
            cancel_flag: Some(cancel_flag),
            close_tx: Some(tx),
            event_rx: Some(Arc::new(Mutex::new(rx))),
            snapshot,
        };
        Ok(next_id)
    }

    pub(super) fn fail_batch_task_spawn(
        &self,
        task_id: u32,
        prefix: &str,
        err: std::io::Error,
    ) -> BatchStartResultJs {
        let msg = format!("{prefix}: {err}");
        let mut slot = self.jobs.batch_task.lock().unwrap();
        if slot.task_id == task_id {
            slot.running = false;
            slot.snapshot.running = false;
            slot.cancel_flag = None;
            slot.close_tx = None;
            slot.event_rx = None;
            slot.snapshot.error = Some(msg.clone());
            slot.snapshot.code = Some("io".to_owned());
        }
        BatchStartResultJs::err("io", msg)
    }

    pub fn cancel_batch_task(&self) -> ActionResult {
        let mut slot = self.jobs.batch_task.lock().unwrap();
        if let Some(ref flag) = slot.cancel_flag {
            flag.store(true, Ordering::Relaxed);
            slot.snapshot.cancelled = true;
        }
        ActionResult::ok()
    }

    pub fn batch_task_status(&self) -> BatchTaskSnapshotJs {
        self.jobs.batch_task.lock().unwrap().snapshot.clone()
    }

    pub fn batch_event_receiver(
        &self,
        task_id: u32,
    ) -> (
        Option<Arc<Mutex<mpsc::Receiver<BatchTaskEventJs>>>>,
        BatchTaskSnapshotJs,
    ) {
        let slot = self.jobs.batch_task.lock().unwrap();
        if slot.task_id == task_id {
            (slot.event_rx.clone(), slot.snapshot.clone())
        } else {
            (None, slot.snapshot.clone())
        }
    }

    // ---- Phase 3D: Sanitizer, external trial run, adopt & contest readiness audit ------

    pub fn load_sanitizer_report(&self, slug: &str) -> JsonReportResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace open");
        };
        if let Err(e) = check_id(slug) {
            return JsonReportResultJs::err("invalid_id", e.to_string());
        }
        match xcpc_judge::load_sanitizer_report(&ws, slug) {
            Some(report) => match serde_json::to_string(&report) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(e) => {
                    JsonReportResultJs::err("io", format!("serialize sanitizer report failed: {e}"))
                }
            },
            None => JsonReportResultJs::ok(None, None),
        }
    }

    pub fn sanitize_problem(
        &self,
        slug: &str,
        tests: Option<Vec<String>>,
        solutions: Option<Vec<String>>,
    ) -> JsonReportResultJs {
        let (ws, cxx_override) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace.clone(), core.prefs.app.cxx_override.clone())
        };
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return JsonReportResultJs::err(
                "read_only",
                xcpc_storage::Error::ReadOnly.human_message(),
            );
        }
        if let Err(e) = check_id(slug) {
            return JsonReportResultJs::err("invalid_id", e.to_string());
        }
        let opts = xcpc_judge::SanitizeOptions {
            tests: tests.unwrap_or_default(),
            solutions: solutions.unwrap_or_default(),
            cxx_override: cxx_override.map(PathBuf::from),
            ..Default::default()
        };
        match xcpc_judge::sanitize_package(&ws, slug, &opts, None, None) {
            Ok(report) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                match serde_json::to_string(&report) {
                    Ok(json) => JsonReportResultJs::ok(Some(json), None),
                    Err(e) => JsonReportResultJs::err(
                        "io",
                        format!("serialize sanitizer report failed: {e}"),
                    ),
                }
            }
            Err(e) => JsonReportResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn run_external_problem_solutions(
        &self,
        slug: &str,
        files: &[PathBuf],
        auto_build: bool,
    ) -> JsonReportResultJs {
        let (ws, cxx_override) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace.clone(), core.prefs.app.cxx_override.clone())
        };
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace open");
        };
        if let Err(e) = check_id(slug) {
            return JsonReportResultJs::err("invalid_id", e.to_string());
        }
        let opts = xcpc_judge::ExternalRunOptions {
            auto_build: auto_build && !ws.is_read_only(),
            cxx_override: cxx_override.map(PathBuf::from),
            ..Default::default()
        };
        match xcpc_judge::run_external_solutions_for_problem(&ws, slug, files, &opts, None) {
            Ok(report) => {
                let md = xcpc_judge::render_external_problem_markdown(&report);
                match serde_json::to_string(&report) {
                    Ok(json) => JsonReportResultJs::ok(Some(json), Some(md)),
                    Err(e) => JsonReportResultJs::err(
                        "io",
                        format!("serialize external report failed: {e}"),
                    ),
                }
            }
            Err(e) => JsonReportResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn run_external_contest_solutions(
        &self,
        contest_id: &str,
        dir: &Path,
        auto_build: bool,
    ) -> JsonReportResultJs {
        let (ws, cxx_override) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace.clone(), core.prefs.app.cxx_override.clone())
        };
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace open");
        };
        if let Err(e) = check_id(contest_id) {
            return JsonReportResultJs::err("invalid_id", e.to_string());
        }
        let opts = xcpc_judge::ExternalRunOptions {
            auto_build: auto_build && !ws.is_read_only(),
            cxx_override: cxx_override.map(PathBuf::from),
            ..Default::default()
        };
        match xcpc_judge::run_external_solutions_for_contest(&ws, contest_id, dir, &opts, None) {
            Ok(report) => {
                let md = xcpc_judge::render_external_contest_markdown(&report);
                match serde_json::to_string(&report) {
                    Ok(json) => JsonReportResultJs::ok(Some(json), Some(md)),
                    Err(e) => JsonReportResultJs::err(
                        "io",
                        format!("serialize external contest report failed: {e}"),
                    ),
                }
            }
            Err(e) => JsonReportResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn adopt_external_solution(
        &self,
        slug: &str,
        source_file: &Path,
        name: Option<String>,
        expect: Option<Vec<String>>,
        tags: Option<Vec<String>>,
        is_main: Option<bool>,
    ) -> AdoptSolutionResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return AdoptSolutionResultJs::err("no_workspace", "no workspace open");
        };
        if ws.is_read_only() {
            return AdoptSolutionResultJs::err(
                "read_only",
                xcpc_storage::Error::ReadOnly.human_message(),
            );
        }
        if let Err(e) = check_id(slug) {
            return AdoptSolutionResultJs::err("invalid_id", e.to_string());
        }
        let opts = xcpc_judge::AdoptSolutionOptions {
            name,
            expect: expect.unwrap_or_default(),
            tags: tags.unwrap_or_default(),
            is_main: is_main.unwrap_or(false),
        };
        match xcpc_judge::adopt_external_solution(&ws, slug, source_file, &opts) {
            Ok(res) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index.refresh_problem(&ws, slug);
                }
                self.invalidate_cache();
                AdoptSolutionResultJs {
                    ok: true,
                    problem_id: res.problem_id,
                    solution_name: res.solution_name,
                    target_rel_path: res.dest_rel,
                    updated_problem_toml: res.updated_problem_toml,
                    error: None,
                    code: None,
                }
            }
            Err(e) => AdoptSolutionResultJs::err(e.code(), e.human_message()),
        }
    }

    pub fn audit_contest(&self, contest_id: &str) -> JsonReportResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace open");
        };
        if let Err(e) = check_id(contest_id) {
            return JsonReportResultJs::err("invalid_id", e.to_string());
        }
        let opts = match ws.load_contest(contest_id) {
            Ok(contest) => {
                let mut opts = xcpc_judge::AuditOptions::resolve(&ws, &contest.meta, None);
                opts.lint_by_problem = xcpc_lint::collect_contest_audit_lint(&ws, &contest);
                opts
            }
            Err(_) => xcpc_judge::AuditOptions::default(),
        };
        match xcpc_judge::audit_contest(&ws, contest_id, &opts) {
            Ok(report) => {
                let md = xcpc_judge::render_contest_audit_markdown(&report);
                match serde_json::to_string(&report) {
                    Ok(json) => JsonReportResultJs::ok(Some(json), Some(md)),
                    Err(e) => JsonReportResultJs::err(
                        "io",
                        format!("serialize contest audit report failed: {e}"),
                    ),
                }
            }
            Err(e) => JsonReportResultJs::err(e.code(), e.human_message()),
        }
    }
}

pub(super) fn dedup_ids_preserve_order(ids: &[String]) -> Vec<String> {
    let mut seen = HashSet::with_capacity(ids.len());
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if seen.insert(id.as_str()) {
            out.push(id.clone());
        }
    }
    out
}

fn apply_package_build_progress(slot: &mut PackageBuildSlot, ev: xcpc_judge::ProgressEvent) {
    match ev {
        xcpc_judge::ProgressEvent::Compiling {
            target,
            completed,
            total,
        } => {
            slot.phase = Some("compiling".to_owned());
            slot.detail = Some(target);
            slot.completed = completed as u32;
            slot.total = total as u32;
        }
        xcpc_judge::ProgressEvent::SelfTesting { completed, total } => {
            slot.phase = Some("self_testing".to_owned());
            slot.detail = None;
            slot.completed = completed as u32;
            slot.total = total as u32;
        }
        xcpc_judge::ProgressEvent::Generating {
            test_name,
            completed,
            total,
        } => {
            slot.phase = Some("generating".to_owned());
            slot.detail = Some(test_name);
            slot.completed = completed as u32;
            slot.total = total as u32;
        }
        xcpc_judge::ProgressEvent::Validating {
            test_name,
            completed,
            total,
        } => {
            slot.phase = Some("validating".to_owned());
            slot.detail = Some(test_name);
            slot.completed = completed as u32;
            slot.total = total as u32;
        }
        xcpc_judge::ProgressEvent::Running {
            solution,
            test_name,
            verdict,
            cpu_time_ms,
            completed,
            total,
            cell,
        } => {
            slot.phase = Some("running".to_owned());
            slot.detail = Some(format!(
                "{solution} {test_name} ({verdict} {cpu_time_ms}ms)"
            ));
            slot.completed = completed as u32;
            slot.total = total as u32;
            if let Some(c) = cell {
                let c = *c;
                let key = (c.test_index as u32, c.solution.clone());
                if let Some(&idx) = slot.live_cells_index.get(&key) {
                    slot.live_cells[idx] = c;
                } else {
                    let idx = slot.live_cells.len();
                    slot.live_cells.push(c);
                    slot.live_cells_index.insert(key, idx);
                }
                slot.live_cells_json_cache = None;
            }
        }
        xcpc_judge::ProgressEvent::Finished { .. } => {
            slot.phase = Some("finished".to_owned());
        }
    }
}

fn run_package_build_or_sanitize(
    ws: &Workspace,
    slug: &str,
    is_sanitize: bool,
    opts: &xcpc_judge::BuildOptions,
    sanitize_opts: &xcpc_judge::SanitizeOptions,
    cancel_flag: Arc<AtomicBool>,
    progress_cb: &(dyn Fn(xcpc_judge::ProgressEvent) + Send + Sync),
) -> Result<String, xcpc_judge::JudgeError> {
    if is_sanitize {
        xcpc_judge::sanitize_package(
            ws,
            slug,
            sanitize_opts,
            Some(cancel_flag),
            Some(progress_cb),
        )
        .and_then(|report| {
            serde_json::to_string(&report).map_err(|e| {
                xcpc_judge::JudgeError::InvalidConfig(format!(
                    "serialize sanitizer report failed: {e}"
                ))
            })
        })
    } else {
        xcpc_judge::build_package(ws, slug, opts, Some(cancel_flag), Some(progress_cb)).and_then(
            |report| {
                serde_json::to_string(&report).map_err(|e| {
                    xcpc_judge::JudgeError::InvalidConfig(format!(
                        "serialize build report failed: {e}"
                    ))
                })
            },
        )
    }
}

fn finish_package_build_slot(
    slot: &mut PackageBuildSlot,
    serialized_result: Result<String, xcpc_judge::JudgeError>,
) {
    slot.running = false;
    slot.cancel_flag = None;
    slot.stress_progress = None;
    match serialized_result {
        Ok(json) => {
            slot.phase = Some("finished".to_owned());
            slot.report_json = Some(json);
            slot.error = None;
        }
        Err(xcpc_judge::JudgeError::Cancelled) => {
            slot.cancelled = true;
            slot.phase = Some("finished".to_owned());
            slot.error = None;
        }
        Err(e) => {
            slot.phase = Some("finished".to_owned());
            slot.error = Some(e.to_string());
        }
    }
}

fn apply_batch_build_event(
    slot: &mut BatchTaskSlot,
    task_id: u32,
    tx: &mpsc::Sender<BatchTaskEventJs>,
    ev: xcpc_judge::BatchBuildEvent,
) {
    match ev {
        xcpc_judge::BatchBuildEvent::ProblemStarted {
            problem_id,
            index,
            total,
        } => {
            if let Some(item) = slot
                .snapshot
                .items
                .iter_mut()
                .find(|x| x.problem_id == problem_id)
            {
                item.status = "running".to_owned();
                item.phase = None;
                item.detail = None;
            }
            slot.snapshot.current_problem_id = Some(problem_id.clone());
            slot.snapshot.current_phase = None;
            slot.snapshot.current_detail = None;
            let _ = tx.send(BatchTaskEventJs {
                kind: "problem_started".to_owned(),
                task_id,
                problem_id: Some(problem_id),
                index: index as u32,
                total: total as u32,
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        xcpc_judge::BatchBuildEvent::ProblemProgress {
            problem_id,
            index,
            total,
            event,
        } => {
            let (phase, detail) = progress_event_phase_detail(&event);
            if let Some(item) = slot
                .snapshot
                .items
                .iter_mut()
                .find(|x| x.problem_id == problem_id)
            {
                item.phase = Some(phase.to_owned());
                item.detail = detail.clone();
            }
            slot.snapshot.current_problem_id = Some(problem_id.clone());
            slot.snapshot.current_phase = Some(phase.to_owned());
            slot.snapshot.current_detail = detail.clone();
            let _ = tx.send(BatchTaskEventJs {
                kind: "problem_progress".to_owned(),
                task_id,
                problem_id: Some(problem_id),
                index: index as u32,
                total: total as u32,
                phase: Some(phase.to_owned()),
                detail,
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        xcpc_judge::BatchBuildEvent::ProblemFinished { item, index, total } => {
            let problem_id = item.problem_id.clone();
            let item_js = record_batch_build_item_finished(slot, item);
            let _ = tx.send(BatchTaskEventJs {
                kind: "problem_finished".to_owned(),
                task_id,
                problem_id: Some(problem_id),
                index: index as u32,
                total: total as u32,
                item: Some(item_js),
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        xcpc_judge::BatchBuildEvent::Cancelled { completed, total } => {
            slot.snapshot.cancelled = true;
            let _ = tx.send(BatchTaskEventJs {
                kind: "cancelled".to_owned(),
                task_id,
                index: completed as u32,
                total: total as u32,
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        xcpc_judge::BatchBuildEvent::AllFinished {
            passed,
            failed,
            skipped,
            cancelled,
            total,
            elapsed_ms,
        } => {
            slot.snapshot.succeeded = passed as u32;
            slot.snapshot.failed = failed as u32;
            slot.snapshot.skipped = skipped as u32;
            slot.snapshot.cancelled_count = cancelled as u32;
            slot.snapshot.total = total as u32;
            slot.snapshot.completed = total as u32;
            slot.snapshot.elapsed_ms = elapsed_ms as f64;
            slot.snapshot.current_problem_id = None;
            slot.snapshot.current_phase = None;
            slot.snapshot.current_detail = None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_batch_build_worker(
    ws: &Workspace,
    unique_ids: &[String],
    is_sanitize: bool,
    opts: &xcpc_judge::BuildOptions,
    sanitize_opts: &xcpc_judge::SanitizeOptions,
    cancel_flag: Arc<AtomicBool>,
    my_task_id: u32,
    slot_arc: Arc<std::sync::Mutex<BatchTaskSlot>>,
    weak_state: std::sync::Weak<State>,
    revision_arc: Arc<std::sync::atomic::AtomicU64>,
    tx: mpsc::Sender<BatchTaskEventJs>,
) {
    let slot_cb = slot_arc.clone();
    let tx_cb = tx.clone();
    let progress_cb = move |ev: xcpc_judge::BatchBuildEvent| {
        let Ok(mut slot) = slot_cb.lock() else {
            return;
        };
        if slot.task_id == my_task_id {
            apply_batch_build_event(&mut slot, my_task_id, &tx_cb, ev);
        }
    };

    let result = if is_sanitize {
        xcpc_judge::sanitize_packages_batch(
            ws,
            unique_ids,
            sanitize_opts,
            Some(cancel_flag),
            Some(&progress_cb),
        )
    } else {
        xcpc_judge::build_packages_batch(
            ws,
            unique_ids,
            opts,
            Some(cancel_flag),
            Some(&progress_cb),
        )
    };

    // Refresh index outside `core.lock()` before emitting the terminal event so UI reads are fresh.
    if let Some(state) = weak_state.upgrade() {
        let scanned = WorkspaceIndex::scan(ws).ok();
        if let Some(idx) = scanned
            && let Ok(mut core) = state.session.core.lock()
            && core
                .workspace
                .as_ref()
                .is_some_and(|cur| cur.root() == ws.root())
        {
            core.index = idx;
        }
        state.invalidate_cache();
    } else {
        revision_arc.fetch_add(1, Ordering::AcqRel);
    }

    if let Ok(mut slot) = slot_arc.lock()
        && slot.task_id == my_task_id
    {
        finish_batch_build_slot(&mut slot, my_task_id, &tx, result);
    }
}

fn record_batch_build_item_finished(
    slot: &mut BatchTaskSlot,
    item: xcpc_judge::BatchBuildItemResult,
) -> BatchTaskItemJs {
    let problem_id = item.problem_id.clone();
    let item_js = batch_build_item_to_js(item);
    match item_js.status.as_str() {
        "passed" => slot.snapshot.succeeded += 1,
        "skipped" => slot.snapshot.skipped += 1,
        "cancelled" => slot.snapshot.cancelled_count += 1,
        _ => slot.snapshot.failed += 1,
    }
    slot.snapshot.completed += 1;
    if let Some(existing) = slot
        .snapshot
        .items
        .iter_mut()
        .find(|x| x.problem_id == problem_id)
    {
        *existing = item_js.clone();
    } else {
        slot.snapshot.items.push(item_js.clone());
    }
    item_js
}

fn finish_batch_build_slot(
    slot: &mut BatchTaskSlot,
    task_id: u32,
    tx: &mpsc::Sender<BatchTaskEventJs>,
    result: Result<xcpc_judge::BatchBuildReport, xcpc_judge::JudgeError>,
) {
    slot.running = false;
    slot.snapshot.running = false;
    slot.cancel_flag = None;
    slot.close_tx = None;
    slot.snapshot.current_problem_id = None;
    slot.snapshot.current_phase = None;
    slot.snapshot.current_detail = None;
    match result {
        Ok(report) => {
            slot.snapshot.cancelled = report.cancelled;
            slot.snapshot.total = report.total as u32;
            slot.snapshot.completed = report.total as u32;
            slot.snapshot.succeeded = report.passed as u32;
            slot.snapshot.failed = report.failed as u32;
            slot.snapshot.skipped = report.skipped as u32;
            slot.snapshot.cancelled_count = report.cancelled_count as u32;
            slot.snapshot.elapsed_ms = report.elapsed_ms as f64;
            slot.snapshot.items = report
                .items
                .into_iter()
                .map(batch_build_item_to_js)
                .collect();
            let _ = tx.send(BatchTaskEventJs {
                kind: "all_finished".to_owned(),
                task_id,
                index: slot.snapshot.completed,
                total: slot.snapshot.total,
                snapshot: slot.snapshot.clone(),
                ..Default::default()
            });
        }
        Err(err) => {
            let code = err.code().to_owned();
            let message = err.human_message();
            slot.snapshot.code = Some(code.clone());
            slot.snapshot.error = Some(message.clone());
            let _ = tx.send(BatchTaskEventJs {
                kind: "error".to_owned(),
                task_id,
                total: slot.snapshot.total,
                snapshot: slot.snapshot.clone(),
                error: Some(message),
                code: Some(code),
                ..Default::default()
            });
        }
    }
}

fn progress_event_phase_detail(ev: &xcpc_judge::ProgressEvent) -> (&'static str, Option<String>) {
    match ev {
        xcpc_judge::ProgressEvent::Compiling { target, .. } => ("compiling", Some(target.clone())),
        xcpc_judge::ProgressEvent::SelfTesting { .. } => ("self_testing", None),
        xcpc_judge::ProgressEvent::Generating { test_name, .. } => {
            ("generating", Some(test_name.clone()))
        }
        xcpc_judge::ProgressEvent::Validating { test_name, .. } => {
            ("validating", Some(test_name.clone()))
        }
        xcpc_judge::ProgressEvent::Running {
            solution,
            test_name,
            verdict,
            cpu_time_ms,
            ..
        } => (
            "running",
            Some(format!(
                "{solution} {test_name} ({verdict} {cpu_time_ms}ms)"
            )),
        ),
        xcpc_judge::ProgressEvent::Finished { .. } => ("finished", None),
    }
}

fn batch_build_item_to_js(item: xcpc_judge::BatchBuildItemResult) -> BatchTaskItemJs {
    let status = match item.status {
        xcpc_judge::BatchBuildItemStatus::Passed => "passed",
        xcpc_judge::BatchBuildItemStatus::Failed => "failed",
        xcpc_judge::BatchBuildItemStatus::Skipped => "skipped",
        xcpc_judge::BatchBuildItemStatus::Error => "error",
        xcpc_judge::BatchBuildItemStatus::Cancelled => "cancelled",
    };
    BatchTaskItemJs {
        problem_id: item.problem_id,
        status: status.to_owned(),
        verified: item.verified,
        elapsed_ms: item.elapsed_ms as f64,
        phase: None,
        detail: None,
        code: item.code,
        message: item.message,
        output_path: None,
    }
}

/// Fast package status lookup for list views (`search_problems`, `contest_detail`).
///
/// Avoids recursive `tests/` SHA-256 hashing on every search keystroke or contest list open:
/// relies on `has_package` from `core.index`, reads only `verified.json` / `latest.json`
/// report JSONs, and compares `verified.built_at_epoch_secs` against O(1) mtimes of
/// `problem.toml` and `tests/` to surface stale packages.
pub(super) fn package_status_fast(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
    has_package: bool,
) -> Option<String> {
    if !has_package {
        return None;
    }
    let scope = xcpc_judge::resolve_package_scope(ws, slug, contest).ok()?;
    let report_failed = |r: &xcpc_judge::BuildReport| {
        !r.ok
            || !r.compile_failures.is_empty()
            || r.gates
                .iter()
                .any(|g| g.status == xcpc_judge::GateStatus::Fail)
    };
    let latest = xcpc_judge::load_latest_report_in_dir(&scope.build_dir);
    if let Some(verified) = xcpc_judge::load_verified_report_in_dir(&scope.build_dir, None)
        && verified.verified
    {
        if let Some(ref lat) = latest
            && lat.built_at_epoch_secs >= verified.built_at_epoch_secs
            && report_failed(lat)
        {
            return Some("failed".to_owned());
        }
        let is_newer = |rel: &str| {
            std::fs::metadata(scope.problem_dir.join(rel))
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|d| d.as_secs() > verified.built_at_epoch_secs)
        };
        if is_newer("problem.toml") || is_newer("tests") {
            return Some("stale".to_owned());
        }
        return Some("verified_fresh".to_owned());
    }
    if let Some(ref lat) = latest
        && report_failed(lat)
    {
        return Some("failed".to_owned());
    }
    Some("unverified".to_owned())
}

pub(super) fn freshness_status_str(f: &xcpc_judge::PackageFreshness) -> &'static str {
    match f {
        xcpc_judge::PackageFreshness::NotAPackage => "not_a_package",
        xcpc_judge::PackageFreshness::VerifiedFresh { .. } => "verified_fresh",
        xcpc_judge::PackageFreshness::Stale { .. } => "stale",
        xcpc_judge::PackageFreshness::Unverified { .. } => "unverified",
        xcpc_judge::PackageFreshness::Failed { .. } => "failed",
    }
}

#[cfg(test)]
mod package_status_fast_tests {
    use super::*;
    use std::fs;
    use std::time::SystemTime;

    #[test]
    fn package_status_fast_reads_frozen_contest_build_dir_without_standalone_build() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
        ws.create_problem("frozen-p", "Frozen P").unwrap();
        ws.write("problems/frozen-p/solutions/std.cpp", b"int main(){}\n")
            .unwrap();

        // Create a frozen contest snapshot for `frozen-p` at label `A`.
        let snap_dir = dir.path().join("contests/frozen-c/snapshot/A");
        fs::create_dir_all(snap_dir.join("solutions")).unwrap();
        fs::copy(
            dir.path().join("problems/frozen-p/problem.toml"),
            snap_dir.join("problem.toml"),
        )
        .unwrap();
        fs::copy(
            dir.path().join("problems/frozen-p/solutions/std.cpp"),
            snap_dir.join("solutions/std.cpp"),
        )
        .unwrap();
        ws.write(
            "contests/frozen-c/contest.toml",
            b"name = \"Frozen Contest\"\nfrozen = true\n[[problem]]\nid = \"frozen-p\"\nlabel = \"A\"\n",
        )
        .unwrap();

        // Seed verified_report.json ONLY under `build/contests/frozen-c/A/` (no `build/problems/`).
        let contest_bdir = dir.path().join("build/contests/frozen-c/A");
        fs::create_dir_all(&contest_bdir).unwrap();
        let snap_hash = xcpc_judge::inspect_package_in(&ws, "frozen-p", Some("frozen-c"))
            .unwrap()
            .package_hash;
        let now_secs = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
            + 10;
        let report = xcpc_judge::BuildReport {
            problem_id: "frozen-p".to_owned(),
            package_hash: snap_hash,
            mode: xcpc_judge::BuildMode::Verify,
            verified: true,
            ok: true,
            subset: false,
            built_at_epoch_secs: now_secs,
            compiler: None,
            checker: "ncmp".to_owned(),
            interactive: false,
            grader: None,
            sample_grader: None,
            grader_headers: Vec::new(),
            runs: 1,
            subtasks: Vec::new(),
            total_score: None,
            compile_failures: Vec::new(),
            dirty_inputs: Vec::new(),
            self_tests: Vec::new(),
            tests: Vec::new(),
            test_outputs: Vec::new(),
            compiled_deps: Some(Vec::new()),
            solutions: Vec::new(),
            matrix: Vec::new(),
            gates: Vec::new(),
            safety_margin: xcpc_judge::SafetyMargin::default(),
            diagnostics: Vec::new(),
            repro_commands: Vec::new(),
            next_steps: Vec::new(),
        };
        fs::write(
            contest_bdir.join("verified_report.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();

        assert!(!dir.path().join("build/problems").exists());
        assert_eq!(
            package_status_fast(&ws, "frozen-p", Some("frozen-c"), true).as_deref(),
            Some("verified_fresh")
        );
        // Standalone lookup still sees unverified because `build/problems/frozen-p/` does not exist.
        assert_eq!(
            package_status_fast(&ws, "frozen-p", None, true).as_deref(),
            Some("unverified")
        );
    }

    #[test]
    fn start_package_stress_runs_in_slot_without_mutating_problem_toml() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::Workspace::open(dir.path(), false).unwrap();
        let problem_toml = r#"id = "stress-p"
title = "Stress Test Problem"
time_limit_ms = 1000
memory_limit_mb = 256
checker = "wcmp"

[generators.gen]
source = "generators/gen.cpp"

[solutions.std]
source = "solutions/std.cpp"
main = true

[solutions.wa]
source = "solutions/wa.cpp"
expect = "WA"
"#;
        ws.write("problems/stress-p/problem.toml", problem_toml.as_bytes())
            .unwrap();
        ws.write(
            "problems/stress-p/generators/gen.cpp",
            br#"
#include <cstdlib>
#include <iostream>
int main(int argc, char** argv) {
    int seed = argc > 1 ? std::atoi(argv[1]) : 1;
    std::cout << seed << " 5\n";
    return 0;
}
"#,
        )
        .unwrap();
        ws.write(
            "problems/stress-p/solutions/std.cpp",
            br#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        ws.write(
            "problems/stress-p/solutions/wa.cpp",
            br#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a == 2 ? a + b + 1 : a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();

        let state = State::new(None);
        {
            let mut core = state.session.core.lock().unwrap();
            core.workspace = Some(ws);
        }

        let start = state.start_package_stress(
            "stress-p",
            "gen",
            "{seed}",
            Some(vec!["wa".to_owned()]),
            Some(10),
            Some(15),
        );
        assert!(start.ok, "start_package_stress failed: {:?}", start.error);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let final_status = loop {
            let st = state.package_build_status();
            assert_eq!(st.mode.as_deref(), Some("stress"));
            assert_eq!(st.slug.as_deref(), Some("stress-p"));
            if !st.running {
                break st;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for start_package_stress"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        };

        assert!(
            final_status.error.is_none(),
            "stress failed: {:?}",
            final_status.error
        );
        let report_json = final_status
            .report_json
            .as_deref()
            .expect("expected stress report_json");
        let parsed: serde_json::Value = serde_json::from_str(report_json).unwrap();
        assert_eq!(parsed["found_counterexample"], true);
        assert_eq!(parsed["failing_solution"], "wa");
        assert_eq!(parsed["seed"], 2);
        assert_eq!(parsed["verdict"], "WA");
        assert_eq!(parsed["saved_test_path"], "tests/stress-1.in");

        // Verify problem.toml was NOT mutated by stress testing.
        let toml_after =
            fs::read_to_string(dir.path().join("problems/stress-p/problem.toml")).unwrap();
        assert_eq!(toml_after, problem_toml);
    }
}
