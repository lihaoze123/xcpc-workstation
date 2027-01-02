//! Pure-Rust application layer for XCPC Workstation.
//!
//! Contains all NSH-independent business orchestration, workspace/preview/plugin/snippet/TRD
//! state machines, pixel-buffer LRU cache, cold-start snapshots, user preferences, theme
//! overrides, and canonical DTOs. Zero default dependency on `nsh-core` (enabled only via
//! the optional `nsh` feature for desktop bindings), `nsh-base`, GTK, or QuickJS.

pub mod ai_types;
pub mod cache;
pub mod cli_install;
pub mod clipboard;
pub mod companion;
pub mod env_settings_types;
pub mod file_transfer;
#[cfg(feature = "vello-preview")]
pub mod gpu_docs;
pub mod info;
pub mod info_types;
pub mod library;
pub mod notes;
pub mod notes_types;
pub mod packages;
pub mod plugin_tools_types;
pub mod plugins;
pub mod practice;
pub mod practice_bench;
pub mod practice_types;
pub mod prefs;
pub mod publish;
pub mod render_doc_types;
pub mod snapshot;
pub mod snippets;
pub mod snippets_types;
pub mod state;
pub mod sync;
pub mod theme_config;
pub mod training;
pub mod training_types;
pub mod types;
pub mod views;
pub mod vp_store;
pub mod web_session;
pub mod workspace_config;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use xcpc_storage::Workspace;

pub use crate::ai_types::*;
pub use crate::cache::{CancelToken, LayerKind, PIXELS, PixelCache, RgbaPixels};
pub use crate::env_settings_types::*;
pub use crate::info_types::*;
pub use crate::notes_types::*;
pub use crate::plugin_tools_types::*;
pub use crate::practice_types::*;
pub use crate::render_doc_types::*;
pub use crate::snippets_types::*;
pub use crate::state::{State, WatchSession};
pub use crate::theme_config::{
    ALLOWED_THEME_PRESETS, STARTER_THEME_TOML, ThemeColorEntryJs, ThemeOverridesJs,
    ensure_theme_file, load_theme_overrides, load_theme_overrides_layered, set_theme_preset,
};
pub use crate::training_types::*;
pub use crate::types::*;
pub use crate::web_session::{DesktopWebSessionBridge, WebFetchRequestJs};

/// Pure-Rust application controller owning the shared [`State`] and render generation counter.
///
/// Desktop shells (like `apps/desktop`'s NSH `Preview` class) wrap `AppController` and add
/// only UI-toolkit glue (async task scheduling, native file dialogs, JS DTO bindings, and
/// native widgets).
pub struct AppController {
    pub state: Arc<State>,
    /// Generation counter incremented on every compile/workspace switch so in-flight tile
    /// rasterization aborts as soon as a newer request arrives.
    pub generation: Arc<AtomicU64>,
}

impl Drop for AppController {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.state.stop_batch_task();
        self.state.stop_plugin_watcher();
        let old_watcher = self.state.stop_watcher();
        drop(old_watcher);
    }
}

impl AppController {
    #[allow(clippy::new_without_default)] // the JS constructor
    /// Opens the workspace named by `XCPC_WORKSPACE`, else the one containing the current
    /// directory, else the most recent workspace recorded in `<dataDir>/prefs.json` (or
    /// legacy `last-workspace`). Pass `process.dataDir` for persistence; `null` disables it.
    pub fn new(data_dir: Option<String>) -> Self {
        let data_dir = data_dir.map(|passed| {
            std::env::var_os("XCPC_DATA_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(passed))
        });
        AppController {
            state: Arc::new(State::new(data_dir)),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Markdown as the rich editor's document (JSON), `#tag`s as badges when asked.
    pub fn rich_doc_from_markdown(markdown: &str, inline_tags: bool) -> String {
        let opts = xcpc_convert::rich_doc::RichDocOptions { inline_tags };
        xcpc_convert::rich_doc::markdown_to_rich_doc(markdown, opts).to_string()
    }

    /// The rich editor's document (JSON) as canonical Markdown; unreadable JSON is empty.
    pub fn rich_doc_to_markdown(doc_json: &str) -> String {
        serde_json::from_str(doc_json)
            .map(|doc| xcpc_convert::rich_doc::rich_doc_to_markdown(&doc))
            .unwrap_or_default()
    }

    /// The workspace of the test fixture `contest-zh`.
    pub fn fixture() -> String {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/olymp-ref/contest-zh/workspace"
        )
        .to_owned()
    }

    /// Returns raw font file bytes for JetBrains Mono (Regular, Medium, Bold, Italic,
    /// BoldItalic) discovered from `XCPC_FONT_DIRS`, the executable's sibling `fonts/`
    /// directory, and (on macOS `.app` bundles) `Contents/Resources/fonts`, ready to pass
    /// to `registerFont(bytes)`.
    pub fn ui_fonts() -> Vec<Vec<u8>> {
        let mut dirs = Vec::new();
        if let Some(env_dirs) = std::env::var_os("XCPC_FONT_DIRS").filter(|v| !v.is_empty()) {
            dirs.extend(std::env::split_paths(&env_dirs));
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(parent) = exe.parent()
        {
            for candidate in app_font_dirs(parent) {
                if candidate.is_dir() {
                    dirs.push(candidate);
                }
            }
        }
        load_ui_fonts_from(&dirs)
    }

    /// Returns cached `@font-face` CSS rules embedding the host's bundled Inter and
    /// JetBrains Mono WOFF2 fonts as `data:font/woff2;base64,...` URIs so sandboxed
    /// WebView2/WebKitGTK plugins share the exact same typography as the native shell.
    pub fn webview_font_css(fallback_font_dir: Option<&Path>) -> String {
        static FONT_CSS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        FONT_CSS
            .get_or_init(|| {
                let mut dirs: Vec<PathBuf> = Vec::new();
                if let Ok(exe) = std::env::current_exe()
                    && let Some(dir) = exe.parent()
                {
                    dirs.push(dir.join("nsh/assets/src/ui/fonts"));
                    // macOS .app bundle: Contents/MacOS/<exe> -> Contents/Resources/nsh/assets/...
                    if let Some(contents) = dir.parent() {
                        dirs.push(contents.join("Resources/nsh/assets/src/ui/fonts"));
                    }
                }
                if let Some(fallback) = fallback_font_dir {
                    dirs.push(fallback.to_path_buf());
                }
                load_webview_font_css(&dirs)
            })
            .clone()
    }

    /// Returns build and runtime diagnostic info for the About view.
    pub fn about_info() -> AboutInfoJs {
        let font_source =
            if let Some(env_dirs) = std::env::var_os("XCPC_FONT_DIRS").filter(|v| !v.is_empty()) {
                let count = std::env::split_paths(&env_dirs).count();
                format!("环境变量 XCPC_FONT_DIRS（{count} 个目录）")
            } else if std::env::current_exe()
                .ok()
                .and_then(|p| {
                    p.parent()
                        .map(|d| app_font_dirs(d).into_iter().any(|dir| dir.is_dir()))
                })
                .unwrap_or(false)
            {
                "应用内置字体目录 + 系统字体".to_owned()
            } else if xcpc_engine::HAS_BUNDLED_FONTS {
                "内嵌字体 + 系统字体".to_owned()
            } else {
                "系统字体".to_owned()
            };
        AboutInfoJs {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            commit: env!("XCPC_GIT_COMMIT").to_owned(),
            build_date: env!("XCPC_BUILD_DATE").to_owned(),
            is_dev: cfg!(debug_assertions),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            font_source,
        }
    }

    /// Returns current offline performance trace status and Rust monotonic clock reading.
    pub fn trace_status() -> TraceStatusJs {
        let s = xcpc_trace::status();
        TraceStatusJs {
            enabled: s.enabled,
            event_count: s.event_count as u32,
            dropped_count: s.dropped_count as u32,
            rust_now_us: s.rust_now_us,
        }
    }

    /// Starts (or restarts) an offline performance trace recording session.
    pub fn trace_start() -> TraceStatusJs {
        let s = xcpc_trace::start();
        TraceStatusJs {
            enabled: s.enabled,
            event_count: s.event_count as u32,
            dropped_count: s.dropped_count as u32,
            rust_now_us: s.rust_now_us,
        }
    }

    /// Stops offline performance trace recording while keeping buffered events for export.
    pub fn trace_stop() -> TraceStatusJs {
        let s = xcpc_trace::stop();
        TraceStatusJs {
            enabled: s.enabled,
            event_count: s.event_count as u32,
            dropped_count: s.dropped_count as u32,
            rust_now_us: s.rust_now_us,
        }
    }

    /// Returns true when `XCPC_O11Y=1` requested opening the diagnostics window on launch.
    pub fn o11y_env_enabled() -> bool {
        xcpc_trace::o11y_env_enabled()
    }

    /// Polls incremental Rust trace events, structured logs, and pixel cache stats as JSON.
    pub fn o11y_poll_delta(after_event_seq: f64, after_log_seq: f64) -> String {
        let ev_seq = if after_event_seq > 0.0 {
            after_event_seq as u64
        } else {
            0
        };
        let lg_seq = if after_log_seq > 0.0 {
            after_log_seq as u64
        } else {
            0
        };
        let delta = xcpc_trace::poll_delta(ev_seq, lg_seq, 4_000, 1_000);
        let cache_stats = cache::pixel_cache_stats();
        serde_json::json!({
            "delta": delta,
            "cacheStats": cache_stats,
        })
        .to_string()
    }

    /// Clears buffered Rust trace events, always-on logs, and slow events.
    pub fn o11y_clear() {
        xcpc_trace::clear_all();
    }

    /// Reclaims idle pixel caches, Typst AST/comemo caches, and cold OS working-set pages.
    pub fn reclaim_memory(&self, clear_pixels: bool) {
        self.state.reclaim_memory(clear_pixels);
    }

    // ---- Workspace & settings ----------------------------------------------------------

    /// Opens the workspace at `path` instead.
    pub fn open_workspace(&self, path: String, read_only: bool) -> WorkspaceInfo {
        let token = self.state.begin_workspace_transition();
        Self::open_workspace_with_token(&self.state, &self.generation, path, read_only, token)
    }

    /// Token-guarded variant of [`Self::open_workspace`] for worker-thread offloading.
    pub fn open_workspace_with_token(
        state: &State,
        generation: &AtomicU64,
        path: String,
        read_only: bool,
        token: u64,
    ) -> WorkspaceInfo {
        if !state.is_workspace_transition_current(token) {
            return state.info();
        }
        match Workspace::open(&path, read_only) {
            Ok(ws) => {
                let info = Self::switch_with_token(state, generation, ws, token);
                if state.is_workspace_transition_current(token) {
                    xcpc_trace::log_info(
                        "desktop",
                        format!("Opened workspace: {}", info.root),
                        Some(serde_json::json!({
                            "problems": info.problems.len(),
                            "contests": info.contests.len(),
                            "readOnly": info.read_only,
                        })),
                    );
                }
                info
            }
            Err(e) => {
                let msg = e.human_message();
                xcpc_trace::log_error(
                    "desktop",
                    format!("Failed to open workspace {path}: {msg}"),
                    None,
                );
                WorkspaceInfo {
                    error: Some(msg),
                    ..Default::default()
                }
            }
        }
    }

    /// Inspects a folder to decide how the unified "Open Folder" flow should handle it:
    /// - `"workspace"`: already an XCPC workspace (`workspace.toml` in `path` or an ancestor) → open directly.
    /// - `"empty"`: empty (or not-yet-created) directory → initialize silently & open.
    /// - `"non_empty"`: contains other files and is not a workspace → prompt user confirmation before initializing.
    pub fn inspect_folder(&self, path: &str) -> String {
        classify_workspace_folder(Path::new(path)).to_owned()
    }

    /// Initializes a new XCPC workspace at `path` (creating `workspace.toml`, `problems/`,
    /// `contests/`, `.gitignore`, and a static `AGENTS.md` if absent) and switches to it.
    pub fn init_workspace(&self, path: String, template: Option<String>) -> WorkspaceInfo {
        let token = self.state.begin_workspace_transition();
        Self::init_workspace_with_token(&self.state, &self.generation, path, template, token)
    }

    /// Token-guarded variant of [`Self::init_workspace`] for worker-thread offloading.
    pub fn init_workspace_with_token(
        state: &State,
        generation: &AtomicU64,
        path: String,
        template: Option<String>,
        token: u64,
    ) -> WorkspaceInfo {
        if !state.is_workspace_transition_current(token) {
            return state.info();
        }
        match xcpc_storage::init_workspace_with_template(&path, template.as_deref()) {
            Ok(ws) => Self::switch_with_token(state, generation, ws, token),
            Err(e) => WorkspaceInfo {
                error: Some(e.human_message()),
                ..state.info()
            },
        }
    }

    /// Initializes a training-first workspace at `path` without pre-creating empty
    /// `problems/` or `contests/` directories, and switches to it.
    pub fn init_training_workspace(&self, path: String, template: Option<String>) -> WorkspaceInfo {
        let token = self.state.begin_workspace_transition();
        Self::init_training_workspace_with_token(
            &self.state,
            &self.generation,
            path,
            template,
            token,
        )
    }

    /// Token-guarded variant of [`Self::init_training_workspace`] for worker-thread offloading.
    pub fn init_training_workspace_with_token(
        state: &State,
        generation: &AtomicU64,
        path: String,
        template: Option<String>,
        token: u64,
    ) -> WorkspaceInfo {
        if !state.is_workspace_transition_current(token) {
            return state.info();
        }
        match xcpc_storage::init_training_workspace(&path, template.as_deref()) {
            Ok(ws) => Self::switch_with_token(state, generation, ws, token),
            Err(e) => WorkspaceInfo {
                error: Some(e.human_message()),
                ..state.info()
            },
        }
    }

    /// Default path for the one-click personal training workspace (`~/XCPC`).
    pub fn default_personal_workspace_dir(&self) -> String {
        Self::default_personal_workspace_dir_path()
    }

    fn default_personal_workspace_dir_path() -> String {
        let base = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        base.join("XCPC").to_string_lossy().into_owned()
    }

    /// Opens `~/XCPC` if it is already an XCPC workspace, or initializes it as a
    /// training-first workspace and switches to it.
    pub fn quick_start_personal_workspace(&self) -> WorkspaceInfo {
        let token = self.state.begin_workspace_transition();
        Self::quick_start_personal_workspace_with_token(&self.state, &self.generation, token)
    }

    /// Token-guarded variant of [`Self::quick_start_personal_workspace`] for worker-thread offloading.
    pub fn quick_start_personal_workspace_with_token(
        state: &State,
        generation: &AtomicU64,
        token: u64,
    ) -> WorkspaceInfo {
        if !state.is_workspace_transition_current(token) {
            return state.info();
        }
        let dir = Self::default_personal_workspace_dir_path();
        let p = std::path::Path::new(&dir);
        if p.join("workspace.toml").is_file() {
            return Self::open_workspace_with_token(state, generation, dir, false, token);
        }
        Self::init_training_workspace_with_token(state, generation, dir, None, token)
    }

    /// Initializes the built-in example workspace in a new or empty directory
    /// in the requested language (`"en"` / `"english"` or `"zh"` / `"chinese"`, default Chinese)
    /// and switches to it.
    pub fn init_example_workspace(
        &self,
        dir: String,
        template: Option<String>,
        language: Option<String>,
    ) -> WorkspaceInfo {
        let token = self.state.begin_workspace_transition();
        Self::init_example_workspace_with_token(
            &self.state,
            &self.generation,
            dir,
            template,
            language,
            token,
        )
    }

    /// Token-guarded variant of [`Self::init_example_workspace`] for worker-thread offloading.
    pub fn init_example_workspace_with_token(
        state: &State,
        generation: &AtomicU64,
        dir: String,
        template: Option<String>,
        language: Option<String>,
        token: u64,
    ) -> WorkspaceInfo {
        if !state.is_workspace_transition_current(token) {
            return state.info();
        }
        let lang = parse_example_language(language.as_deref());
        // A failed check must leave the current workspace and target untouched.
        let error = match std::fs::read_dir(&dir) {
            Ok(mut entries) => match entries.next() {
                None => None,
                Some(Ok(_)) => Some(match lang {
                    xcpc_domain::Language::English => {
                        "Choose an empty folder or enter a new workspace name.".to_owned()
                    }
                    _ => "请选择空文件夹，或填写新的工作区名称。".to_owned(),
                }),
                Some(Err(e)) => Some(e.to_string()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(e.to_string()),
        };
        if error.is_some() {
            return WorkspaceInfo {
                error,
                ..state.info()
            };
        }
        match xcpc_storage::init_example_workspace_with_options(&dir, template.as_deref(), lang) {
            Ok(ws) => Self::switch_with_token(state, generation, ws, token),
            Err(e) => WorkspaceInfo {
                error: Some(e.human_message()),
                ..state.info()
            },
        }
    }

    /// What the workspace has.
    pub fn workspace(&self) -> WorkspaceInfo {
        self.state.info()
    }

    /// Recently opened workspace directories, most recent first.
    pub fn recent_workspaces(&self) -> Vec<String> {
        self.state.recent_workspaces()
    }

    /// Removes a workspace path from the recent list without touching files on disk.
    pub fn remove_recent_workspace(&self, path: String) -> Vec<String> {
        self.state.remove_recent_workspace(&path)
    }

    /// Closes the currently active workspace and returns the empty [`WorkspaceInfo`].
    pub fn close_workspace(&self) -> WorkspaceInfo {
        let token = self.state.begin_workspace_transition();
        Self::close_workspace_with_token(&self.state, &self.generation, token)
    }

    /// Token-guarded variant of [`Self::close_workspace`] for worker-thread offloading.
    pub fn close_workspace_with_token(
        state: &State,
        generation: &AtomicU64,
        token: u64,
    ) -> WorkspaceInfo {
        if state.is_workspace_transition_current(token) {
            generation.fetch_add(1, Ordering::AcqRel);
        }
        let old_watcher = state.close_workspace_with_token(token);
        drop(old_watcher);
        state.info()
    }

    /// Generates the ready-to-paste JSON snippet for configuring `xcpc mcp` against the
    /// currently open workspace.
    pub fn mcp_config_snippet(&self) -> String {
        self.state.mcp_config_snippet()
    }

    // ---- File read / save & live watcher -----------------------------------------------

    /// Reads a file of the workspace for the editor together with its SHA-256 content hash
    /// (empty string when the file does not exist yet).
    pub fn read(&self, path: String) -> WorkspaceFile {
        self.state.read(path)
    }

    /// Atomically saves a workspace file, checking `expectedHash` when provided.
    ///
    /// Returns `{ conflict: true }` without overwriting when the file changed on disk since
    /// `expectedHash`. Successful writes are recorded in `SelfWriteTracker` so they are not
    /// echoed back by `nextChange()`, incrementally refresh the index, and preserve the
    /// compiled preview cache when the saved Markdown matches the already-compiled state.
    pub fn save(&self, path: String, text: String, expected_hash: Option<String>) -> SaveResult {
        self.state.save(path, text, expected_hash)
    }

    /// Where `text`'s Markdown structure lies (headings, emphasis, math, code, markup), as
    /// the conversion reads it, for the editor to style its source.
    pub fn markdown_spans(text: String) -> Vec<MarkdownSpanJs> {
        use xcpc_convert::SpanKind as K;
        // Byte offset → (line, UTF-16 column), walking the text once in span order.
        let mut starts = vec![0usize];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let at = |offset: usize| -> (u32, u32) {
            let line = starts.partition_point(|&s| s <= offset) - 1;
            let column = text[starts[line]..offset].encode_utf16().count();
            (line as u32, column as u32)
        };
        xcpc_convert::markdown_spans(&text)
            .into_iter()
            .map(|s| {
                let (start_line, start_column) = at(s.range.start);
                let (end_line, end_column) = at(s.range.end);
                let kind = match s.kind {
                    K::Heading => "heading",
                    K::Strong => "strong",
                    K::Emphasis => "emphasis",
                    K::Strikethrough => "strikethrough",
                    K::InlineMath => "inlineMath",
                    K::DisplayMath => "displayMath",
                    K::MathCommand => "mathCommand",
                    K::MathOperator => "mathOperator",
                    K::Code => "code",
                    K::CodeBlock => "codeBlock",
                    K::CodeComment => "codeComment",
                    K::CodeString => "codeString",
                    K::CodeKeyword => "codeKeyword",
                    K::CodeNumber => "codeNumber",
                    K::Link => "link",
                    K::Url => "url",
                    K::Table => "table",
                    K::Markup => "markup",
                };
                MarkdownSpanJs {
                    kind: kind.into(),
                    level: s.level.into(),
                    start_line,
                    start_column,
                    end_line,
                    end_column,
                }
            })
            .collect()
    }

    /// Reports independent PDF freshness (`exists`, `fresh`, `relPath`, `absPath`) for both
    /// the statements book and the editorial book of `request`'s target.
    pub fn export_status(&self, request: PreviewRequest) -> ExportBookStatusJs {
        self.state.export_status(&request)
    }

    /// Loads layered theme overrides (`default` -> `.xcpc/profile.toml` preset -> `<dataDir>/theme.toml`
    /// -> `<workspace>/.xcpc/theme.toml`).
    pub fn load_theme_overrides(&self) -> ThemeOverridesJs {
        let ws_root = self.state.workspace_root();
        let profile_preset = self
            .state
            .active_workspace_profile()
            .and_then(|p| p.appearance)
            .and_then(|a| a.theme_preset);
        theme_config::load_theme_overrides_layered(
            self.state.data_dir.as_deref(),
            ws_root.as_deref(),
            profile_preset.as_deref(),
        )
    }

    /// Atomically updates the top-level `preset` in `<dataDir>/theme.toml` (and writes back to
    /// `.xcpc/profile.toml` when workspace profile sync is active), returning the layered result.
    pub fn set_theme_preset(&self, preset: &str) -> Result<ThemeOverridesJs, String> {
        let updated = theme_config::set_theme_preset(self.state.data_dir.as_deref(), preset)?;
        if let Some(ref norm) = updated.preset {
            self.state.write_back_workspace_theme_preset(norm);
        }
        Ok(self.load_theme_overrides())
    }

    /// Reports portable workspace config (`.xcpc/`) status for the active workspace.
    pub fn workspace_profile_status(&self) -> WorkspaceProfileResultJs {
        self.state.workspace_profile_status()
    }

    /// Enables or disables saving personal config into the active workspace's `.xcpc/` directory.
    pub fn set_workspace_profile_enabled(&self, enabled: bool) -> WorkspaceProfileResultJs {
        self.state.set_workspace_profile_enabled(enabled)
    }

    /// Reports missing plugin repos and external plugins declared in `.xcpc/profile.toml`.
    pub fn workspace_missing_extensions(&self) -> WorkspaceMissingExtensionsResultJs {
        self.state.workspace_missing_extensions()
    }

    /// Detects the operating system UI locale and normalizes it to `"zh-CN"` or `"en"`.
    pub fn system_locale(&self) -> String {
        detect_system_locale().to_owned()
    }

    // ---- Problem library & editing -----------------------------------------------------

    /// Searches indexed problems using structured filters and normalized text matching.
    pub fn search_problems(&self, query: ProblemSearchQuery) -> Vec<ProblemSummaryJs> {
        self.state.search_problems(query)
    }

    /// Returns sorted distinct tags and external platforms across all indexed problems.
    pub fn workspace_facets(&self) -> WorkspaceFacets {
        self.state.workspace_facets()
    }

    /// Loads full problem details: metadata, statements & editorial with hashes, samples,
    /// solution filenames, and referencing contests.
    pub fn problem_detail(&self, id: String) -> ProblemDetailJs {
        self.state.problem_detail(&id)
    }

    /// Reads one solution file under `problems/<id>/solutions/<name>` read-only.
    pub fn read_solution(&self, id: String, name: String) -> WorkspaceFile {
        self.state.read_solution(&id, &name)
    }

    /// Assembles a standalone Markdown statement with `samples/` embedded before `## 提示` / `## Note`.
    pub fn export_markdown_with_samples(
        &self,
        id: String,
        unsaved_statement: Option<String>,
    ) -> Result<String, String> {
        self.state
            .export_markdown_with_samples(&id, unsaved_statement.as_deref())
    }

    /// Creates a new problem directory with `problem.toml`, a `statement.md` skeleton, and
    /// an empty `samples/` directory, refreshing the in-memory index.
    pub fn create_problem(&self, id: String, title: String) -> ActionResult {
        self.state.create_problem(&id, &title)
    }

    /// Recursively duplicates `problems/<sourceId>/` into `problems/<newId>/`, optionally
    /// updating `title` in `problem.toml`, and refreshes the in-memory index.
    pub fn duplicate_problem(
        &self,
        source_id: String,
        new_id: String,
        title: Option<String>,
    ) -> ActionResult {
        self.state
            .duplicate_problem(&source_id, &new_id, title.as_deref())
    }

    /// Partially updates `problems/<id>/problem.toml` via `toml_edit`, preserving comments,
    /// key order, and unknown fields.
    pub fn update_problem_meta(&self, id: String, patch: ProblemMetaPatchJs) -> ActionResult {
        self.state.update_problem_meta(&id, patch)
    }

    /// Deletes a problem from the library. Refuses with `code: "problem_referenced"` and
    /// `referencingContests` when any unfrozen contest references it.
    pub fn delete_problem(&self, id: String) -> ActionResult {
        self.state.delete_problem(&id)
    }

    // ---- Persistent problem groups & batch operations ----------------------------------

    /// Creates a new persistent problem group in `workspace.toml`.
    pub fn create_group(&self, name: String) -> ActionResult {
        self.state.create_group(&name)
    }

    /// Renames a persistent problem group in `workspace.toml` and all member `problem.toml` files.
    pub fn rename_group(&self, old_name: String, new_name: String) -> ActionResult {
        self.state.rename_group(&old_name, &new_name)
    }

    /// Deletes a persistent problem group from `workspace.toml` and ungroups member problems
    /// without deleting any problems.
    pub fn delete_group(&self, name: String) -> ActionResult {
        self.state.delete_group(&name)
    }

    /// Reorders declared persistent problem groups in `workspace.toml`.
    pub fn reorder_groups(&self, names: Vec<String>) -> ActionResult {
        self.state.reorder_groups(&names)
    }

    /// Sets or clears the persistent `group` on multiple problems in one batch.
    pub fn batch_set_group(
        &self,
        ids: Vec<String>,
        group: Option<String>,
    ) -> BatchMutationResultJs {
        self.state.batch_set_group(&ids, group.as_deref())
    }

    /// Adds and/or removes tags across multiple problems in one batch.
    pub fn batch_edit_tags(
        &self,
        ids: Vec<String>,
        add: Vec<String>,
        remove: Vec<String>,
    ) -> BatchMutationResultJs {
        self.state.batch_edit_tags(&ids, &add, &remove)
    }

    /// Sets or clears the difficulty (`1..=5`) across multiple problems in one batch.
    pub fn batch_set_difficulty(
        &self,
        ids: Vec<String>,
        difficulty: Option<u32>,
    ) -> BatchMutationResultJs {
        self.state.batch_set_difficulty(&ids, difficulty)
    }

    /// Atomically adds multiple problems to an existing contest, refusing if frozen/archived
    /// or if the resulting total exceeds 26 problems.
    pub fn batch_add_to_contest(
        &self,
        contest_id: String,
        problem_ids: Vec<String>,
    ) -> BatchMutationResultJs {
        self.state.batch_add_to_contest(&contest_id, &problem_ids)
    }

    /// Batch-deletes multiple problems, skipping any referenced by unfrozen contests with
    /// `code: "problem_referenced"` and `referencingContests`.
    pub fn batch_delete_problems(&self, ids: Vec<String>) -> BatchDeleteResultJs {
        self.state.batch_delete_problems(&ids)
    }

    /// Starts a strictly sequential background batch package build/verification task
    /// (`mode`: `"verify"` or `"debug"`). Stream progress via `nextBatchEvent(taskId)`.
    /// With `contest_id`, each problem is checked under that contest's overridden limits.
    pub fn start_batch_build(
        &self,
        ids: Vec<String>,
        mode: String,
        contest_id: Option<String>,
    ) -> BatchStartResultJs {
        self.state.start_batch_build(ids, mode, contest_id)
    }

    /// Starts a background batch export task (`format`: `"domjudge"`, `"hydro"`, or
    /// `"merged_pdf"`). Stream progress via `nextBatchEvent(taskId)`.
    pub fn start_batch_export(&self, req: BatchExportRequestJs) -> BatchStartResultJs {
        self.state.start_batch_export(req)
    }

    /// Cooperatively cancels the currently running background batch task, if any.
    pub fn cancel_batch_task(&self) -> ActionResult {
        self.state.cancel_batch_task()
    }

    /// Returns the latest snapshot of the active or most recently completed batch task.
    pub fn batch_task_status(&self) -> BatchTaskSnapshotJs {
        self.state.batch_task_status()
    }

    /// Saves `samples` into `problems/<id>/samples/` as `01.in`/`01.ans`..`NN.in`/`NN.ans`,
    /// stripping UTF-8 BOM and `\r` atomically and refreshing cache and index.
    pub fn save_samples(&self, id: String, samples: Vec<SamplePairJs>) -> ActionResult {
        self.state.save_samples(&id, samples)
    }

    /// Atomically writes raw image `bytes` (e.g. from `Clipboard.readImage()`) into the
    /// target problem's `assets/paste-YYYYMMDD-HHMMSS.<ext>` (auto-incrementing suffix on
    /// collision) and returns `"assets/<name>"`. Rejects read-only workspaces and frozen
    /// contests.
    pub fn import_image_bytes(
        &self,
        target: String,
        id: String,
        label: Option<String>,
        ext: String,
        bytes: Vec<u8>,
    ) -> Result<String, String> {
        self.state
            .import_image_bytes(&target, &id, label.as_deref(), &ext, &bytes)
    }

    /// Atomically renames `assets/<oldName>` to `assets/<newName>` and updates matching
    /// `assets/<oldName>` references in `statement*.md` and `editorial.md` (rolling back on error).
    pub fn rename_problem_asset(
        &self,
        target: String,
        id: String,
        label: Option<String>,
        old_name: String,
        new_name: String,
    ) -> ActionResult {
        self.state
            .rename_problem_asset(&target, &id, label.as_deref(), &old_name, &new_name)
    }

    /// Deletes `assets/<name>` inside the target problem while enforcing workspace sandbox,
    /// read-only mode, and frozen-contest guards.
    pub fn delete_problem_asset(
        &self,
        target: String,
        id: String,
        label: Option<String>,
        name: String,
    ) -> ActionResult {
        self.state
            .delete_problem_asset(&target, &id, label.as_deref(), &name)
    }

    /// Batch-deletes all unreferenced assets inside the target problem's `assets/` directory.
    pub fn clean_unused_assets(
        &self,
        target: String,
        id: String,
        label: Option<String>,
    ) -> CleanUnusedAssetsResultJs {
        self.state
            .clean_unused_assets(&target, &id, label.as_deref())
    }

    /// Sets or clears `{width=NN%}` on Markdown references to `assetName` in `docPath`
    /// (or across all `statement*.md` and `editorial.md` files when `docPath` is omitted).
    pub fn set_asset_width(
        &self,
        target: String,
        id: String,
        label: Option<String>,
        asset_name: String,
        width_pct: Option<f64>,
        doc_path: Option<String>,
    ) -> ActionResult {
        self.state.set_asset_width(
            &target,
            &id,
            label.as_deref(),
            &asset_name,
            width_pct,
            doc_path.as_deref(),
        )
    }

    /// Reads an image/asset inside the active workspace as `{ mimeType, base64, width?, height? }`.
    pub fn read_workspace_asset(&self, rel_path: String) -> WorkspaceAssetResultJs {
        self.state.read_workspace_asset(&rel_path)
    }

    // ---- Contest composition, overrides, stats, freeze & unfreeze ----------------------

    /// Loads full contest metadata and per-item effective/original values with override flags.
    pub fn contest_detail(&self, id: String) -> ContestDetailJs {
        self.state.contest_detail(&id)
    }

    /// Computes 8-tier difficulty distribution and tag counts for `id`.
    pub fn contest_stats(&self, id: String) -> ContestStatsJs {
        self.state.contest_stats(&id)
    }

    /// Creates a new empty contest via `compose_contest(id, [], { name })`, refusing if `id`
    /// already exists.
    pub fn create_contest(&self, id: String, name: String) -> ActionResult {
        self.state.create_contest(&id, &name)
    }

    /// Sets the ordered problem list for contest `id`, re-labelling `A..Z`, preserving
    /// existing overrides on kept problems, and removing overrides for dropped problems.
    pub fn compose_contest(&self, id: String, problem_ids: Vec<String>) -> ActionResult {
        self.state.compose_contest(&id, &problem_ids)
    }

    /// Removes `problem_id` (and its contest-level overrides) from `contest_id`, re-labelling
    /// the remaining problems `A..Z`. Works even when the removed or another referenced problem
    /// directory is missing on disk; refuses frozen, archived, or read-only contests.
    pub fn remove_problem_from_contest(
        &self,
        contest_id: String,
        problem_id: String,
    ) -> ActionResult {
        self.state
            .remove_problem_from_contest(&contest_id, &problem_id)
    }

    /// Partially updates `contests/<id>/contest.toml` metadata via `toml_edit`.
    pub fn update_contest_meta(&self, id: String, patch: ContestMetaPatchJs) -> ActionResult {
        self.state.update_contest_meta(&id, patch)
    }

    /// Archives or unarchives contest `id` (`archived = true` or removes `archived` in `contest.toml`).
    pub fn set_contest_archived(&self, id: String, archived: bool) -> ActionResult {
        self.state.set_contest_archived(&id, archived)
    }

    /// Sets or clears metadata overrides for `label` inside `contestId`. Passing `null`
    /// deletes that override; passing the original library/contest value auto-deletes it.
    pub fn set_override(
        &self,
        contest_id: String,
        label: String,
        patch: OverridePatchJs,
    ) -> ActionResult {
        self.state.set_override(&contest_id, &label, patch)
    }

    /// Byte-for-byte diff between a frozen contest's snapshot and the live library, for the
    /// unfreeze confirmation dialog.
    pub fn unfreeze_diff(&self, id: String) -> UnfreezeDiffResultJs {
        self.state.unfreeze_diff(&id)
    }

    /// Unfreezes a frozen contest (GUI-only, after human confirmation), deleting `snapshot/`
    /// and restoring live references.
    pub fn unfreeze_contest(&self, id: String) -> ActionResult {
        self.state.unfreeze_contest(&id)
    }

    // ---- Templates & declarative schemas -----------------------------------------------

    /// Returns JSON `{ default, workspaceOptions, templates, presets, fonts }` describing
    /// all workspace templates (`templates/*.typ`) with their evaluated `#let schema`
    /// definitions, installable preset seeds, workspace-level default options, and loaded
    /// font families.
    pub fn list_templates_json(&self) -> String {
        self.state.list_templates_json()
    }

    /// Updates `workspace.toml`'s default `template` and/or `[template-options.<tpl>]`.
    pub fn update_workspace_template(
        &self,
        template: Option<String>,
        clear_template: bool,
        options_json: Option<String>,
    ) -> ActionResult {
        self.state
            .update_workspace_template(template, clear_template, options_json)
    }

    /// Updates `workspace.toml`'s default `editorial-template` and `[template-options.<tpl>]`.
    pub fn update_workspace_editorial_template(
        &self,
        editorial_template: Option<String>,
        clear_editorial_template: bool,
        options_json: Option<String>,
    ) -> ActionResult {
        self.state.update_workspace_editorial_template(
            editorial_template,
            clear_editorial_template,
            options_json,
        )
    }

    /// Forks a workspace template `source` into `templates/<newName>.typ`.
    pub fn fork_template(&self, source: String, new_name: String) -> ActionResult {
        self.state.fork_template(&source, &new_name)
    }

    pub fn eject_plugin_template(
        &self,
        plugin_id: String,
        template_id: String,
        target_name: Option<String>,
    ) -> EjectPluginTemplateResultJs {
        self.state
            .eject_plugin_template(&plugin_id, &template_id, target_name.as_deref())
    }

    /// Installs a bundled preset seed (`olymp-classic`, `cnoi-classic`, `minimal`) into
    /// `templates/<targetName>.typ` (defaulting to `<presetId>`).
    pub fn install_preset_template(
        &self,
        preset_id: String,
        target_name: Option<String>,
    ) -> ActionResult {
        self.state
            .install_preset_template(&preset_id, target_name.as_deref())
    }

    /// Copies the contest's currently effective template to `contests/<contestId>/template.typ`
    /// so it can be edited independently for this contest.
    pub fn detach_contest_template(&self, contest_id: String) -> ActionResult {
        self.state.detach_contest_template(&contest_id)
    }

    /// Removes `contests/<contestId>/template.typ`, restoring reference to workspace templates.
    pub fn remove_contest_template(&self, contest_id: String) -> ActionResult {
        self.state.remove_contest_template(&contest_id)
    }

    // ---- Cmd+K fuzzy jump, Frecency & preferences --------------------------------------

    /// Fuzzy-searches problems, contests, and (when `activeContest` is given) the active
    /// contest's problem labels, ranked with persisted Frecency.
    pub fn fuzzy_jump(&self, query: String, active_contest: Option<String>) -> Vec<FuzzyHitJs> {
        self.state.fuzzy_jump(&query, active_contest.as_deref())
    }

    /// Records a visit (`"problem:<id>"`, `"contest:<id>"`, or
    /// `"contest_item:<contestId>:<label>"`) for Frecency ranking and persists `prefs.json`.
    pub fn record_visit(&self, key: String) {
        self.state.record_visit(&key);
    }

    /// Loads persisted desktop preferences from `<dataDir>/prefs.json`.
    pub fn load_prefs(&self) -> AppPrefsJs {
        self.state.load_prefs()
    }

    /// Persists desktop preferences atomically to `<dataDir>/prefs.json` (preserving
    /// persisted Frecency history).
    pub fn save_prefs(&self, prefs: AppPrefsJs) {
        self.state.save_prefs(prefs);
    }

    /// Restores the cold-start preview snapshot from `<dataDir>/snapshots/` if it matches
    /// the active workspace and current on-disk content hash; returns `null` otherwise.
    pub fn load_cold_start_snapshot(&self) -> Option<ColdStartSnapshotJs> {
        self.state.load_cold_start_snapshot()
    }

    // ---- Phase 3A: Local Polygon toolchain & package build -----------------------------

    /// Detects host C++ compilers (`g++` / `clang++`) taking persisted `cxxOverride` and
    /// `XCPC_CXX` into account.
    pub fn toolchain_status(&self) -> ToolchainStatusJs {
        self.state.toolchain_status()
    }

    /// Persists an explicit C++ compiler path override (passing `null` or empty clears it)
    /// and returns the refreshed toolchain detection status.
    pub fn set_cxx_override(&self, path: Option<String>) -> ToolchainStatusJs {
        self.state.set_cxx_override(path)
    }

    /// Validates and persists global C++ compile defaults (`defaultCppStd`, `defineLocal`,
    /// `extraCompileFlags`) into `prefs.json`.
    pub fn set_compile_defaults(
        &self,
        default_cpp_std: Option<String>,
        define_local: bool,
        extra_flags_raw: String,
    ) -> CompileDefaultsResultJs {
        self.state
            .set_compile_defaults(default_cpp_std, define_local, extra_flags_raw)
    }

    // ---- Phase 11A: Competitor C++ environment assistant (`xcpc env`) ------------------

    /// Runs the 10-item C++ environment doctor, automatically applying the persisted
    /// compiler override and active workspace root (works with no workspace open).
    pub fn env_doctor(
        &self,
        target_dir: Option<String>,
        companion_port: Option<u16>,
    ) -> EnvDoctorResultJs {
        self.state.env_doctor(target_dir, companion_port)
    }

    /// Builds (or returns cached) `bits/stdc++.h.gch` for the active compiler.
    pub fn env_pch_build(&self, force: bool) -> PchBuildActionResultJs {
        self.state.env_pch_build(force)
    }

    /// Removes one PCH cache entry (when `fingerprint` is provided) or all cached PCH entries.
    pub fn env_pch_clean(&self, fingerprint: Option<String>) -> PchCleanActionResultJs {
        self.state.env_pch_clean(fingerprint)
    }

    /// Generates or losslessly merges VS Code and/or `clangd` configs into `target_dir`
    /// (defaulting to the open workspace root) with active compiler, `gdb`, and `snippets/`.
    pub fn env_setup(
        &self,
        target_dir: Option<String>,
        editor: Option<String>,
    ) -> EditorSetupResultJs {
        self.state.env_setup(target_dir, editor)
    }

    /// Fast O(1) check for whether `slug` has a local Polygon package.
    pub fn has_package(&self, slug: String) -> bool {
        self.state.has_package(&slug)
    }

    /// Pure read-only inspection of a problem package (`hasPackage`, freshness, files,
    /// expanded tests, latest report, gates, and next steps).
    /// With `contest_id`, freshness follows that contest's overridden limits.
    pub fn inspect_package(
        &self,
        slug: String,
        contest_id: Option<String>,
    ) -> PackageInspectionResultJs {
        self.state.inspect_package_in(&slug, contest_id.as_deref())
    }

    /// Scaffolds a problem package with `testlib.h` templates without overwriting existing
    /// files, and returns the refreshed inspection JSON.
    pub fn init_package(&self, slug: String) -> PackageInitResultJs {
        self.state.init_package(&slug)
    }

    /// Scaffolds a problem package with optional Phase 3C features (`interactive`, `runs`, `subtasks`).
    pub fn init_package_with_options(
        &self,
        slug: String,
        interactive: bool,
        runs: Option<u32>,
        subtasks: bool,
    ) -> PackageInitResultJs {
        self.state
            .init_package_with_options(&slug, interactive, runs, subtasks)
    }

    /// Scaffolds a problem package with full options (`interactive`, `grader`, `sample_grader`, `runs`, `subtasks`).
    pub fn init_package_with_full_options(
        &self,
        slug: String,
        interactive: bool,
        grader: bool,
        sample_grader: bool,
        runs: Option<u32>,
        subtasks: bool,
    ) -> PackageInitResultJs {
        self.state.init_package_with_full_options(
            &slug,
            interactive,
            grader,
            sample_grader,
            runs,
            subtasks,
        )
    }

    /// Spawns a background thread to run `xcpc_judge::build_package` (`"debug"` or
    /// `"verify"`) with optional test/solution subset filters.
    pub fn start_package_build(
        &self,
        slug: String,
        mode: String,
        tests: Option<Vec<String>>,
        solutions: Option<Vec<String>>,
        contest_id: Option<String>,
    ) -> ActionResult {
        self.state
            .start_package_build(&slug, &mode, tests, solutions, contest_id)
    }

    pub fn start_package_stress(
        &self,
        slug: String,
        generator: String,
        args: String,
        solutions: Option<Vec<String>>,
        max_iter: Option<u32>,
        timeout_secs: Option<u64>,
    ) -> ActionResult {
        self.state
            .start_package_stress(&slug, &generator, &args, solutions, max_iter, timeout_secs)
    }

    /// Signals cancellation to the currently running background package build, if any.
    pub fn cancel_package_build(&self) -> ActionResult {
        self.state.cancel_package_build()
    }

    /// Returns the latest progress and completion snapshot of the background package build.
    pub fn package_build_status(&self) -> PackageBuildStatusJs {
        self.state.package_build_status()
    }

    /// Safely previews the head and tail lines of a single test case without loading huge
    /// files into the UI.
    pub fn inspect_test_case(
        &self,
        slug: String,
        selector: String,
        head_lines: Option<u32>,
        tail_lines: Option<u32>,
    ) -> TestCasePreviewJs {
        self.state
            .inspect_test_case(&slug, &selector, head_lines, tail_lines)
    }

    /// Updates `[package].checker` in `problem.toml` (built-in checker name or `"checker.cpp"`).
    pub fn set_package_checker(&self, slug: String, checker: String) -> ActionResult {
        self.state.set_package_checker(&slug, &checker)
    }

    /// Updates `[solutions.<name>]` (`main`, `expect`, `tags`) in `problem.toml`.
    pub fn set_solution_config(
        &self,
        slug: String,
        name: String,
        is_main: Option<bool>,
        expect: Option<Vec<String>>,
        tags: Option<Vec<String>>,
    ) -> ActionResult {
        self.state
            .set_solution_config(&slug, &name, is_main, expect, tags)
    }

    /// Creates a new boilerplate package source file (`solution`, `generator`, `validator`,
    /// `custom_checker`, `validator_self_test_valid`, `validator_self_test_invalid`,
    /// `checker_self_test_ok`, `checker_self_test_wa`).
    pub fn create_package_source(
        &self,
        slug: String,
        kind: String,
        name: String,
    ) -> PackageCreateResultJs {
        self.state.create_package_source(&slug, &kind, &name)
    }

    /// Adds a hand-written test file under `tests/` and appends a `[[test]]` rule.
    pub fn add_hand_test(
        &self,
        slug: String,
        name: Option<String>,
        tag: Option<String>,
        content: String,
    ) -> AddedTestResultJs {
        self.state
            .add_hand_test(&slug, name.as_deref(), tag.as_deref(), &content)
    }

    /// Appends a generator `[[test]]` batch rule to `problem.toml`.
    pub fn add_generator_test(
        &self,
        slug: String,
        generator: String,
        args: String,
        repeat: u32,
        tag: Option<String>,
        name: Option<String>,
    ) -> AddedTestResultJs {
        self.state.add_generator_test(
            &slug,
            &generator,
            &args,
            repeat,
            tag.as_deref(),
            name.as_deref(),
        )
    }

    /// Updates the 0-based generator `[[test]]` rule in `problem.toml` in-place via `toml_edit`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_generator_test(
        &self,
        slug: String,
        rule_index: u32,
        generator: String,
        args: String,
        repeat: u32,
        tag: Option<String>,
        name: Option<String>,
    ) -> ActionResult {
        self.state.update_generator_test(
            &slug,
            rule_index,
            &generator,
            &args,
            repeat,
            tag.as_deref(),
            name.as_deref(),
        )
    }

    /// Removes the 0-based `[[test]]` rule from `problem.toml`.
    pub fn remove_test_rule(&self, slug: String, rule_index: u32) -> ActionResult {
        self.state.remove_test_rule(&slug, rule_index)
    }

    /// Deletes a solution source file and removes its `[solutions.<name>]` table from `problem.toml`.
    pub fn delete_solution(&self, slug: String, name: String) -> ActionResult {
        self.state.delete_solution(&slug, &name)
    }

    /// Deletes a generator source file and optionally removes referencing `[[test]]` rules.
    pub fn delete_generator(
        &self,
        slug: String,
        filename: String,
        remove_referencing_tests: bool,
    ) -> ActionResult {
        self.state
            .delete_generator(&slug, &filename, remove_referencing_tests)
    }

    /// Deletes a validator or checker self-test file inside `problems/<slug>/tests/{validator,checker}/`.
    pub fn delete_self_test(&self, slug: String, rel_path: String) -> ActionResult {
        self.state.delete_self_test(&slug, &rel_path)
    }

    /// Deletes `interactor.cpp` (or versioned C++ variants) from `problems/<slug>/`.
    pub fn delete_interactor(&self, slug: String) -> ActionResult {
        self.state.delete_interactor(&slug)
    }

    /// Enables functional grader mode for `slug`, creating `grader/grader.cpp` (stub if
    /// `interactor.cpp` exists) and `grader/<slug_ident>.h` if absent.
    pub fn enable_grader_mode(&self, slug: String) -> PackageInitResultJs {
        self.state.enable_grader_mode(&slug)
    }

    /// Safely removes the entire `grader/` directory inside `problems/<slug>/`.
    pub fn delete_grader_dir(&self, slug: String) -> ActionResult {
        self.state.delete_grader_dir(&slug)
    }

    /// Reads a validated package source file inside `problems/<slug>/` (including `grader/`).
    pub fn read_package_source(&self, slug: String, rel_path: String) -> PackageFileContentJs {
        self.state.read_package_source(&slug, &rel_path)
    }

    /// Atomically writes a validated package source file inside `problems/<slug>/` (including `grader/`).
    pub fn write_package_source(
        &self,
        slug: String,
        rel_path: String,
        content: String,
    ) -> ActionResult {
        self.state.write_package_source(&slug, &rel_path, &content)
    }

    /// Safely deletes a validated package source file inside `problems/<slug>/` (including `grader/`).
    pub fn delete_package_source(&self, slug: String, rel_path: String) -> ActionResult {
        self.state.delete_package_source(&slug, &rel_path)
    }

    /// Safely renames a grader header (`grader/<old>.{h,hpp}`) to `grader/<new_name>`.
    pub fn rename_grader_header(
        &self,
        slug: String,
        old_rel_path: String,
        new_name: String,
    ) -> PackageCreateResultJs {
        self.state
            .rename_grader_header(&slug, &old_rel_path, &new_name)
    }

    /// Updates `[package].runs` in `problem.toml` (`null` or `1` returns to single-run default).
    pub fn set_package_runs(&self, slug: String, runs: Option<u32>) -> ActionResult {
        self.state.set_package_runs(&slug, runs)
    }

    /// Appends a `[[attachment]]` entry to `problem.toml`.
    pub fn add_package_attachment(
        &self,
        slug: String,
        file: String,
        name: Option<String>,
    ) -> ActionResult {
        self.state
            .add_package_attachment(&slug, &file, name.as_deref())
    }

    /// Copies a local file into `problems/<slug>/attachments/` and registers it in `problem.toml`.
    pub fn import_package_attachment(
        &self,
        slug: String,
        src_path: String,
        name: Option<String>,
    ) -> ActionResult {
        self.state
            .import_package_attachment(&slug, &src_path, name.as_deref())
    }

    /// Updates or clears the optional export filename on the `index`-th `[[attachment]]`.
    pub fn update_package_attachment_name(
        &self,
        slug: String,
        index: u32,
        name: Option<String>,
    ) -> ActionResult {
        self.state
            .update_package_attachment_name(&slug, index as usize, name.as_deref())
    }

    /// Removes the `index`-th `[[attachment]]` entry from `problem.toml`.
    pub fn remove_package_attachment(&self, slug: String, index: u32) -> ActionResult {
        self.state.remove_package_attachment(&slug, index as usize)
    }

    /// Adds or updates a `[[subtask]]` entry in `problem.toml` (matched by `id`).
    pub fn upsert_subtask(
        &self,
        slug: String,
        id: String,
        score: u32,
        depends: Vec<String>,
        scoring: String,
    ) -> ActionResult {
        self.state
            .upsert_subtask(&slug, &id, score, depends, &scoring)
    }

    /// Deletes a `[[subtask]]` entry by `subtaskId` and optionally clears references.
    pub fn delete_subtask(
        &self,
        slug: String,
        subtask_id: String,
        clear_references: bool,
    ) -> ActionResult {
        self.state
            .delete_subtask(&slug, &subtask_id, clear_references)
    }

    /// Sets or clears `[[test]].subtask` on the 0-based `ruleIndex` test rule.
    pub fn set_test_subtask(
        &self,
        slug: String,
        rule_index: u32,
        subtask: Option<String>,
    ) -> ActionResult {
        self.state
            .set_test_subtask(&slug, rule_index, subtask.as_deref())
    }

    /// Updates `[solutions.<name>]` OI scoring assertions (`scoreJson`, `subtasksJson`).
    pub fn set_solution_scoring(
        &self,
        slug: String,
        name: String,
        score_json: Option<String>,
        subtasks_json: Option<String>,
    ) -> ActionResult {
        self.state.set_solution_scoring(
            &slug,
            &name,
            score_json.as_deref(),
            subtasks_json.as_deref(),
        )
    }

    /// Deletes the 1-based sample pair (`samples/NN.{in,ans}`) and renumbers remaining samples contiguously.
    pub fn delete_sample(&self, slug: String, sample_index: u32) -> ActionResult {
        self.state.delete_sample(&slug, sample_index)
    }

    /// Normalizes CRLF, UTF-8 BOM, and missing trailing newlines across hand-written inputs.
    pub fn normalize_dirty_inputs(&self, slug: String) -> NormalizeDirtyResultJs {
        self.state.normalize_dirty_inputs(&slug)
    }

    /// Restores the original bytes from the most recent `normalizeDirtyInputs` call for `slug`.
    pub fn undo_normalize_dirty_inputs(&self, slug: String) -> ActionResult {
        self.state.undo_normalize_dirty_inputs(&slug)
    }

    /// Bounded read of a package file inside `problems/<slug>/` for the lightweight quick-editor
    /// (enforces a strict 256 KiB cap).
    pub fn read_package_file(&self, slug: String, rel_path: String) -> PackageFileContentJs {
        self.state.read_package_file(&slug, &rel_path)
    }

    /// Atomically saves a package file inside `problems/<slug>/` (max 256 KiB, sandboxed,
    /// conflict-checked against `expectedHash`, watcher self-write suppressed).
    pub fn save_package_file(
        &self,
        slug: String,
        rel_path: String,
        content: String,
        expected_hash: Option<String>,
    ) -> SavePackageFileResultJs {
        self.state
            .save_package_file(&slug, &rel_path, &content, expected_hash.as_deref())
    }

    // ---- Phase 3D: Sanitizer, external trial run, adopt & contest readiness audit ------

    /// Loads the latest isolated sanitizer report (`build/problems/<slug>/sanitizer-report.json`),
    /// returning `ok: true, report: undefined` when no sanitizer run has been recorded yet.
    pub fn load_sanitizer_report(&self, slug: String) -> SanitizerReportResultJs {
        self.state.load_sanitizer_report(&slug)
    }

    /// Explicitly adopts an external `.cpp` file into `problems/<slug>/solutions/` and registers
    /// it in `problem.toml` atomically.
    pub fn adopt_external_solution(
        &self,
        slug: String,
        source_file: String,
        name: Option<String>,
        expect: Option<Vec<String>>,
        tags: Option<Vec<String>>,
        is_main: Option<bool>,
    ) -> AdoptSolutionResultJs {
        self.state.adopt_external_solution(
            &slug,
            Path::new(&source_file),
            name,
            expect,
            tags,
            is_main,
        )
    }

    // ---- Phase 4A: Training status, URL resolution, Plugins & OJ Sync ------------------

    /// Creates a problem from a resolved OJ URL (or returns the existing problem ID if a
    /// matching `(platform, sourceId)` already exists in the workspace).
    #[allow(clippy::too_many_arguments)]
    pub fn create_problem_from_url(
        &self,
        id: String,
        title: String,
        platform: String,
        source_id: String,
        url: String,
        tags: Vec<String>,
        difficulty: Option<u32>,
    ) -> CreateProblemFromUrlResultJs {
        self.state
            .create_problem_from_url(&id, &title, &platform, &source_id, &url, tags, difficulty)
    }

    /// Returns all discovered plugins, subscribed repositories, and global sync settings.
    pub fn get_plugins_overview(&self) -> PluginsOverviewJs {
        self.state.get_plugins_overview()
    }

    /// Enables or disables a discovered plugin by ID.
    pub fn set_plugin_enabled(&self, id: String, enabled: bool) -> ActionResult {
        self.state.set_plugin_enabled(&id, enabled)
    }

    pub fn set_plugin_web_logged_in(&self, id: String, logged_in: bool) -> ActionResult {
        self.state.set_plugin_web_logged_in(&id, logged_in)
    }

    pub fn enable_web_session_bridge(&self) {
        self.state.enable_web_session_bridge();
    }

    /// Explicitly trusts a plugin awaiting permission confirmation (`pendingTrust = false`).
    pub fn trust_plugin(&self, id: String) -> ActionResult {
        self.state.trust_plugin(&id)
    }

    pub fn trust_plugins_batch(&self, ids: Vec<String>) -> ActionResult {
        self.state.trust_plugins_batch(&ids)
    }

    /// Re-scans `<dataDir>/plugins/` and returns the refreshed plugins overview.
    pub fn reload_plugins(&self) -> PluginsOverviewJs {
        self.state.get_plugins_overview()
    }

    /// Exports an embedded built-in plugin to `<dataDir>/plugins/<id>/` for local customization.
    pub fn export_builtin_plugin(&self, id: String) -> ExportPluginResultJs {
        self.state.export_builtin_plugin(&id)
    }

    /// Subscribes to a decentralized plugin repository (`index.json` URL).
    pub fn add_plugin_repo(&self, url: String) -> ActionResult {
        self.state.add_plugin_repo(&url)
    }

    /// Unsubscribes from a decentralized plugin repository URL.
    pub fn remove_plugin_repo(&self, url: String) -> ActionResult {
        self.state.remove_plugin_repo(&url)
    }

    /// Restores the official plugin repository subscription if it was removed.
    pub fn restore_official_plugin_repo(&self) -> ActionResult {
        self.state.restore_official_plugin_repo()
    }

    pub fn get_official_plugin_repo_mirror(&self) -> OfficialRepoMirrorResultJs {
        self.state.get_official_plugin_repo_mirror()
    }

    pub fn set_official_plugin_repo_mirror(
        &self,
        mirror_url: Option<String>,
        prefer_mirror: bool,
    ) -> OfficialRepoMirrorResultJs {
        self.state
            .set_official_plugin_repo_mirror(mirror_url, prefer_mirror)
    }

    /// Sets (or clears when empty) the single OJ handle for `platform`.
    pub fn set_sync_handle(&self, platform: String, handle: String) -> ActionResult {
        self.state.set_sync_handle(&platform, &handle)
    }

    /// Toggles silent OJ auto-sync on application startup.
    pub fn set_auto_sync_on_startup(&self, enabled: bool) -> ActionResult {
        self.state.set_auto_sync_on_startup(enabled)
    }

    /// Stores (or deletes when empty) a plugin credential in the OS keyring.
    pub fn set_plugin_credential(
        &self,
        plugin_id: String,
        key: String,
        value: String,
    ) -> ActionResult {
        self.state.set_plugin_credential(&plugin_id, &key, &value)
    }

    // ---- Phase 4B: Training Dashboard, Contests Calendar, Submissions & Ingest ---------

    /// Computes the training dashboard analytics payload.
    pub fn training_dashboard(
        &self,
        window: Option<String>,
        heatmap_year: Option<i32>,
        tag_min_difficulty: Option<u32>,
    ) -> TrainingDashboardResultJs {
        self.state
            .training_dashboard(window, heatmap_year, tag_min_difficulty)
    }

    /// Computes full-history training progression (skill tree, problem sheets & achievements).
    pub fn training_progression(&self, preset: Option<String>) -> TrainingProgressionResultJs {
        self.state.training_progression(preset)
    }

    /// Sets or clears a manual status override (`auto | learning | proficient`) for a skill node
    /// in `training/skill-states.toml` and returns the updated `TrainingProgression`.
    pub fn training_skill_set(
        &self,
        node_id: String,
        status: String,
    ) -> TrainingProgressionResultJs {
        self.state.training_skill_set(&node_id, &status)
    }

    /// Batch-updates manual status overrides (`auto | learning | proficient`) for all nodes in a
    /// skill domain inside `training/skill-states.toml` and returns the updated
    /// `TrainingProgression`.
    pub fn training_domain_skill_set(
        &self,
        domain_id: String,
        status: String,
    ) -> TrainingProgressionResultJs {
        self.state.training_domain_skill_set(&domain_id, &status)
    }

    /// Marks all currently unlocked achievements as seen in `oj_sync.db`.
    pub fn training_achievements_mark_seen(&self) -> ActionResult {
        self.state.training_achievements_mark_seen()
    }

    /// Lists all active problem sheets (built-in, plugin, and workspace) as JSON.
    pub fn list_problem_sheets(&self) -> JsonReportResultJs {
        self.state.list_problem_sheets()
    }

    /// Returns a single active problem sheet by ID (with derived AC statuses) as JSON.
    pub fn get_problem_sheet(&self, sheet_id: String) -> JsonReportResultJs {
        self.state.get_problem_sheet(&sheet_id)
    }

    /// Creates a new workspace problem sheet in `training/sheets/<id>.toml` and returns
    /// the updated `TrainingProgression`.
    pub fn create_workspace_problem_sheet(
        &self,
        req: CreateWorkspaceSheetRequestJs,
    ) -> TrainingProgressionResultJs {
        self.state.create_workspace_problem_sheet(req)
    }

    /// Creates or replaces a workspace problem sheet in `training/sheets/<id>.toml` and
    /// returns the updated `TrainingProgression` JSON.
    pub fn upsert_workspace_problem_sheet(&self, sheet_json: String) -> JsonReportResultJs {
        self.state.upsert_workspace_problem_sheet(&sheet_json)
    }

    /// Inserts or updates a section in a workspace problem sheet and returns the updated
    /// `TrainingProgression`.
    pub fn upsert_workspace_sheet_section(
        &self,
        sheet_id: String,
        section: ProblemSheetSectionInputJs,
    ) -> TrainingProgressionResultJs {
        self.state
            .upsert_workspace_sheet_section(&sheet_id, section)
    }

    /// Appends a problem item to a section of a workspace problem sheet and returns the
    /// updated `TrainingProgression`.
    pub fn add_workspace_sheet_item(
        &self,
        sheet_id: String,
        section_id: String,
        item: ProblemSheetItemInputJs,
    ) -> TrainingProgressionResultJs {
        self.state
            .add_workspace_sheet_item(&sheet_id, &section_id, item)
    }

    /// Toggles local AC / clear status for a problem sheet item in `training/logs.jsonl`
    /// and returns the updated `TrainingProgression`.
    pub fn toggle_sheet_item_ac(
        &self,
        req: ToggleSheetItemAcRequestJs,
    ) -> TrainingProgressionResultJs {
        self.state.toggle_sheet_item_ac(req)
    }

    /// Queries aggregated upcoming / running (and optional finished) OJ contests.
    pub fn training_contests(
        &self,
        platform: Option<String>,
        include_finished: bool,
    ) -> TrainingContestsResultJs {
        self.state.training_contests(platform, include_finished)
    }

    /// Queries synced submissions (raw or deduplicated per problem), enriched with
    /// `library_problem_id` from the open workspace.
    pub fn training_submissions(
        &self,
        query: TrainingSubmissionsQueryJs,
    ) -> TrainingSubmissionsResultJs {
        self.state.training_submissions(query)
    }

    /// Returns typed metadata for all discovered `oj_source` plugins (`[difficulty]`, `[rating]`,
    /// `[oj]`), used to show native difficulty as a reference.
    pub fn oj_platforms_metadata(&self) -> OjPlatformsMetadataResultJs {
        self.state.oj_platforms_metadata()
    }

    /// Matches a raw difficulty value against a plugin `[difficulty]` spec using Rust Core rules.
    pub fn match_difficulty_tier(
        spec: DifficultySpecJs,
        raw_rating: i32,
    ) -> Option<DifficultyTierSpecJs> {
        let core_spec = xcpc_plugin::DifficultySpec::from(&spec);
        core_spec
            .match_tier(i64::from(raw_rating))
            .map(DifficultyTierSpecJs::from)
    }

    /// Matches a user/contest rating against a plugin `[rating]` spec using Rust Core rules.
    pub fn match_rating_tier(spec: RatingSpecJs, rating: i32) -> Option<RatingTierSpecJs> {
        let core_spec = xcpc_plugin::RatingSpec::from(&spec);
        core_spec
            .match_tier(i64::from(rating))
            .map(RatingTierSpecJs::from)
    }

    /// Sets (or clears, with `None`) the self-rated difficulty (`1..=5`) of training keys
    /// (`codeforces:1999a`, `board:<contest>/<label>`) in `training/difficulty.toml`.
    pub fn set_training_difficulty(
        &self,
        keys: Vec<String>,
        difficulty: Option<u32>,
    ) -> ActionResult {
        self.state.set_training_difficulty(&keys, difficulty)
    }

    /// 训练 → 做题: VP groups (status per problem) and loose problems.
    pub fn training_practice(&self) -> TrainingPracticeResultJs {
        self.state.training_practice()
    }

    /// Scoped binding lookup for a single board contest.
    pub fn training_contest_binding(&self, contest_id: String) -> TrainingContestBindingResultJs {
        self.state.training_contest_binding(&contest_id)
    }

    /// 笔记: the timeline (`{ query?, tag?, link?, limit? }`), tag counts and link names.
    pub fn notes_list(&self, req: Option<NotesListRequestJs>) -> NotesListResultJs {
        self.state.notes_list(req.unwrap_or_default())
    }

    /// 笔记: one note.
    pub fn notes_read(&self, id: String) -> NoteMutationResultJs {
        self.state.notes_read(&id)
    }

    /// 笔记: creates or rewrites a note (`{ id?, body, links?, pinned? }`).
    pub fn notes_write(&self, req: NoteWriteRequestJs) -> NoteMutationResultJs {
        self.state.notes_write(req)
    }

    /// 笔记: pins or unpins a note.
    pub fn notes_set_pinned(&self, id: String, pinned: bool) -> NoteMutationResultJs {
        self.state.notes_set_pinned(&id, pinned)
    }

    /// 笔记: deletes a note.
    pub fn notes_delete(&self, id: String) -> ActionResult {
        self.state.notes_delete(&id)
    }

    /// 笔记: how many notes link each object.
    pub fn notes_link_counts(&self) -> NoteLinkCountsResultJs {
        self.state.notes_link_counts()
    }

    /// 笔记: the `@` picker's candidates for `query`.
    pub fn notes_link_candidates(&self, query: String) -> NoteLinkCandidatesResultJs {
        self.state.notes_link_candidates(&query)
    }

    /// 笔记: saves a pasted image under `notes/assets/`, returning `assets/<name>`.
    pub fn notes_import_image(&self, ext: String, bytes: Vec<u8>) -> Result<String, String> {
        self.state.notes_import_image(&ext, &bytes)
    }

    /// 笔记: imports a local image or attachment into `notes/assets/`.
    pub fn notes_import_asset_file(&self, source_path: String) -> NoteAssetImportResultJs {
        self.state.notes_import_asset_file(&source_path)
    }

    /// 笔记: renders arbitrary markdown (with KaTeX) for live split-pane preview.
    pub fn notes_render_markdown(&self, text: String) -> RenderDocResultJs {
        let doc = xcpc_info::render_note_markdown(&text);
        RenderDocResultJs::ok(FeedRenderDocJs::from(doc))
    }

    /// 笔记: an image a note shows, as base64.
    pub fn notes_read_asset(&self, rel: String) -> WorkspaceAssetResultJs {
        self.state.notes_read_asset(&rel)
    }

    /// Binds a VP'd contest to an OJ contest URL in `training/bindings.json` (empty URL unbinds).
    pub fn training_bind_contest(&self, contest_id: String, url: String) -> BindContestResultJs {
        self.state.training_bind_contest(&contest_id, &url)
    }

    /// Binds one VP problem to an OJ problem URL by hand (empty URL drops the row's binding).
    pub fn training_bind_problem(
        &self,
        contest_id: String,
        label: String,
        url: String,
    ) -> BindProblemResultJs {
        self.state.training_bind_problem(&contest_id, &label, &url)
    }

    /// Sets a 做题 problem's status by key (`board:<contest>/<label>` or a loose problem's key).
    pub fn training_practice_set_status(&self, key: String, status: String) -> ActionResult {
        self.state.training_practice_set_status(&key, &status)
    }

    pub fn training_practice_groups_edit(
        &self,
        req: PracticeGroupsEditJs,
    ) -> PracticeGroupsResultJs {
        self.state.training_practice_groups_edit(req)
    }

    // ---- Phase 11C: practice workbench & Competitive Companion receiver ------------------

    /// 设置 → 做题: the practice settings and the effective root.
    pub fn practice_settings(&self) -> PracticeSettingsResultJs {
        self.state.practice_settings()
    }

    /// Saves the practice settings and starts / stops the receiver to match.
    pub fn set_practice_settings(&self, config: PracticeConfigJs) -> PracticeSettingsResultJs {
        let res = self.state.set_practice_settings(config);
        if res.ok {
            self.state.companion_sync();
        }
        res
    }

    /// The receiver's status after matching it to the saved settings.
    pub fn companion_sync(&self) -> CompanionStatusJs {
        CompanionStatusJs::from(self.state.companion_sync())
    }

    pub fn practice_local_list(&self) -> LocalPracticeListResultJs {
        self.state.practice_local_list()
    }

    pub fn practice_open(&self, req: PracticeOpenRequestJs) -> BenchDetailResultJs {
        self.state.practice_open(req)
    }

    pub fn practice_detail(&self, dir: String) -> BenchDetailResultJs {
        self.state.practice_detail(&dir)
    }

    pub fn practice_new(&self, input: String) -> PracticeNewResultJs {
        self.state.practice_new(&input)
    }

    pub fn practice_path_preview(
        &self,
        req: PracticePathPreviewRequestJs,
    ) -> PracticePathPreviewResultJs {
        self.state.practice_path_preview(req)
    }

    pub fn practice_save_sample(
        &self,
        dir: String,
        name: Option<String>,
        input: String,
        expected: String,
    ) -> BenchDetailResultJs {
        self.state
            .practice_save_sample(&dir, name.as_deref(), &input, &expected)
    }

    pub fn practice_delete_sample(&self, dir: String, name: String) -> BenchDetailResultJs {
        self.state.practice_delete_sample(&dir, &name)
    }

    pub fn practice_update_meta(
        &self,
        dir: String,
        patch: PracticeMetaPatchJs,
    ) -> PracticeMetaResultJs {
        self.state.practice_update_meta(&dir, patch)
    }

    pub fn practice_source_stamp(&self, dir: String) -> String {
        self.state.practice_source_stamp(&dir)
    }

    pub fn practice_run_cancel(&self) {
        self.state.practice_run_cancel();
    }

    pub fn practice_run_progress(&self) -> u32 {
        self.state.practice_run_progress()
    }

    pub fn practice_stress_init(&self, dir: String) -> BenchDetailResultJs {
        self.state.practice_stress_init(&dir)
    }

    pub fn practice_save_stress_sample(
        &self,
        dir: String,
        input: String,
        expected: String,
    ) -> BenchDetailResultJs {
        self.state
            .practice_save_stress_sample(&dir, &input, &expected)
    }

    pub fn practice_bundle(&self, dir: String) -> PracticeBundleResultJs {
        self.state.practice_bundle(&dir)
    }

    pub fn practice_open_editor(
        &self,
        dir: String,
        file: Option<String>,
    ) -> PracticeOpenEditorResultJs {
        self.state.practice_open_editor(&dir, file.as_deref())
    }

    pub fn practice_mark(&self, dir: String, status: String) -> PracticeMarkResultJs {
        self.state.practice_mark(&dir, &status)
    }

    /// Opens the `main.cpp` template file in the editor (creating it from the current one).
    pub fn practice_template_edit(&self) -> PracticeOpenEditorResultJs {
        self.state.practice_template_edit()
    }

    /// Goes back to the built-in `main.cpp` template.
    pub fn practice_template_reset(&self) -> PracticeSettingsResultJs {
        self.state.practice_template_reset()
    }

    /// Reads the practice problem's source file for read-only inline preview (128 KiB cap, spec §4.1).
    pub fn practice_read_source(&self, dir: String) -> PracticeSourcePreviewResultJs {
        self.state.practice_read_source(&dir)
    }

    pub fn training_import_contest_upsolve(
        &self,
        platform: String,
        contest_id: String,
        contest_name: Option<String>,
    ) -> ImportContestUpsolveResultJs {
        self.state
            .training_import_contest_upsolve(&platform, &contest_id, contest_name.as_deref())
    }

    /// Lists recent official OJ contests with per-problem upsolve status.
    pub fn training_recent_official_contests(
        &self,
        limit: Option<u32>,
    ) -> RecentOfficialContestsResultJs {
        self.state.training_recent_official_contests(limit)
    }

    pub fn training_log_record(&self, req: ManualLogRequestJs) -> ManualLogResultJs {
        self.state.training_log_record(req)
    }

    /// Opens an external `http://` or `https://` URL in the user's default browser.
    pub fn open_external_url(url: String) -> ActionResult {
        let trimmed = url.trim();
        if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
            return ActionResult::err(
                "invalid_url",
                "only http:// and https:// URLs are supported",
            );
        }
        match open_shell_target(std::ffi::OsStr::new(trimmed)) {
            Ok(()) => ActionResult::ok(),
            Err(err) => ActionResult::err("io", err),
        }
    }

    // ---- Phase 4C: Toolbox, Plugin UI SDK, Commands & Importer/Exporter ----------------

    /// Lists all enabled `tool` plugins and their declared headless tools.
    pub fn plugin_list_tools(&self) -> PluginToolsListResultJs {
        self.state.plugin_list_tools()
    }

    /// Loads the pure-Web HTML entry (`ui.html`) for an enabled, trusted UI plugin.
    pub fn load_plugin_ui_html(&self, plugin_id: String) -> PluginUiHtmlJs {
        self.state.load_plugin_ui_html(&plugin_id)
    }

    /// Executes a permission-checked read-only workspace query (`listProblems`, `getProblem`,
    /// `listContests`, `getContest`) on behalf of a plugin (`pending_trust == false` and
    /// `manifest.permissions.workspace_read == true` are enforced in Core).
    pub fn plugin_workspace_query(
        &self,
        plugin_id: String,
        method: String,
        args_json: Option<String>,
    ) -> PluginWorkspaceResultJs {
        self.state
            .plugin_workspace_query(&plugin_id, &method, args_json.as_deref())
    }

    /// Returns the user's bound OJ accounts (platform, handle, cached rating/rank) for an
    /// enabled, trusted plugin. Exposes no credentials or private submission data.
    pub fn plugin_list_oj_accounts(&self, plugin_id: String) -> PluginWorkspaceResultJs {
        self.state.plugin_list_oj_accounts(&plugin_id)
    }

    /// Renders an SVG string to a PNG image (base64-encoded) via `resvg` + `tiny-skia`.
    pub fn plugin_render_svg_png(svg: String, scale: Option<f64>) -> PluginRenderPngResultJs {
        State::plugin_render_svg_png(&svg, scale)
    }

    /// Renders an untrusted Typst snippet inside an isolated pure-memory engine on behalf of an
    /// enabled, trusted plugin.
    pub fn plugin_render_typst(
        &self,
        plugin_id: String,
        source: String,
        opts_json: Option<String>,
    ) -> PluginWorkspaceResultJs {
        self.state
            .plugin_render_typst(&plugin_id, &source, opts_json.as_deref())
    }

    /// Converts LaTeX math via MiTeX and renders it inside an isolated pure-memory engine on behalf
    /// of an enabled, trusted plugin.
    pub fn plugin_render_math(
        &self,
        plugin_id: String,
        latex: String,
        opts_json: Option<String>,
    ) -> PluginWorkspaceResultJs {
        self.state
            .plugin_render_math(&plugin_id, &latex, opts_json.as_deref())
    }

    /// Lists commands registered by enabled plugins matching `context` (`"global" | "problem" | "contest"`).
    pub fn plugin_list_commands(&self, context: Option<String>) -> PluginCommandsListResultJs {
        self.state.plugin_list_commands(context)
    }

    /// Synchronously reads a key from the plugin's persistent KV store (`<dataDir>/plugin_kv/<id>.json`).
    pub fn plugin_kv_get(&self, plugin_id: String, key: String) -> PluginKvResultJs {
        self.state.plugin_kv_get(&plugin_id, &key)
    }

    /// Synchronously writes a JSON-encoded value into the plugin's persistent KV store.
    pub fn plugin_kv_set(
        &self,
        plugin_id: String,
        key: String,
        value_json: String,
    ) -> ActionResult {
        self.state.plugin_kv_set(&plugin_id, &key, &value_json)
    }

    /// Synchronously removes a key from the plugin's persistent KV store.
    pub fn plugin_kv_remove(&self, plugin_id: String, key: String) -> ActionResult {
        self.state.plugin_kv_remove(&plugin_id, &key)
    }

    /// Uninstalls a locally installed plugin, unlinks a dev-linked plugin (never deleting source dir),
    /// or reverts a local override back to the built-in version.
    pub fn uninstall_plugin(&self, id: String) -> InstallPluginResultJs {
        self.state.uninstall_plugin(&id)
    }

    /// Lists all importers declared by enabled plugins.
    pub fn plugin_list_importers(&self) -> PluginImportersListResultJs {
        self.state.plugin_list_importers()
    }

    /// Lists all exporters declared by enabled plugins.
    pub fn plugin_list_exporters(&self) -> PluginExportersListResultJs {
        self.state.plugin_list_exporters()
    }

    // ---- Phase 5: Algorithm Snippets, Bundler & Living TRDs ----------------------------

    /// Lists all workspace snippets with verification status, reverse dependencies, and tags.
    pub fn list_snippets(&self) -> SnippetListResultJs {
        self.state.list_snippets()
    }

    /// Loads one snippet's full detail, verification status, and last cached report.
    pub fn load_snippet(&self, slug: String) -> SnippetDetailResultJs {
        self.state.load_snippet(&slug)
    }

    /// Creates a new snippet under `snippets/<slug>/` (auto-generates slug from title when empty).
    pub fn create_snippet(
        &self,
        slug: String,
        meta: SnippetMetaJs,
        code: Option<String>,
        notes: Option<String>,
    ) -> ActionResult {
        self.state
            .create_snippet(&slug, meta, code.as_deref(), notes.as_deref())
    }

    /// Suggests a unique ASCII slug for a `"snippet"` or `"problem"` title (Chinese -> pinyin).
    pub fn suggest_slug(&self, title: String, kind: String) -> String {
        if kind.eq_ignore_ascii_case("problem") {
            self.state.suggest_problem_slug(&title)
        } else {
            self.state.suggest_snippet_slug(&title)
        }
    }

    /// Returns the Core platform display table (full & short names).
    pub fn platform_display_table(&self) -> PlatformDisplayTableResultJs {
        self.state.platform_display_table()
    }

    /// Partially updates `snippets/<slug>/snippet.toml` via `toml_edit`.
    pub fn update_snippet_meta(&self, slug: String, patch: SnippetMetaPatchJs) -> ActionResult {
        self.state.update_snippet_meta(&slug, patch)
    }

    /// Atomically writes a single file inside `snippets/<slug>/` (`code.hpp`, `notes.md`,
    /// `test.cpp`, `verify_*.cpp`, etc.).
    pub fn write_snippet_file(
        &self,
        slug: String,
        file_name: String,
        content: String,
    ) -> ActionResult {
        self.state.write_snippet_file(&slug, &file_name, &content)
    }

    /// Deletes `snippets/<slug>/`.
    pub fn delete_snippet(&self, slug: String) -> ActionResult {
        self.state.delete_snippet(&slug)
    }

    /// Starts background verification (`mode`: `"single" | "cascade" | "all"`).
    pub fn start_snippet_verify(
        &self,
        mode: String,
        slug: Option<String>,
        force: bool,
    ) -> ActionResult {
        self.state.start_snippet_verify(&mode, slug, force)
    }

    /// Returns the current background snippet verification status and reports.
    pub fn snippet_verify_status(&self) -> SnippetVerifyJobResultJs {
        self.state.snippet_verify_status()
    }

    /// Persists Library Checker mirror URL and local repository path in `prefs.json`.
    pub fn set_library_checker_config(
        &self,
        mirror_url: Option<String>,
        local_repo_path: Option<String>,
    ) -> ActionResult {
        self.state
            .set_library_checker_config(mirror_url, local_repo_path)
    }

    /// Expands a workspace snippet and all its transitive local `#include`s into one C++ file.
    pub fn bundle_snippet(&self, slug: String, compact: bool) -> BundleSnippetResultJs {
        self.state.bundle_snippet(&slug, compact)
    }

    /// Expands a local C++ file on disk with optional `-I` include directories.
    pub fn bundle_local_file(
        &self,
        path: String,
        include_dirs: Vec<String>,
        compact: bool,
    ) -> BundleSnippetResultJs {
        self.state.bundle_local_file(&path, include_dirs, compact)
    }

    /// Lists all workspace TRD summaries.
    pub fn list_trds(&self) -> TrdListResultJs {
        self.state.list_trds()
    }

    /// Loads one TRD's detail, preflight issues, and local template schema.
    pub fn load_trd(&self, id: String) -> TrdDetailResultJs {
        self.state.load_trd(&id)
    }

    /// Creates or replaces a TRD's chapters and optional metadata patch.
    pub fn compose_trd(
        &self,
        id: String,
        chapters: Vec<TrdChapterJs>,
        meta_patch: Option<TrdMetaPatchJs>,
    ) -> ActionResult {
        self.state.compose_trd(&id, chapters, meta_patch)
    }

    /// Partially updates `trds/<id>/trd.toml` metadata via `toml_edit`.
    pub fn update_trd_meta(&self, id: String, patch: TrdMetaPatchJs) -> ActionResult {
        self.state.update_trd_meta(&id, patch)
    }

    /// Deletes an unfrozen, unarchived TRD directory.
    pub fn delete_trd(&self, id: String) -> ActionResult {
        self.state.delete_trd(&id)
    }

    /// Archives or unarchives a TRD.
    pub fn set_trd_archived(&self, id: String, archived: bool) -> ActionResult {
        self.state.set_trd_archived(&id, archived)
    }

    /// Checks whether the default exported PDF for `trds/<id>/` exists on disk.
    pub fn trd_export_status(&self, id: String) -> PdfFreshnessJs {
        self.state.trd_export_status(&id)
    }

    /// Computes the diff between a frozen TRD's snapshot and live workspace snippets.
    pub fn diff_trd_for_unfreeze(&self, id: String) -> TrdUnfreezeDiffResultJs {
        self.state.diff_trd_for_unfreeze(&id)
    }

    /// Unfreezes (reopens) a frozen TRD for live editing.
    pub fn unfreeze_trd(&self, id: String) -> ActionResult {
        self.state.unfreeze_trd(&id)
    }

    /// Lists TRD templates (`TemplateKind::Trd`), TRD presets, and loaded font families.
    pub fn list_trd_templates_json(&self) -> String {
        self.state.list_trd_templates_json()
    }

    // ---- Phase 9A: Info Hub ------------------------------------------------------------

    /// Lists configured native and plugin info sources from `<dataDir>/info.db`.
    pub fn info_list_sources(
        &self,
        kind: Option<String>,
        enabled_only: bool,
    ) -> InfoSourcesResultJs {
        self.state.info_list_sources(kind, enabled_only)
    }

    /// Adds a native RSS/Atom/JSON feed source (`feed_url`).
    pub fn info_add_feed_source(
        &self,
        url: String,
        name: Option<String>,
        ttl_seconds: Option<i64>,
    ) -> InfoSourceResultJs {
        self.state
            .info_add_feed_source(&url, name.as_deref(), ttl_seconds)
    }

    /// Adds a native remote HTTPS or local file navigation manifest source (`nav_url`).
    pub fn info_add_nav_source(
        &self,
        url_or_path: String,
        name: Option<String>,
        ttl_seconds: Option<i64>,
    ) -> InfoSourceResultJs {
        self.state
            .info_add_nav_source(&url_or_path, name.as_deref(), ttl_seconds)
    }

    /// Updates a source's display name, TTL, and/or enabled flag.
    pub fn info_update_source(
        &self,
        id: String,
        name: Option<String>,
        ttl_seconds: Option<i64>,
        enabled: Option<bool>,
    ) -> InfoSourceResultJs {
        self.state
            .info_update_source(&id, name.as_deref(), ttl_seconds, enabled)
    }

    /// Updates a dynamic feed source's query-time keyword filter (`exclude_keywords` / `include_keywords`).
    pub fn info_set_source_filter(
        &self,
        id: String,
        exclude_keywords: Vec<String>,
        include_keywords: Vec<String>,
    ) -> InfoSourceResultJs {
        self.state
            .info_set_source_filter(&id, exclude_keywords, include_keywords)
    }

    /// Removes a source from `<dataDir>/info.db`.
    pub fn info_remove_source(&self, id: String) -> ActionResult {
        self.state.info_remove_source(&id)
    }

    /// Syncs one or all info sources (native feeds, nav URLs, declarative feeds, and
    /// enabled/trusted QuickJS plugin sources) with bounded concurrency.
    pub fn info_sync(&self, source_id: Option<String>, force: bool) -> InfoSyncResultsJs {
        self.state.info_sync(source_id.as_deref(), force)
    }

    /// Lists dynamic feed item summaries with optional source, read/star, FTS5 query, and pagination.
    pub fn info_list_items(
        &self,
        source_id: Option<String>,
        unread_only: bool,
        starred_only: bool,
        query: Option<String>,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> InfoItemsResultJs {
        self.state.info_list_items(
            source_id.as_deref(),
            unread_only,
            starred_only,
            query.as_deref(),
            limit,
            offset,
        )
    }

    /// Fetches a single dynamic feed item with its body built for the reader.
    pub fn info_render_item(&self, id: String) -> InfoRenderedItemResultJs {
        self.state.info_render_item(&id)
    }

    /// Marks a single dynamic feed item as read or unread.
    pub fn info_mark_item_read(&self, id: String, is_read: bool) -> ActionResult {
        self.state.info_mark_item_read(&id, is_read)
    }

    /// Marks all dynamic feed items (or all items of one source) as read.
    pub fn info_mark_all_read(&self, source_id: Option<String>) -> InfoMarkAllReadResultJs {
        self.state.info_mark_all_read(source_id.as_deref())
    }

    /// Sets the starred state of a dynamic feed item explicitly.
    pub fn info_set_item_star(&self, id: String, is_starred: bool) -> ActionResult {
        self.state.info_set_item_star(&id, is_starred)
    }

    /// Lists aggregated navigation categories, entries, and pinned items.
    pub fn info_list_nav(
        &self,
        category: Option<String>,
        query: Option<String>,
        pinned_only: bool,
    ) -> InfoNavListResultJs {
        self.state
            .info_list_nav(category.as_deref(), query.as_deref(), pinned_only)
    }

    /// Cached site icons (no network); see [`State::info_icons_cached`].
    pub fn info_icons_cached(&self, keys: Vec<String>) -> InfoIconsResultJs {
        self.state.info_icons_cached(&keys)
    }

    /// Adds a personal custom navigation link or directory item.
    pub fn info_add_custom_nav(&self, input: CustomNavInputJs) -> CustomNavEntryResultJs {
        self.state.info_add_custom_nav(&input)
    }

    /// Updates a personal custom navigation link or directory item (`null` clears optional
    /// nullable fields `url`/`copyValue`/`copyLabel`/`meta`/`note`/`detail`).
    pub fn info_update_custom_nav(
        &self,
        id: String,
        patch: CustomNavPatchJs,
    ) -> CustomNavEntryResultJs {
        self.state.info_update_custom_nav(&id, &patch)
    }

    /// Removes a personal custom navigation link.
    pub fn info_remove_custom_nav(&self, id: String) -> ActionResult {
        self.state.info_remove_custom_nav(&id)
    }

    /// Pins a navigation entry (from any source or custom link).
    pub fn info_pin_nav(&self, entry_id: String) -> ActionResult {
        self.state.info_pin_nav(&entry_id)
    }

    /// Unpins a navigation entry.
    pub fn info_unpin_nav(&self, entry_id: String) -> ActionResult {
        self.state.info_unpin_nav(&entry_id)
    }

    /// Imports RSS/Atom feed sources from OPML 2.0 XML text.
    pub fn info_import_opml(&self, opml_content: String) -> InfoOpmlImportResultJs {
        self.state.info_import_opml(&opml_content)
    }

    /// Exports native `feed_url` sources to OPML 2.0 XML text.
    pub fn info_export_opml(&self, title: Option<String>) -> InfoOpmlExportResultJs {
        self.state.info_export_opml(title.as_deref())
    }

    // ---- Phase 9B: Boards & Local VP ---------------------------------------------------

    /// Adds a native remote board source (`xcpcio` | `clics` | `srk`; auto-detected when `kind` is `None`).
    pub fn info_add_board_source(
        &self,
        url: String,
        kind: Option<String>,
        name: Option<String>,
        ttl_seconds: Option<i64>,
    ) -> InfoSourceResultJs {
        self.state
            .info_add_board_source(&url, kind.as_deref(), name.as_deref(), ttl_seconds)
    }

    /// Imports a local board file (`.srk.json`, `.zip`) or directory (XCPCIO / CLICS).
    pub fn info_import_local_board(&self, path: String) -> BoardContestSummaryResultJs {
        self.state.info_import_local_board(&path)
    }

    /// Clears all cached board contest payloads without touching VP session history.
    pub fn info_clear_board_cache(&self) -> BoardCacheClearResultJs {
        self.state.info_clear_board_cache()
    }

    /// Lists indexed board contests with optional source, keyword, year, top-level group, and cache filters.
    #[allow(clippy::too_many_arguments)]
    pub fn info_list_boards(
        &self,
        source_id: Option<String>,
        query: Option<String>,
        year: Option<i32>,
        group: Option<String>,
        cached_only: bool,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> BoardContestsResultJs {
        self.state.info_list_boards(
            source_id.as_deref(),
            query.as_deref(),
            year,
            group.as_deref(),
            cached_only,
            limit,
            offset,
        )
    }

    /// Lists indexed board contests pre-paired with warmups and grouped into canonical taxonomy tabs.
    #[allow(clippy::too_many_arguments)]
    pub fn info_list_board_directory(
        &self,
        source_id: Option<String>,
        query: Option<String>,
        year: Option<i32>,
        group: Option<String>,
        cached_only: bool,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> BoardDirectoryResultJs {
        self.state.info_list_board_directory(
            source_id.as_deref(),
            query.as_deref(),
            year,
            group.as_deref(),
            cached_only,
            limit,
            offset,
        )
    }

    /// Recomputes standings for a contest, lazily fetching contest data on demand if uncached.
    #[allow(clippy::too_many_arguments)]
    pub fn info_get_board_standings(
        &self,
        contest_id: String,
        cutoff_seconds: Option<u64>,
        apply_freeze: bool,
        rule_set: Option<String>,
        group_filter: Option<String>,
        team_query: Option<String>,
        org_query: Option<String>,
    ) -> BoardStandingsResultJs {
        self.state.info_get_board_standings(
            &contest_id,
            cutoff_seconds,
            apply_freeze,
            rule_set.as_deref(),
            group_filter.as_deref(),
            team_query.as_deref(),
            org_query.as_deref(),
        )
    }

    /// Returns a single team's chronological submission timeline for a contest.
    pub fn info_get_board_team_timeline(
        &self,
        contest_id: String,
        team_id: String,
        cutoff_seconds: Option<u64>,
        apply_freeze: bool,
    ) -> BoardTeamTimelineResultJs {
        self.state
            .info_get_board_team_timeline(&contest_id, &team_id, cutoff_seconds, apply_freeze)
    }

    /// Starts a new local Virtual Participation (VP) session.
    pub fn info_start_vp(&self, input: VpStartInputJs) -> VpSessionResultJs {
        self.state.info_start_vp(&input)
    }

    /// Fetches a single VP session by ID.
    pub fn info_get_vp_session(&self, session_id: String) -> VpSessionResultJs {
        self.state.info_get_vp_session(&session_id)
    }

    /// Lists persisted VP sessions, optionally filtered by `contest_id` and `limit`.
    pub fn info_list_vp_sessions(
        &self,
        contest_id: Option<String>,
        limit: Option<u32>,
    ) -> VpSessionsResultJs {
        self.state
            .info_list_vp_sessions(contest_id.as_deref(), limit)
    }

    /// Lists all recorded runs (manual + OJ-synced) for a VP session.
    pub fn info_list_vp_runs(&self, session_id: String) -> VpRunsResultJs {
        self.state.info_list_vp_runs(&session_id)
    }

    /// Updates a VP session's accumulated elapsed timer in seconds.
    pub fn info_update_vp_elapsed(
        &self,
        session_id: String,
        elapsed_seconds: u64,
    ) -> VpSessionResultJs {
        self.state
            .info_update_vp_elapsed(&session_id, elapsed_seconds)
    }

    /// Updates a VP session's settings (`apply_freeze`, `rule_set`, `team_name`).
    pub fn info_update_vp_settings(
        &self,
        session_id: String,
        patch: VpSettingsPatchJs,
    ) -> VpSessionResultJs {
        self.state.info_update_vp_settings(&session_id, &patch)
    }

    /// Adds a manual (or custom) submission run to a VP session.
    pub fn info_add_vp_run(&self, session_id: String, input: VpAddRunInputJs) -> VpRunResultJs {
        self.state.info_add_vp_run(&session_id, &input)
    }

    /// Updates an existing VP run.
    pub fn info_update_vp_run(&self, run_id: String, patch: VpUpdateRunPatchJs) -> VpRunResultJs {
        self.state.info_update_vp_run(&run_id, &patch)
    }

    /// Deletes a VP run by ID (scoped to `session_id` when non-empty).
    pub fn info_delete_vp_run(&self, session_id: String, run_id: String) -> ActionResult {
        self.state.info_delete_vp_run(&session_id, &run_id)
    }

    /// Recomputes live (or finished) standings for a VP session with the virtual team injected.
    pub fn info_compute_vp_standings(
        &self,
        session_id: String,
        group_filter: Option<String>,
        team_query: Option<String>,
        org_query: Option<String>,
    ) -> BoardStandingsResultJs {
        self.state.info_compute_vp_standings(
            &session_id,
            group_filter.as_deref(),
            team_query.as_deref(),
            org_query.as_deref(),
        )
    }

    /// Finishes a VP session, locking final rank/medal/solved/penalty and returning upsolve recommendations.
    pub fn info_finish_vp(
        &self,
        session_id: String,
        elapsed_seconds: Option<u64>,
    ) -> VpFinishSummaryResultJs {
        self.state.info_finish_vp(&session_id, elapsed_seconds)
    }

    /// Deletes a VP session and its runs.
    pub fn info_delete_vp_session(&self, session_id: String) -> ActionResult {
        self.state.info_delete_vp_session(&session_id)
    }

    // ---- Phase 9C: Offline Algorithm Wiki & Knowledge Packs ----------------------------

    /// Lists all mounted local directories, imported `.kpack.tar.zst` archives, and plugin wiki packs.
    pub fn info_wiki_list_packs(&self) -> WikiPacksResultJs {
        self.state.info_wiki_list_packs()
    }

    /// Mounts a local Markdown / MkDocs / Git checkout directory directly (zero-copy) and syncs it.
    pub fn info_wiki_mount_local(
        &self,
        path: String,
        name: Option<String>,
    ) -> WikiPackActionResultJs {
        self.state.info_wiki_mount_local(&path, name.as_deref())
    }

    /// Points a mounted wiki pack at its folder's new location and syncs it (keeps notes).
    pub fn info_wiki_relocate_pack(&self, pack_id: String, path: String) -> WikiPackActionResultJs {
        self.state.info_wiki_relocate_pack(&pack_id, &path)
    }

    /// Progress of the wiki sync running now: `{ active, done, total }`.
    pub fn info_wiki_progress(&self) -> WikiProgressJs {
        self.state.info_wiki_progress()
    }

    /// Removes a mounted or imported wiki pack (preserving user notes as `orphaned`).
    pub fn info_wiki_remove_pack(&self, pack_id: String) -> ActionResult {
        self.state.info_wiki_remove_pack(&pack_id)
    }

    /// Incrementally syncs one wiki pack (or all packs when `pack_id` is `None`).
    pub fn info_wiki_sync(&self, pack_id: Option<String>) -> WikiSyncResultJs {
        self.state.info_wiki_sync(pack_id.as_deref())
    }

    /// Returns the navigation tree for a mounted / installed wiki pack.
    pub fn info_wiki_get_nav(&self, pack_id: String) -> WikiNavResultJs {
        self.state.info_wiki_get_nav(&pack_id)
    }

    /// Returns a full rendered wiki document for the desktop reader.
    pub fn info_wiki_get_doc(&self, doc_uid: String) -> WikiDocResultJs {
        self.state.info_wiki_get_doc(&doc_uid)
    }

    /// Resolves a `xcpc-wiki://<pack_id>/<rel_path>` target to its `doc_uid`.
    pub fn info_wiki_resolve_path(
        &self,
        pack_id: String,
        rel_path: String,
    ) -> WikiResolvePathResultJs {
        self.state.info_wiki_resolve_path(&pack_id, &rel_path)
    }

    /// Safely reads a local image/asset inside a mounted wiki pack.
    pub fn info_wiki_read_asset(&self, pack_id: String, rel_path: String) -> WikiAssetResultJs {
        self.state.info_wiki_read_asset(&pack_id, &rel_path)
    }

    /// Runs 3-layer hybrid Chinese FTS5 search across mounted wiki packs and notes.
    pub fn info_wiki_search(
        &self,
        query: String,
        pack_id: Option<String>,
        skill_node_id: Option<String>,
        limit: Option<usize>,
    ) -> WikiSearchResultJs {
        self.state
            .info_wiki_search(&query, pack_id.as_deref(), skill_node_id.as_deref(), limit)
    }

    /// Resolves a skill node to its linked wiki docs, workspace proficiency, and snippets.
    pub fn info_wiki_resolve_skill(&self, skill_node_id: String) -> WikiSkillResolutionResultJs {
        self.state.info_wiki_resolve_skill(&skill_node_id)
    }

    /// Lists skill links for a wiki document, enriched with workspace proficiency when open.
    pub fn info_wiki_get_skill_links_for_doc(&self, doc_uid: String) -> WikiSkillLinksResultJs {
        self.state.info_wiki_get_skill_links_for_doc(&doc_uid)
    }

    /// Manually links a skill node ID to a wiki document (`origin = "user"`).
    pub fn info_wiki_link_skill(
        &self,
        skill_node_id: String,
        doc_uid: String,
        anchor_hint: Option<String>,
        link_kind: Option<String>,
    ) -> WikiSkillLinkResultJs {
        self.state.info_wiki_link_skill(
            &skill_node_id,
            &doc_uid,
            anchor_hint.as_deref(),
            link_kind.as_deref(),
        )
    }

    /// Removes a user-created skill-to-wiki link (`origin = "user"`).
    pub fn info_wiki_unlink_skill(
        &self,
        skill_node_id: String,
        doc_uid: String,
    ) -> WikiUnlinkSkillResultJs {
        self.state.info_wiki_unlink_skill(&skill_node_id, &doc_uid)
    }

    /// Makes `ws` the active workspace: cancels in-flight renders, swaps watcher outside
    /// the mutex, refreshes the index, and returns the new [`WorkspaceInfo`].
    pub fn switch(&self, ws: Workspace) -> WorkspaceInfo {
        let token = self.state.begin_workspace_transition();
        Self::switch_with_token(&self.state, &self.generation, ws, token)
    }

    /// Probes whether `dir` belongs to an existing XCPC workspace (`workspace.toml`).
    pub fn probe_workspace_folder(dir: &Path) -> PickedFolder {
        let path = dir.display().to_string();
        match Workspace::discover(dir, false) {
            Ok(ws) => PickedFolder {
                cancelled: false,
                path,
                workspace_root: Some(ws.root().display().to_string()),
                is_workspace: true,
                error: None,
            },
            Err(_) => PickedFolder {
                cancelled: false,
                path,
                workspace_root: None,
                is_workspace: false,
                error: None,
            },
        }
    }

    /// Discovers the workspace containing `dir` and switches to it under `token`, or returns
    /// an error preserving the current workspace state when `dir` is not inside a workspace.
    pub fn discover_and_switch_workspace_with_token(
        state: &State,
        generation: &AtomicU64,
        dir: &Path,
        token: u64,
    ) -> WorkspaceInfo {
        match Workspace::discover(dir, false) {
            Ok(ws) => Self::switch_with_token(state, generation, ws, token),
            Err(_) => WorkspaceInfo {
                error: Some(format!(
                    "{} 不在工作区里（没有 workspace.toml）",
                    dir.display()
                )),
                ..state.info()
            },
        }
    }

    /// Token-guarded variant of [`Self::switch`] for worker-thread offloading.
    pub fn switch_with_token(
        state: &State,
        generation: &AtomicU64,
        ws: Workspace,
        token: u64,
    ) -> WorkspaceInfo {
        if state.is_workspace_transition_current(token) {
            generation.fetch_add(1, Ordering::AcqRel);
        }
        let old_watcher = state.install_workspace_with_token(ws, token);
        drop(old_watcher);
        state.info()
    }
}

fn parse_example_language(raw: Option<&str>) -> xcpc_domain::Language {
    match raw.map(str::trim) {
        Some(s) if s.to_ascii_lowercase().starts_with("en") => xcpc_domain::Language::English,
        _ => xcpc_domain::Language::Chinese,
    }
}

const UI_FONT_STEMS: &[&str] = &[
    "JetBrainsMono-Regular",
    "JetBrainsMono-Medium",
    "JetBrainsMono-Bold",
    "JetBrainsMono-Italic",
    "JetBrainsMono-BoldItalic",
];

pub fn load_ui_fonts_from(dirs: &[PathBuf]) -> Vec<Vec<u8>> {
    let mut found_ttf: Vec<Option<PathBuf>> = vec![None; UI_FONT_STEMS.len()];
    let mut found_otf: Vec<Option<PathBuf>> = vec![None; UI_FONT_STEMS.len()];
    let mut fallback: Vec<PathBuf> = Vec::new();

    for dir in dirs {
        scan_ui_fonts_dir(dir, 0, &mut found_ttf, &mut found_otf, &mut fallback);
    }

    let mut chosen: Vec<PathBuf> = Vec::new();
    for (ttf, otf) in found_ttf.iter_mut().zip(&mut found_otf) {
        if let Some(p) = ttf.take().or_else(|| otf.take()) {
            chosen.push(p);
        }
    }
    if chosen.is_empty() {
        fallback.sort();
        fallback.dedup();
        chosen = fallback;
    }

    chosen
        .into_iter()
        .filter_map(|p| std::fs::read(p).ok())
        .filter(|b| !b.is_empty())
        .collect()
}

/// Builds `@font-face` CSS rules embedding bundled Inter and JetBrains Mono WOFF2 fonts
/// found under `dirs` as `data:font/woff2;base64,...` URIs.
pub fn load_webview_font_css(dirs: &[PathBuf]) -> String {
    use base64::Engine as _;

    let read_font = |name: &str| -> Option<String> {
        dirs.iter()
            .map(|dir| dir.join(name))
            .find_map(|p| std::fs::read(p).ok())
            .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes))
    };
    let mut rules = Vec::new();
    if let Some(inter) = read_font("InterVariable.woff2") {
        rules.push(format!(
            "@font-face{{font-family:'Inter';font-style:normal;font-weight:100 900;font-display:swap;src:url('data:font/woff2;base64,{inter}') format('woff2');}}"
        ));
    }
    if let Some(mono_reg) = read_font("JetBrainsMono-Regular.woff2") {
        rules.push(format!(
            "@font-face{{font-family:'JetBrains Mono';font-style:normal;font-weight:400;font-display:swap;src:url('data:font/woff2;base64,{mono_reg}') format('woff2');}}"
        ));
    }
    if let Some(mono_sb) = read_font("JetBrainsMono-SemiBold.woff2") {
        rules.push(format!(
            "@font-face{{font-family:'JetBrains Mono';font-style:normal;font-weight:600;font-display:swap;src:url('data:font/woff2;base64,{mono_sb}') format('woff2');}}"
        ));
    }
    rules.join("\n")
}

fn scan_ui_fonts_dir(
    dir: &Path,
    depth: usize,
    found_ttf: &mut [Option<PathBuf>],
    found_otf: &mut [Option<PathBuf>],
    fallback: &mut Vec<PathBuf>,
) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            scan_ui_fonts_dir(&path, depth + 1, found_ttf, found_otf, fallback);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let is_ttf = ext.eq_ignore_ascii_case("ttf");
        let is_otf = ext.eq_ignore_ascii_case("otf");
        if !is_ttf && !is_otf {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(idx) = UI_FONT_STEMS
            .iter()
            .position(|target| stem.eq_ignore_ascii_case(target))
        {
            let slot = if is_ttf {
                &mut found_ttf[idx]
            } else {
                &mut found_otf[idx]
            };
            if slot.is_none() {
                *slot = Some(path);
            }
        } else if stem.starts_with("JetBrainsMono") && !stem.starts_with("JetBrainsMonoNL") {
            fallback.push(path);
        }
    }
}

/// Candidate app-bundled font directories relative to the executable's parent directory.
/// Includes `<exe_dir>/fonts` on all platforms, plus `../Resources/fonts` when running
/// from inside a macOS `.app/Contents/MacOS` bundle.
fn app_font_dirs(exe_dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![exe_dir.join("fonts")];
    if exe_dir.file_name().and_then(|n| n.to_str()) == Some("MacOS")
        && let Some(contents) = exe_dir.parent()
        && contents.file_name().and_then(|n| n.to_str()) == Some("Contents")
    {
        out.push(contents.join("Resources").join("fonts"));
    }
    out
}

#[cfg(target_os = "macos")]
fn macos_user_locale() -> Option<String> {
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_macos_apple_languages(&stdout)
}

/// Parses the first preferred language from `defaults read -g AppleLanguages` output,
/// e.g. `(\n    "zh-Hans-CN",\n    "en-US"\n)`.
pub fn parse_macos_apple_languages(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let trimmed = line.trim().trim_end_matches(',');
        if trimmed.is_empty() || trimmed == "(" || trimmed == ")" {
            continue;
        }
        let cleaned = trimmed.trim_matches('"').trim();
        if !cleaned.is_empty() {
            return Some(cleaned.to_owned());
        }
    }
    None
}

#[cfg(windows)]
fn windows_user_locale() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    // SAFETY: `buf` is a valid writable buffer of `buf.len()` UTF-16 code units.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len > 1 {
        let slice = &buf[..(len as usize - 1)];
        let s = String::from_utf16_lossy(slice);
        if !s.trim().is_empty() {
            return Some(s);
        }
    }
    None
}

pub fn detect_system_locale() -> &'static str {
    #[cfg(windows)]
    if let Some(raw) = windows_user_locale() {
        return normalize_system_locale(&raw);
    }

    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(val) = std::env::var(var)
            && !val.trim().is_empty()
        {
            return normalize_system_locale(&val);
        }
    }

    // macOS `.app` bundles launched from Finder/Dock do not inherit shell `LANG`/`LC_ALL`.
    #[cfg(target_os = "macos")]
    if let Some(raw) = macos_user_locale() {
        return normalize_system_locale(&raw);
    }

    "en"
}

pub fn normalize_system_locale(raw: &str) -> &'static str {
    let Some(first) = raw.split(':').map(str::trim).find(|s| !s.is_empty()) else {
        return "en";
    };
    let no_mod = first.split('@').next().unwrap_or(first);
    let no_enc = no_mod.split('.').next().unwrap_or(no_mod);
    let norm = no_enc.trim().replace('_', "-").to_ascii_lowercase();
    if norm.starts_with("zh") {
        "zh-CN"
    } else {
        "en"
    }
}

/// Classifies `dir` for the unified "Open Folder" entry point (D6):
/// - `"workspace"` if `dir` contains `workspace.toml` (or lies inside an existing workspace),
/// - `"empty"` if `dir` does not exist or has zero directory entries,
/// - `"non_empty"` if `dir` has existing files/subdirectories and is not a workspace.
pub fn classify_workspace_folder(dir: &Path) -> &'static str {
    if dir.join("workspace.toml").is_file() || Workspace::discover(dir, false).is_ok() {
        return "workspace";
    }
    if !dir.exists() {
        return "empty";
    }
    match std::fs::read_dir(dir) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                "non_empty"
            } else {
                "empty"
            }
        }
        Err(_) => "non_empty",
    }
}

/// Opens a URL or local file path with the platform's native desktop shell without invoking
/// `cmd.exe` on Windows (preventing shell metacharacter injection on `&`, `|`, `^`, etc.).
pub fn open_shell_target(target: &std::ffi::OsStr) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
    #[cfg(target_os = "windows")]
    {
        shell_execute_open(target)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(target)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

/// Opens a local file path in the user's default desktop application after stripping any
/// Windows `\\?\` verbatim prefix.
pub fn open_path_in_default_app(path: &Path) -> Result<(), String> {
    let clean = xcpc_storage::strip_verbatim_prefix(path);
    open_shell_target(clean.as_os_str())
}

#[cfg(target_os = "windows")]
fn shell_execute_open(target: &std::ffi::OsStr) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let mut wide: Vec<u16> = target.encode_wide().collect();
    if wide.contains(&0) {
        return Err("target contains interior NUL byte".to_owned());
    }
    wide.push(0);
    let verb: [u16; 5] = [b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];
    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = ret as isize;
    if code <= 32 {
        return Err(format!("ShellExecuteW failed with code {code}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod folder_inspect_tests {
    use super::{AppController, classify_workspace_folder};

    #[test]
    fn classify_workspace_folder_distinguishes_workspace_empty_and_non_empty() {
        let base = std::env::temp_dir().join(format!(
            "xcpc-folder-inspect-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&base).unwrap();

        // 1. Empty directory → "empty"
        let empty_dir = base.join("empty");
        std::fs::create_dir_all(&empty_dir).unwrap();
        assert_eq!(classify_workspace_folder(&empty_dir), "empty");

        // 2. Non-existent directory → "empty"
        let missing_dir = base.join("does-not-exist");
        assert_eq!(classify_workspace_folder(&missing_dir), "empty");

        // 3. Non-empty non-workspace directory → "non_empty"
        let non_empty_dir = base.join("other-files");
        std::fs::create_dir_all(&non_empty_dir).unwrap();
        std::fs::write(non_empty_dir.join("notes.txt"), "hello").unwrap();
        assert_eq!(classify_workspace_folder(&non_empty_dir), "non_empty");

        // 4. Existing workspace (and nested child inside it) → "workspace"
        let ws_dir = base.join("my-ws");
        std::fs::create_dir_all(&ws_dir).unwrap();
        xcpc_storage::init_workspace_with_template(&ws_dir, None).unwrap();
        assert_eq!(classify_workspace_folder(&ws_dir), "workspace");
        let nested = ws_dir.join("problems");
        assert_eq!(classify_workspace_folder(&nested), "workspace");

        // 5. AppController::inspect_folder delegates cleanly
        let app = AppController::new(None);
        assert_eq!(app.inspect_folder(&empty_dir.to_string_lossy()), "empty");
        assert_eq!(
            app.inspect_folder(&non_empty_dir.to_string_lossy()),
            "non_empty"
        );
        assert_eq!(app.inspect_folder(&ws_dir.to_string_lossy()), "workspace");

        let _ = std::fs::remove_dir_all(&base);
    }
}
