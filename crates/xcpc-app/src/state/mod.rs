//! Mutable desktop bridge state: open workspace, in-memory index, file watcher session,
//! Typst engine + compiled cache, background job slots, and runtime services.
//!
//! All domain and storage rules are delegated to `xcpc-domain`, `xcpc-storage`, and
//! `xcpc-convert`. Domain `impl State` methods live in focused submodules (`workspace`,
//! `render`, `edit`, `package`, `build`, `export`) matching the sibling pattern across
//! `xcpc-app`.

mod build;
mod edit;
mod export;
mod package;
mod render;
mod workspace;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::SystemTime;

use xcpc_convert::publish::{self, Kind, Target};
use xcpc_engine::{Compiled, Engine, FontOptions};
use xcpc_storage::{WORKSPACE_FILE, WatchEvent, Workspace, WorkspaceIndex, WorkspaceWatcher};

use crate::cache::{
    CachedCompile, CachedSnapshot, CancelToken, NEXT_PREVIEW_ID, PIXELS, prewarm_cached,
    rasterize_cached,
};
use crate::prefs::StoredPrefs;
use crate::types::{
    BatchTaskEventJs, BatchTaskSnapshotJs, PreviewRequest, PreviewResult, PreviewView,
};

pub(crate) use render::template_files_fingerprint;
pub(crate) use workspace::{normalize_image_ext, paste_timestamp_stem};

/// Watch receiver shared with `Preview::next_change` outside `State`'s mutex.
#[derive(Clone)]
pub struct WatchSession {
    pub id: u64,
    pub rx: Arc<Mutex<mpsc::Receiver<WatchEvent>>>,
}

/// In-session record of a PDF exported by `Preview::export`, used by `export_status` to
/// detect staleness immediately even within the same filesystem timestamp tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExportRecord {
    pub(crate) fingerprint: String,
    pub(crate) pdf_len: u64,
    pub(crate) pdf_mtime: Option<SystemTime>,
}

/// Fast UI-thread state: open workspace handle, in-memory index, file watcher,
/// persisted preferences, and in-session export records.
///
/// Never held during Typst compilation, PDF generation, or pixel rasterization.
pub(crate) struct CoreState {
    pub(crate) workspace: Option<Workspace>,
    pub(crate) last_workspace_missing: bool,
    pub(crate) index: Arc<WorkspaceIndex>,
    pub(crate) watcher: Option<WorkspaceWatcher>,
    pub(crate) watch_session: Option<WatchSession>,
    pub(crate) watch_seq: u64,
    pub(crate) prefs: StoredPrefs,
    /// Whether portable `.xcpc/` workspace config is active for the currently open workspace.
    pub(crate) workspace_profile_active: bool,
    /// In-session PDF export fingerprints keyed by `(Target, Kind)`.
    pub(crate) exports: HashMap<(Target, Kind), ExportRecord>,
}

impl CoreState {
    pub(crate) fn index_mut(&mut self) -> &mut WorkspaceIndex {
        Arc::make_mut(&mut self.index)
    }
}

/// Revision-scoped contest preview baseline cached in [`CompilerState`].
pub(crate) struct CachedContestBaseline {
    pub(crate) rev: u64,
    pub(crate) baseline_rev: u64,
    pub(crate) contest_id: String,
    pub(crate) kind: Kind,
    pub(crate) language: Option<xcpc_domain::Language>,
    pub(crate) baseline: publish::ContestPreviewBaseline,
}

/// Heavy compilation and rasterization state, locked exclusively by background
/// `blocking(...)` tasks (`compile`, `export`, `freeze_contest`) and probed
/// non-blockingly (`try_lock()`) by `locate_click` and lazy `locate_source`.
pub(crate) struct CompilerState {
    pub(crate) engine: Engine,
    pub(crate) engine_root: Option<PathBuf>,
    pub(crate) last_files_rev: u64,
    pub(crate) cached: Option<Arc<CachedCompile>>,
    pub(crate) contest_baseline: Option<CachedContestBaseline>,
}

impl CompilerState {
    pub fn sync_root(&mut self, ws: &Workspace) {
        let root = ws.root();
        if self.engine_root.as_deref() != Some(root) {
            self.engine.set_root(Some(root.to_path_buf()));
            self.engine_root = Some(root.to_path_buf());
            self.cached = None;
            self.contest_baseline = None;
        }
    }

    pub(super) fn compile(
        &mut self,
        ws: &Workspace,
        request: &PreviewRequest,
        cxx_override: Option<&Path>,
        rev: u64,
        baseline_rev: u64,
    ) -> Result<
        (
            Option<Compiled>,
            Option<xcpc_convert::Document>,
            publish::Report,
        ),
        String,
    > {
        self.sync_root(ws);
        match request.target.as_str() {
            "trd" => {
                let statuses = xcpc_judge::all_snippet_verify_statuses_with_cxx(ws, cxx_override)
                    .unwrap_or_default();
                publish::check_trd(ws, &mut self.engine, &request.id, &statuses)
                    .map_err(|e| e.to_string())
            }
            "snippet" => {
                let template = (!request.book.is_empty() && request.book != "statements")
                    .then_some(request.book.as_str());
                // Ensure workspace template edits (`templates/*.typ`) are reloaded on preview refresh (review T3).
                self.engine.reset_files();
                let (compiled, doc, report) = publish::compile_snippet_preview(
                    ws,
                    &mut self.engine,
                    &request.id,
                    template,
                    request.unsaved(),
                )
                .map_err(|e| e.to_string())?;
                Ok((compiled, Some(doc), report))
            }
            _ => {
                let target = request.target();
                let kind = request.kind();
                let language = None;
                if let Target::Contest(ref contest_id) = target {
                    let hit = self.contest_baseline.as_ref().is_some_and(|b| {
                        b.rev == rev
                            && b.baseline_rev == baseline_rev
                            && b.contest_id == *contest_id
                            && b.kind == kind
                            && b.language == language
                    });
                    if !hit {
                        let built = publish::build_contest_preview_baseline(
                            ws,
                            &self.engine,
                            contest_id,
                            kind,
                            language,
                        )
                        .map_err(|e| e.to_string())?;
                        if built.has_missing_problem() {
                            if let Some(res) = publish::check_preview_with_baseline(
                                ws,
                                &mut self.engine,
                                &built,
                                request.unsaved(),
                            )
                            .map_err(|e| e.to_string())?
                            {
                                return Ok(res);
                            }
                            return publish::check_preview(
                                ws,
                                &mut self.engine,
                                &target,
                                kind,
                                language,
                                request.unsaved(),
                            )
                            .map_err(|e| e.to_string());
                        }
                        self.contest_baseline = Some(CachedContestBaseline {
                            rev,
                            baseline_rev,
                            contest_id: contest_id.clone(),
                            kind,
                            language,
                            baseline: built,
                        });
                    }
                    if let Some(cached) = self.contest_baseline.as_ref()
                        && let Some(res) = publish::check_preview_with_baseline(
                            ws,
                            &mut self.engine,
                            &cached.baseline,
                            request.unsaved(),
                        )
                        .map_err(|e| e.to_string())?
                    {
                        return Ok(res);
                    }
                }
                publish::check_preview(
                    ws,
                    &mut self.engine,
                    &target,
                    kind,
                    language,
                    request.unsaved(),
                )
                .map_err(|e| e.to_string())
            }
        }
    }
}

/// Background package build runner state shared between UI polling and worker thread.
#[derive(Default)]
pub(crate) struct PackageBuildSlot {
    pub(crate) seq: u32,
    pub(crate) running: bool,
    pub(crate) slug: Option<String>,
    pub(crate) mode: Option<String>,
    pub(crate) cancel_flag: Option<Arc<AtomicBool>>,
    pub(crate) cancelled: bool,
    pub(crate) phase: Option<String>,
    pub(crate) detail: Option<String>,
    pub(crate) completed: u32,
    pub(crate) total: u32,
    pub(crate) stress_progress: Option<Arc<AtomicUsize>>,
    pub(crate) live_cells: Vec<xcpc_judge::MatrixCell>,
    pub(crate) live_cells_index: HashMap<(u32, String), usize>,
    pub(crate) live_cells_json_cache: Option<String>,
    pub(crate) report_json: Option<String>,
    pub(crate) error: Option<String>,
}

/// Polling-free async batch task slot (`startBatchBuild` / `startBatchExport` + `nextBatchEvent`).
pub(crate) struct BatchTaskSlot {
    pub(crate) task_id: u32,
    pub(crate) running: bool,
    pub(crate) kind: String,
    pub(crate) cancel_flag: Option<Arc<AtomicBool>>,
    pub(crate) close_tx: Option<mpsc::Sender<BatchTaskEventJs>>,
    pub(crate) event_rx: Option<Arc<Mutex<mpsc::Receiver<BatchTaskEventJs>>>>,
    pub(crate) snapshot: BatchTaskSnapshotJs,
}

impl Default for BatchTaskSlot {
    fn default() -> Self {
        Self {
            task_id: 0,
            running: false,
            kind: "idle".to_owned(),
            cancel_flag: None,
            close_tx: None,
            event_rx: None,
            snapshot: BatchTaskSnapshotJs {
                kind: "idle".to_owned(),
                ..Default::default()
            },
        }
    }
}

/// Cached declarative schemas and font list for `list_templates_json` / `list_trd_templates_json`,
/// invalidated only when the workspace root or `templates/*.typ` `(name, len, mtime)` fingerprint changes.
pub(crate) struct TemplatesCache {
    pub(crate) root: PathBuf,
    pub(crate) fingerprint: Vec<(String, u64, Option<SystemTime>)>,
    pub(crate) templates: Vec<xcpc_domain::TemplateInfo>,
    pub(crate) fonts: Vec<String>,
}

/// Cached local template schema for `contests/<id>/template.typ` or `trds/<id>/template.typ`,
/// invalidated when the file's `(len, mtime)` changes.
pub(crate) struct LocalTemplateCacheEntry {
    pub(crate) len: u64,
    pub(crate) mtime: Option<SystemTime>,
    pub(crate) info: Option<xcpc_domain::TemplateInfo>,
}

/// Open workspace session state: workspace handle, index, watcher, prefs, and mutation revision.
pub(crate) struct WorkspaceSession {
    /// Bumped on workspace mutations, switches, and external watch events to invalidate `cached`.
    pub(crate) revision: Arc<AtomicU64>,
    /// Monotonic token incremented whenever a workspace open/init/switch/close begins,
    /// ensuring overlapping async transitions never let a stale worker overwrite `core`.
    pub(crate) transition_seq: AtomicU64,
    pub(crate) core: Mutex<CoreState>,
}

/// Typst compilation engines, preview snapshot, template schema caches, and pixel-layer protection.
///
/// Encapsulates the `active` before `PIXELS` lock-ordering invariant: `active` is private to
/// `RenderCache`, so every operation touching both `active` and `PIXELS` goes through methods here.
pub(crate) struct RenderCache {
    /// Lightweight UI-accessible snapshot of the latest compiled preview.
    pub(crate) snapshot: Mutex<Option<Arc<CachedSnapshot>>>,
    pub(crate) compiler: Mutex<CompilerState>,
    /// Bumped on disk saves that preserve `cached`/`snapshot` so the contest preview
    /// baseline is invalidated without forcing a redundant recompile on save.
    pub(crate) contest_baseline_rev: AtomicU64,
    /// Layer keys of the latest committed preview result, protected from LRU eviction.
    /// Always acquired before `PIXELS` when both locks are needed.
    active: Mutex<HashSet<String>>,
    /// Dedicated lightweight Typst engine for inline floating math previews (never contends with `compiler`).
    pub(crate) math_engine: Mutex<Engine>,
    /// Cached evaluated statement template schemas + engine font families.
    pub(crate) templates_cache: Mutex<Option<TemplatesCache>>,
    /// Cached evaluated TRD template schemas + engine font families.
    pub(crate) trd_templates_cache: Mutex<Option<TemplatesCache>>,
    /// Cached evaluated contest/TRD local template schemas keyed by `(workspace_root, rel_path)`.
    pub(crate) local_template_cache: Mutex<HashMap<(PathBuf, String), LocalTemplateCacheEntry>>,
}

impl RenderCache {
    /// Rasterizes visible pages/tiles and commits `active` before `PIXELS`.
    pub(crate) fn rasterize(
        &self,
        owner: u64,
        cached: &CachedCompile,
        scale: f32,
        view: &[PreviewView],
        cancel: CancelToken<'_>,
    ) -> (PreviewResult, bool) {
        rasterize_cached(owner, &self.active, cached, scale, view, cancel)
    }

    /// Speculatively pre-warms adjacent pages while preserving `active` before `PIXELS` lock order.
    pub(crate) fn prewarm(
        &self,
        owner: u64,
        cached: &CachedCompile,
        scale: f32,
        neighbor_pages: &[u32],
        cancel: CancelToken<'_>,
    ) -> u32 {
        prewarm_cached(owner, &self.active, cached, scale, neighbor_pages, cancel)
    }

    /// Clears protected layer keys and evicts tiles when switching preview targets.
    pub(crate) fn clear_for_target_switch(&self, owner: u64) {
        if let Ok(mut active) = self.active.lock() {
            active.clear();
        }
        if let Ok(mut pixels) = PIXELS.lock() {
            pixels.evict_tiles_for_owner(owner);
        }
    }

    /// Reclaims preview pixel buffers on view exit without blocking an active compile.
    pub(crate) fn reclaim_pixels(&self, owner: u64, clear_pixels: bool) {
        if clear_pixels && let Ok(mut active) = self.active.try_lock() {
            active.clear();
        }
        if let Ok(mut pixels) = PIXELS.lock() {
            if clear_pixels {
                pixels.remove_owner(owner);
            } else {
                pixels.evict_tiles_for_owner(owner);
            }
        }
    }

    /// Removes all pixel buffers owned by `owner` during `State::drop`.
    pub(crate) fn remove_owner_pixels(&self, owner: u64) {
        if let Ok(mut pixels) = PIXELS.lock() {
            pixels.remove_owner(owner);
        }
    }
}

/// Background job runners and transient undo/judge execution slots.
pub(crate) struct JobSlots {
    /// Background local Polygon package build slot.
    pub(crate) package_build: Arc<Mutex<PackageBuildSlot>>,
    /// Background snippet verification runner slot.
    pub(crate) snippet_verify: Arc<Mutex<crate::snippets::SnippetVerifySlot>>,
    /// Polling-free async batch build / export task slot.
    pub(crate) batch_task: Arc<Mutex<BatchTaskSlot>>,
    /// In-memory byte backup of the last `normalize_dirty_inputs` call for single-click undo.
    #[allow(clippy::type_complexity)]
    pub(crate) dirty_inputs_backup: Mutex<Option<(String, Vec<(String, Vec<u8>)>)>>,
    /// The practice window's running sample judge: its cancel flag and finished-case count.
    pub(crate) practice_run: Mutex<Option<(Arc<AtomicBool>, Arc<std::sync::atomic::AtomicUsize>)>>,
}

/// Long-lived runtime services: credentials, plugin watcher, Competitive Companion, and board cache.
pub(crate) struct RuntimeServices {
    /// Shared plugin credential store (OS keyring with in-memory fallback for headless tests).
    pub(crate) credentials: Arc<dyn xcpc_plugin::CredentialStore>,
    /// Ensures silent startup auto-sync fires at most once per session.
    pub(crate) startup_sync_triggered: AtomicBool,
    /// Watches `<dataDir>/plugins/` and registered linked dev plugin directories for hot reload.
    pub(crate) plugin_watcher: Mutex<Option<crate::plugins::PluginFileWatcher>>,
    /// Phase 11C Competitive Companion receiver (off until enabled in 设置).
    pub(crate) companion: crate::companion::CompanionService,
    /// Shared bounded LRU in-memory cache of parsed `BoardContestData` payloads across `InfoService` opens.
    pub(crate) board_mem_cache: Arc<xcpc_info::BoardMemoryCache>,
    /// Cached plugin-derived [`xcpc_sync::DifficultyResolver`] keyed by effective `data_dir`.
    /// Invalidated on plugin reload, install, uninstall, or mount sync.
    #[allow(clippy::type_complexity)]
    pub(crate) difficulty_resolver: Mutex<Option<(PathBuf, Arc<xcpc_sync::DifficultyResolver>)>>,
    /// Single-slot reusable [`xcpc_sync::SyncDb`] checkout pool keyed by effective `data_dir`.
    pub(crate) sync_db_pool: Mutex<Option<(PathBuf, xcpc_sync::SyncDb)>>,
}

pub struct State {
    pub(crate) id: u64,
    /// Where `prefs.json` (recent workspaces, layout & Frecency) is kept.
    pub data_dir: Option<PathBuf>,
    pub(crate) session: WorkspaceSession,
    pub(crate) render: RenderCache,
    pub(crate) jobs: JobSlots,
    pub(crate) services: RuntimeServices,
}

impl Drop for State {
    fn drop(&mut self) {
        if let Ok(mut build) = self.jobs.package_build.lock()
            && let Some(ref flag) = build.cancel_flag
        {
            flag.store(true, Ordering::Relaxed);
            build.cancelled = true;
        }
        self.stop_batch_task();
        self.stop_plugin_watcher();
        self.services.companion.stop();
        xcpc_trace::flush_if_env_configured();
        if let Ok(mut core) = self.session.core.lock() {
            core.watch_session = None;
            drop(core.watcher.take());
        }
        self.render.remove_owner_pixels(self.id);
    }
}

impl State {
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        let env_ws = std::env::var_os("XCPC_WORKSPACE").map(PathBuf::from);
        Self::new_with_sources(data_dir, env_ws.as_deref(), Path::new("."))
    }

    pub fn new_with_sources(
        data_dir: Option<PathBuf>,
        env_workspace: Option<&Path>,
        cwd: &Path,
    ) -> Self {
        let prefs = StoredPrefs::load(data_dir.as_deref());
        let mut last_workspace_missing = false;
        let workspace = match env_workspace {
            Some(dir) => Workspace::open(dir, false).ok(),
            None => Workspace::discover(cwd, false).ok().or_else(|| {
                let last = prefs.latest_workspace()?;
                if last.is_dir() && last.join(WORKSPACE_FILE).is_file() {
                    match Workspace::open(&last, false) {
                        Ok(ws) => Some(ws),
                        Err(_) => {
                            last_workspace_missing = true;
                            None
                        }
                    }
                } else {
                    last_workspace_missing = true;
                    None
                }
            }),
        };

        let primary_engine = Engine::new(&FontOptions::from_env(), None);
        let math_engine = primary_engine.share_fonts(None);
        let state = Self {
            id: NEXT_PREVIEW_ID.fetch_add(1, Ordering::Relaxed),
            data_dir,
            session: WorkspaceSession {
                revision: Arc::new(AtomicU64::new(0)),
                transition_seq: AtomicU64::new(0),
                core: Mutex::new(CoreState {
                    workspace: None,
                    last_workspace_missing,
                    index: Arc::new(WorkspaceIndex::default()),
                    watcher: None,
                    watch_session: None,
                    watch_seq: 0,
                    prefs,
                    workspace_profile_active: false,
                    exports: HashMap::new(),
                }),
            },
            render: RenderCache {
                snapshot: Mutex::new(None),
                compiler: Mutex::new(CompilerState {
                    engine: primary_engine,
                    engine_root: None,
                    last_files_rev: 0,
                    cached: None,
                    contest_baseline: None,
                }),
                contest_baseline_rev: AtomicU64::new(0),
                active: Mutex::new(HashSet::new()),
                math_engine: Mutex::new(math_engine),
                templates_cache: Mutex::new(None),
                trd_templates_cache: Mutex::new(None),
                local_template_cache: Mutex::new(HashMap::new()),
            },
            jobs: JobSlots {
                package_build: Arc::new(Mutex::new(PackageBuildSlot::default())),
                snippet_verify: Arc::new(Mutex::new(crate::snippets::SnippetVerifySlot::default())),
                batch_task: Arc::new(Mutex::new(BatchTaskSlot::default())),
                dirty_inputs_backup: Mutex::new(None),
                practice_run: Mutex::new(None),
            },
            services: RuntimeServices {
                credentials: Arc::new(xcpc_plugin::SystemKeyringStore::new()),
                startup_sync_triggered: AtomicBool::new(false),
                plugin_watcher: Mutex::new(None),
                companion: crate::companion::CompanionService::default(),
                board_mem_cache: Arc::new(xcpc_info::BoardMemoryCache::new()),
                difficulty_resolver: Mutex::new(None),
                sync_db_pool: Mutex::new(None),
            },
        };

        if let Some(ws) = workspace {
            let old = state.install_workspace(ws);
            drop(old);
        }
        state.sync_engine_plugin_mounts();
        state
    }
}
