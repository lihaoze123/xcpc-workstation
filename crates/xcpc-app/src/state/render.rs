//! Preview compilation, rasterization, memory reclaim, cold-start snapshots, and Typst templates.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};

use xcpc_convert::publish;
use xcpc_domain::Patch;
use xcpc_engine::Engine;
use xcpc_storage::Workspace;

use super::{LocalTemplateCacheEntry, State, TemplatesCache};
use crate::cache::{CachedCompile, CachedSnapshot, CancelToken};
use crate::snapshot;
use crate::types::{
    ActionResult, ColdStartSnapshotJs, JsonReportResultJs, PreviewDiagnostic, PreviewRequest,
    PreviewResult, PreviewStart, PreviewView, extract_report, parse_namespaced_options_json,
};

/// Compacts the process heap and, when `trim_ws` is true (genuine idle after leaving Studio),
/// hints the OS memory manager to trim cold unmodified pages from the working set.
#[cfg(windows)]
fn trim_process_working_set(trim_ws: bool) {
    use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        let heap = GetProcessHeap();
        if !heap.is_null() {
            let _ = HeapCompact(heap, 0);
        }
        if trim_ws {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim_process_working_set(_trim_ws: bool) {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    unsafe {
        let _ = malloc_trim(0);
    }
}

#[cfg(not(any(windows, all(target_os = "linux", target_env = "gnu"))))]
fn trim_process_working_set(_trim_ws: bool) {}

impl State {
    /// Returns enabled template plugin mounts (`/plugins/<plugin_id>/...`) from the active data dir.
    pub(super) fn list_plugin_template_mounts(&self) -> Vec<xcpc_engine::PluginMount> {
        self.effective_data_dir()
            .ok()
            .map(|dir| xcpc_plugin::PluginManager::new(dir).list_plugin_template_mounts())
            .unwrap_or_default()
    }

    /// Synchronizes enabled template plugin mounts (`/plugins/<plugin_id>/...`) into both
    /// `compiler.engine` and `math_engine`, invalidating template & preview caches.
    pub fn sync_engine_plugin_mounts(&self) {
        let mounts = self.list_plugin_template_mounts();
        if let Ok(mut compiler) = self.render.compiler.lock() {
            compiler.engine.set_plugin_mounts(mounts.clone());
            compiler.cached = None;
            compiler.contest_baseline = None;
        }
        if let Ok(mut math) = self.render.math_engine.lock() {
            math.set_plugin_mounts(mounts);
        }
        if let Ok(mut cache) = self.render.templates_cache.lock() {
            *cache = None;
        }
        if let Ok(mut cache) = self.render.trd_templates_cache.lock() {
            *cache = None;
        }
        self.invalidate_cache();
    }

    /// Reclaims transient preview pixels, cached Typst AST/frames, and cold OS working-set
    /// pages when leaving heavy views (Studio, Tools WebView2, or Diagnostics). Never blocks
    /// an active compilation (`try_lock`).
    pub fn reclaim_memory(&self, clear_pixels: bool) {
        self.render.reclaim_pixels(self.id, clear_pixels);
        if let Ok(mut compiler) = self.render.compiler.try_lock() {
            compiler.cached = None;
            compiler.contest_baseline = None;
            if clear_pixels {
                compiler.engine.release_cached_memory();
            } else {
                compiler.engine.reset_files();
            }
        }
        if let Ok(mut math) = self.render.math_engine.try_lock() {
            if clear_pixels {
                math.release_cached_memory();
            } else {
                math.reset_files();
            }
        }
        if clear_pixels {
            #[cfg(feature = "vello-preview")]
            crate::gpu_docs::reclaim_all();
            if let Ok(mut snap) = self.render.snapshot.try_lock() {
                *snap = None;
            }
            if let Ok(core) = self.session.core.try_lock()
                && let Some(ref ws) = core.workspace
            {
                ws.clear_caches();
            }
        }
        xcpc_engine::evict_typst_cache();
        trim_process_working_set(clear_pixels);
    }

    /// Invalidates the compiled preview cache without touching `compiler` or `core`.
    pub fn invalidate_cache(&self) {
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        *self.render.snapshot.lock().unwrap() = None;
    }

    // ---- Preview compilation, rasterization, export & bidirectional lookup -------------

    /// Speculatively pre-warms adjacent pages in the background without blocking any
    /// active or incoming `run()` compile (uses `try_lock` on `compiler`).
    pub fn prewarm_neighbors(
        &self,
        scale: f32,
        neighbor_pages: &[u32],
        cancel: CancelToken<'_>,
    ) -> u32 {
        if cancel.is_cancelled() || neighbor_pages.is_empty() {
            return 0;
        }
        let cached = {
            let Ok(compiler) = self.render.compiler.try_lock() else {
                return 0;
            };
            if cancel.is_cancelled() {
                return 0;
            }
            let Some(cached) = compiler.cached.clone() else {
                return 0;
            };
            cached
        };
        self.render
            .prewarm(self.id, &cached, scale, neighbor_pages, cancel)
    }

    pub fn run(
        &self,
        request: &PreviewRequest,
        scale: f32,
        view: &[PreviewView],
        cancel: CancelToken<'_>,
    ) -> PreviewResult {
        if cancel.is_cancelled() {
            return PreviewResult::default();
        }
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return PreviewResult {
                error: Some("no workspace".into()),
                ..Default::default()
            };
        };

        let (cached, compile_ms, _preview_span) =
            match self.compile_or_reuse_preview(&ws, request, scale, cancel) {
                Ok(v) => v,
                Err(early) => return early,
            };

        #[cfg(feature = "vello-preview")]
        if let Some(gpu_result) = publish_vello_preview(&cached, scale, compile_ms) {
            return gpu_result;
        }

        let (mut result, cancelled) = self.render.rasterize(self.id, &cached, scale, view, cancel);
        result.compile_ms = compile_ms;
        if cancelled {
            return result;
        }
        let (error, diagnostics, starts) = preview_report(&cached.report);
        result.error = error;
        result.diagnostics = diagnostics;
        result.starts = starts;
        result
    }

    fn compile_or_reuse_preview(
        &self,
        ws: &Workspace,
        request: &PreviewRequest,
        scale: f32,
        cancel: CancelToken<'_>,
    ) -> Result<(Arc<CachedCompile>, f64, xcpc_trace::SpanGuard), PreviewResult> {
        let cxx_override = self.cxx_override();
        let mut compiler = self.render.compiler.lock().unwrap();
        if cancel.is_cancelled() {
            return Err(PreviewResult::default());
        }
        compiler.sync_root(ws);

        let rev = self.revision();
        if compiler.last_files_rev != rev {
            compiler.engine.reset_files();
            compiler.contest_baseline = None;
            compiler.last_files_rev = rev;
        }
        let cache_hit = compiler
            .cached
            .as_ref()
            .is_some_and(|c| c.matches_request(request, rev));
        let preview_span = xcpc_trace::span_with("desktop", "preview_request", || {
            serde_json::json!({
                "kind": format!("{:?}", request.kind()),
                "id": request.id,
                "cacheHit": cache_hit,
                "scale": scale,
            })
        });
        let compile_ms = if cache_hit {
            0.0
        } else {
            self.compile_fresh_preview(&mut compiler, ws, request, cxx_override.as_deref(), rev)?
        };
        if cancel.is_cancelled() {
            return Err(PreviewResult {
                compile_ms,
                ..Default::default()
            });
        }
        let cached = compiler.cached.clone().expect("cached above");
        Ok((cached, compile_ms, preview_span))
    }

    fn compile_fresh_preview(
        &self,
        compiler: &mut super::CompilerState,
        ws: &Workspace,
        request: &PreviewRequest,
        cxx_override: Option<&Path>,
        rev: u64,
    ) -> Result<f64, PreviewResult> {
        // Clear stale cache & snapshot before mutating `compiler.engine` so `locate_click`
        // never queries spans against a mismatched `/main.typ`.
        compiler.cached = None;
        *self.render.snapshot.lock().unwrap() = None;

        let start = Instant::now();
        let baseline_rev = self.render.contest_baseline_rev.load(Ordering::Acquire);
        let compiled = compiler.compile(ws, request, cxx_override, rev, baseline_rev);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        let (compiled, doc, report) = match compiled {
            Ok(r) => r,
            Err(error) => {
                xcpc_trace::log_error(
                    "engine",
                    format!("Preview compile error for {}: {}", request.id, error),
                    Some(serde_json::json!({
                        "id": request.id,
                        "target": request.target,
                        "compileMs": (elapsed * 100.0).round() / 100.0,
                    })),
                );
                return Err(PreviewResult {
                    error: Some(error),
                    compile_ms: elapsed,
                    ..Default::default()
                });
            }
        };
        if elapsed > 50.0 {
            xcpc_trace::record_slow_event(
                "engine",
                "compile_preview",
                elapsed,
                Some(serde_json::json!({
                    "id": request.id,
                    "target": request.target,
                })),
            );
        }
        let (Some(compiled), Some(doc)) = (compiled, doc) else {
            let (error, diagnostics, starts) = preview_report(&report);
            return Err(PreviewResult {
                error,
                diagnostics,
                starts,
                compile_ms: elapsed,
                ..Default::default()
            });
        };

        let page_count = compiled.page_count();
        let matches_disk = Arc::new(AtomicBool::new(request.path.is_empty()));
        let snap = Arc::new(CachedSnapshot {
            request: request.clone(),
            revision: rev,
            matches_disk: matches_disk.clone(),
            doc_source: doc.source.clone(),
        });

        let switching_target = compiler.cached.as_ref().is_some_and(|prev| {
            prev.request.target != request.target
                || prev.request.id != request.id
                || prev.request.book != request.book
        });
        if switching_target {
            self.render.clear_for_target_switch(self.id);
            // Switching away from a heavy CeTZ/WASM/contest target immediately evicts
            // its stale comemo entries while preserving the newly compiled target.
            xcpc_engine::evict_typst_cache();
        }

        compiler.cached = Some(Arc::new(CachedCompile {
            request: request.clone(),
            revision: rev,
            matches_disk,
            compiled: Arc::new(compiled),
            doc,
            report,
            fingerprints: (0..page_count).map(|_| OnceLock::new()).collect(),
        }));

        // Only publish snapshot if no mutation invalidated `rev` while compiling.
        if self.revision() == rev {
            *self.render.snapshot.lock().unwrap() = Some(snap);
        }
        Ok(elapsed)
    }

    // ---- Templates & declarative schemas -----------------------------------------------

    pub fn inspect_local_template_cached(
        &self,
        ws: &Workspace,
        rel_path: &str,
        inspect: impl FnOnce(&Engine) -> Option<xcpc_domain::TemplateInfo>,
    ) -> Option<xcpc_domain::TemplateInfo> {
        let root = ws.root().to_path_buf();
        let abs = root.join(rel_path);
        let Ok(meta) = std::fs::metadata(&abs) else {
            self.render
                .local_template_cache
                .lock()
                .unwrap()
                .remove(&(root, rel_path.to_owned()));
            return None;
        };
        let len = meta.len();
        let mtime = meta.modified().ok();
        let key = (root.clone(), rel_path.to_owned());
        if let Some(entry) = self.render.local_template_cache.lock().unwrap().get(&key)
            && entry.len == len
            && entry.mtime == mtime
        {
            return entry.info.clone();
        }
        let info = {
            let mut engine = self.render.math_engine.lock().unwrap();
            engine.set_root(Some(root));
            engine.reset_files();
            inspect(&engine)
        };
        self.render.local_template_cache.lock().unwrap().insert(
            key,
            LocalTemplateCacheEntry {
                len,
                mtime,
                info: info.clone(),
            },
        );
        info
    }

    pub fn list_templates_json(&self) -> String {
        let presets = xcpc_engine::list_presets_by_kind(xcpc_domain::TemplateKind::Statement);
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            let _span = xcpc_trace::span_with(
                "desktop",
                "list_templates_json",
                || serde_json::json!({ "cacheHit": false }),
            );
            return serde_json::to_string(&serde_json::json!({
                "default": "olymp-classic",
                "defaultEditorial": serde_json::Value::Null,
                "workspaceOptions": {},
                "templates": [],
                "presets": presets,
                "fonts": [],
            }))
            .unwrap_or_else(|_| "{}".into());
        };
        let root = ws.root().to_path_buf();
        let fingerprint = template_files_fingerprint(&root);
        let cached = {
            let guard = self.render.templates_cache.lock().unwrap();
            guard
                .as_ref()
                .filter(|c| c.root == root && c.fingerprint == fingerprint)
                .map(|c| (c.templates.clone(), c.fonts.clone()))
        };
        let cache_hit = cached.is_some();
        let _span = xcpc_trace::span_with(
            "desktop",
            "list_templates_json",
            || serde_json::json!({ "cacheHit": cache_hit }),
        );
        let (templates, fonts) = match cached {
            Some(hit) => hit,
            None => {
                let (templates, fonts) = {
                    let mut engine = self.render.math_engine.lock().unwrap();
                    engine.set_root(Some(root.clone()));
                    engine.reset_files();
                    let templates = publish::list_statement_and_editorial_templates(&ws, &engine);
                    let mut fonts: Vec<String> = engine
                        .font_families()
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    fonts.sort();
                    fonts.dedup();
                    (templates, fonts)
                };
                *self.render.templates_cache.lock().unwrap() = Some(TemplatesCache {
                    root,
                    fingerprint,
                    templates: templates.clone(),
                    fonts: fonts.clone(),
                });
                (templates, fonts)
            }
        };
        let default_tpl = ws
            .default_template()
            .unwrap_or_else(|| "olymp-classic".into());
        let default_editorial_tpl = ws.default_editorial_template();
        let workspace_options = ws.workspace_template_options();
        serde_json::to_string(&serde_json::json!({
            "default": default_tpl,
            "defaultEditorial": default_editorial_tpl,
            "workspaceOptions": workspace_options,
            "templates": templates,
            "presets": presets,
            "fonts": fonts,
        }))
        .unwrap_or_else(|_| "{}".into())
    }

    pub fn update_workspace_template(
        &self,
        template: Option<String>,
        clear_template: bool,
        options_json: Option<String>,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let tpl_patch = if clear_template {
            Patch::Clear
        } else if let Some(t) = template {
            Patch::Set(t)
        } else {
            Patch::Keep
        };
        let options = match parse_namespaced_options_json(options_json.as_deref()) {
            Ok(o) => o,
            Err(msg) => return ActionResult::err("invalid_argument", msg),
        };
        match ws.update_workspace_template(&tpl_patch, &options) {
            Ok(()) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn update_workspace_editorial_template(
        &self,
        editorial_template: Option<String>,
        clear_editorial_template: bool,
        options_json: Option<String>,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        let tpl_patch = if clear_editorial_template {
            Patch::Clear
        } else if let Some(t) = editorial_template {
            Patch::Set(t)
        } else {
            Patch::Keep
        };
        let options = match parse_namespaced_options_json(options_json.as_deref()) {
            Ok(o) => o,
            Err(msg) => return ActionResult::err("invalid_argument", msg),
        };
        match ws.update_workspace_editorial_template(&tpl_patch, &options) {
            Ok(()) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn fork_template(&self, source: &str, new_name: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match publish::fork_template(&ws, source, new_name) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn eject_plugin_template(
        &self,
        plugin_id: &str,
        template_id: &str,
        target_name: Option<&str>,
    ) -> JsonReportResultJs {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace open");
        };
        let engine = self.render.math_engine.lock().unwrap();
        match publish::eject_plugin_template(&ws, &engine, plugin_id, template_id, target_name) {
            Ok((name, path)) => {
                drop(engine);
                if let Ok(mut cache) = self.render.templates_cache.lock() {
                    *cache = None;
                }
                if let Ok(mut cache) = self.render.trd_templates_cache.lock() {
                    *cache = None;
                }
                self.invalidate_cache();
                JsonReportResultJs::ok(
                    Some(serde_json::json!({ "name": name, "path": path }).to_string()),
                    None,
                )
            }
            Err(e) => JsonReportResultJs::err(e.code(), e.to_string()),
        }
    }

    pub fn install_preset_template(
        &self,
        preset_id: &str,
        target_name: Option<&str>,
    ) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.install_preset_template(preset_id, target_name) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn detach_contest_template(&self, contest_id: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.detach_contest_template(contest_id) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn remove_contest_template(&self, contest_id: &str) -> ActionResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return ActionResult::err("no_workspace", "no workspace open");
        };
        match ws.remove_contest_template(contest_id) {
            Ok(()) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    pub fn validate_template_image_target(&self, contest_id: Option<&str>) -> Result<(), String> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err("没有打开的工作区".into());
        };
        if ws.is_read_only() {
            return Err("工作区以只读方式打开".into());
        }
        if let Some(cid) = contest_id {
            let contest = ws.load_contest(cid).map_err(|e| e.human_message())?;
            if contest.meta.frozen {
                return Err("比赛已定稿，内容只读".into());
            }
        }
        Ok(())
    }

    pub fn import_template_image(
        &self,
        contest_id: Option<&str>,
        src_path: &Path,
    ) -> Result<String, String> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err("没有打开的工作区".into());
        };
        let rel = ws
            .import_template_image(contest_id, src_path)
            .map_err(|e| e.human_message())?;
        self.invalidate_cache();
        Ok(rel)
    }

    pub fn resolve_template_file(&self, name: &str) -> Result<PathBuf, ActionResult> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err(ActionResult::err("no_workspace", "no workspace open"));
        };
        match ws.template_file_path(name) {
            Ok(Some(path)) => Ok(path),
            Ok(None) => Err(ActionResult::err(
                "not_found",
                format!("模板文件 templates/{name}.typ 不存在"),
            )),
            Err(e) => Err(ActionResult::from_storage_err(e)),
        }
    }

    pub fn resolve_contest_template_file(&self, contest_id: &str) -> Result<PathBuf, ActionResult> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err(ActionResult::err("no_workspace", "no workspace open"));
        };
        match ws.contest_template_path(contest_id) {
            Ok(Some(path)) => Ok(path),
            Ok(None) => Err(ActionResult::err(
                "not_found",
                format!("比赛「{contest_id}」没有专属模板"),
            )),
            Err(e) => Err(ActionResult::from_storage_err(e)),
        }
    }

    pub fn ensure_preamble_file(&self) -> Result<PathBuf, ActionResult> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err(ActionResult::err("no_workspace", "no workspace open"));
        };
        ws.ensure_preamble().map_err(ActionResult::from_storage_err)
    }

    // ---- Cold-start preview snapshot ---------------------------------------------------

    /// Persists lightweight cold-start snapshot metadata and 1–2 visible pages from the
    /// currently cached compiled preview into `<dataDir>/snapshots/`.
    ///
    /// Uses `try_lock()` on `compiler` so it never blocks when a compilation is in flight.
    pub fn save_cold_start_snapshot(
        &self,
        meta_json: &str,
        pages: &[u32],
        render_scale: f32,
    ) -> bool {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let compiled = {
            let Ok(compiler) = self.render.compiler.try_lock() else {
                return false;
            };
            compiler.cached.as_ref().map(|c| Arc::clone(&c.compiled))
        };
        snapshot::save_cold_start_snapshot(
            self.data_dir.as_deref(),
            ws.as_ref(),
            compiled.as_deref(),
            meta_json,
            pages,
            render_scale,
        )
    }

    /// Restores the cold-start preview snapshot from `<dataDir>/snapshots/` when it matches
    /// the open workspace and the target's current on-disk content hash.
    pub fn load_cold_start_snapshot(&self) -> Option<ColdStartSnapshotJs> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        snapshot::load_cold_start_snapshot(self.data_dir.as_deref(), ws.as_ref(), self.id)
    }
}

#[cfg(feature = "vello-preview")]
fn publish_vello_preview(
    cached: &CachedCompile,
    scale: f32,
    compile_ms: f64,
) -> Option<PreviewResult> {
    let doc_key = format!(
        "{}:{}:{}",
        cached.request.target, cached.request.id, cached.request.book
    );
    crate::gpu_docs::publish_compiled(&doc_key, &cached.compiled);
    // When the desktop shell has confirmed GPU rendering (scale <= 0.0),
    // skip CPU `tiny-skia` rasterization and 48 MiB PIXELS writes entirely.
    if scale > 0.0 {
        return None;
    }
    let page_count = cached.compiled.page_count();
    let mut pages = Vec::with_capacity(page_count);
    for idx in 0..page_count {
        let (width, height) = cached.compiled.page_size(idx).unwrap_or((595.28, 841.89));
        pages.push(crate::PreviewPage {
            width,
            height,
            layers: Vec::new(),
        });
    }
    let (error, diagnostics, starts) = preview_report(&cached.report);
    Some(PreviewResult {
        pages,
        error,
        diagnostics,
        starts,
        compile_ms,
        render_ms: 0.0,
        rendered: 0,
    })
}

/// The preview HUD only reports the statement's own problems (authoring-ui-refactor §6.6):
/// whether the test data has been checked is the status slot's job, not a preflight error.
/// Freezing still checks it through `xcpc-lint`.
fn preview_report(
    report: &publish::Report,
) -> (Option<String>, Vec<PreviewDiagnostic>, Vec<PreviewStart>) {
    let (_, diagnostics, starts) = extract_report(report);
    let diagnostics: Vec<PreviewDiagnostic> = diagnostics
        .into_iter()
        .filter(|d| !d.code.as_deref().is_some_and(|c| c.starts_with("package_")))
        .collect();
    let error = report
        .diagnostics
        .iter()
        .filter(|d| !d.code.as_deref().is_some_and(|c| c.starts_with("package_")))
        .find(|d| d.is_error())
        .map(|d| match (&d.file, d.line) {
            (Some(f), Some(l)) => format!("{f}:{l}: {}", d.message),
            _ => d.message.clone(),
        });
    (error, diagnostics, starts)
}

// ---- Forward source → preview anchor sampling & interpolation --------------------------

pub(super) fn is_overlayable_markdown_path(norm: &str) -> bool {
    let Some(name) = norm.rsplit('/').next() else {
        return false;
    };
    name == "statement.md"
        || name == "editorial.md"
        || (name.starts_with("statement.") && name.ends_with(".md"))
}

/// Lightweight `(filename, len, mtime)` fingerprint of `templates/*.typ` for caching
/// evaluated template schemas without re-running Typst compilation on unrelated edits.
pub(crate) fn template_files_fingerprint(root: &Path) -> Vec<(String, u64, Option<SystemTime>)> {
    let dir = root.join("templates");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !name.ends_with(".typ") || name == "preamble.typ" {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            out.push((name, meta.len(), meta.modified().ok()));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
