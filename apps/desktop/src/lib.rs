//! The desktop shell's Rust side: what `App.tsx` imports from `xcpc-workstation/native`.
//! Their TypeScript declarations are generated into `.nsh/types/xcpc-workstation/native.d.ts`.
//!
//! Only thin NSH glue lives here (`#[native_module]`, `#[class] Preview`, async `blocking`
//! dispatch, native file dialogs, JS DTO mappings, `PageImage`, and Linux chrome). All
//! pure-Rust business logic, state machines, and unit tests live in `crates/xcpc-app`.

mod bridge;
mod gpu_preview;
mod linux_chrome;
mod linux_webview;
mod page_image;
mod types;

use std::path::Path;

use nsh_base as _;
use nsh_core::element::JsError;
use nsh_core::prelude::*;
use nsh_gpu::GpuRegistry;

pub use crate::page_image::{PageImage, PageImageProps};
pub use crate::types::{CliStatusJs, WebviewSandboxStatusJs};
pub use xcpc_app::{
    AboutInfoJs, AchievementStateJs, AchievementSummaryJs, AchievementTierUnlockJs, ActionResult,
    AddedTestResultJs, AdoptSolutionResultJs, AggregatedRepoPluginJs, AiActiveViewContextJs,
    AiBlobRefJs, AiCompactSessionRequestJs, AiCompactSessionResultJs, AiConfigJs,
    AiConnectionTestResponseJs, AiConnectionTestResultJs, AiDeleteSessionResultJs,
    AiDesktopEventJs, AiFetchModelsResultJs, AiFetchedModelJs, AiFileListResultJs,
    AiIncomingImageJs, AiLoadedSessionPayloadJs, AiLoadedSessionResultJs, AiModelConfigJs,
    AiPickImageResultJs, AiProbeRequestJs, AiProviderConfigJs, AiProviderCredentialStatusJs,
    AiProviderPresetJs, AiSessionEventJs, AiSessionListResultJs, AiSessionRecordJs,
    AiSessionSummaryJs, AiSessionSummaryResultJs, AiSetApiKeyResponseJs, AiSetApiKeyResultJs,
    AiSettingsResultJs, AiSettingsSnapshotJs, AiSkillListResultJs, AiSkillSummaryJs,
    AiStartTurnRequestJs, AiStartTurnResultJs, AiStoredToolCallJs, AppPrefsJs, AssetReferenceJs,
    AuditPolicyResultJs, AuditRiskFlagJs, BatchDeleteItemJs, BatchDeleteResultJs,
    BatchExportRequestJs, BatchItemResultJs, BatchMutationResultJs, BatchStartResultJs,
    BatchTaskEventJs, BatchTaskItemJs, BatchTaskSnapshotJs, BenchDetailJs, BenchDetailResultJs,
    BenchSampleJs, BenchSiblingJs, BenchSourceJs, BindContestReportJs, BindContestResultJs,
    BindProblemResultJs, BoardCacheClearResultJs, BoardContestSummaryResultJs,
    BoardContestsResultJs, BoardDirectoryResultJs, BoardListEntryJs, BoardSectionJs,
    BoardStandingsResultJs, BoardTeamTimelineResultJs, BoardTypeTabJs, BoundProblemJs,
    BoundSheetSectionRefJs, BundleResultJs, BundleSnippetResultJs, CleanUnusedAssetsResultJs,
    CodeHashBlockJs, ColdStartSnapshotJs, CommandSpecJs, CompanionEventJs, CompanionPortStatusJs,
    CompanionProblemJs, CompanionStatusJs, CompileDefaultsJs, CompileDefaultsResultJs,
    CompileDiagnosticJs, CompileFailureJs, ConfigFileIssueJs, ContestAuditReportJs,
    ContestAuditResultJs, ContestAuditSummaryJs, ContestBindingJs, ContestBindingProblemJs,
    ContestBindingViewJs, ContestCalendarItemJs, ContestDetailJs, ContestItemDetailJs,
    ContestMetaPatchJs, ContestProblemRefJs, ContestStatsJs, CorePlatformDisplayInfoJs,
    CreateProblemFromUrlResultJs, CreateWorkspaceSheetRequestJs, CustomNavEntryResultJs,
    CustomNavInputJs, CustomNavPatchJs, DerivedContestJs, DetectedCompilerJs, DialogLabelsJs,
    DifficultyDistributionJs, DifficultySpecJs, DifficultyTierSpecJs, EditorFileReportJs,
    EditorSetupReportJs, EditorSetupResultJs, EjectPluginTemplateResultJs, EnvCheckItemJs,
    EnvDoctorReportJs, EnvDoctorResultJs, ExportBookStatusJs, ExportOjResultJs,
    ExportPluginResultJs, ExporterSpecJs, ExternalContestReportJs, ExternalContestReportResultJs,
    ExternalFirstFailureJs, ExternalProblemReportJs, ExternalProblemReportResultJs,
    ExternalSubmissionResultJs, FeedRenderDocJs, FreezeResultJs, FreezeTrdResultJs, FuzzyHitJs,
    GroupSummaryJs, HeatmapCellJs, ImportContestUpsolveDataJs, ImportContestUpsolveResultJs,
    ImporterSpecJs, InfoIconsResultJs, InfoItemsResultJs, InfoMarkAllReadResultJs,
    InfoNavListResultJs, InfoOpmlImportResultJs, InfoRenderedItemResultJs, InfoSourceResultJs,
    InfoSourcesResultJs, InfoSyncResultsJs, InstallPluginResultJs, JsonReportResultJs, LimitsJs,
    LocalPracticeEntryJs, LocalPracticeListJs, LocalPracticeListResultJs, LocalizedTextJs,
    ManualLogRequestJs, ManualLogResultJs, MarkdownSpanJs, MatchedProblemRefJs,
    MatchedSnippetRefJs, NewlyUnlockedAchievementJs, NextLevelGapJs, NormalizeDirtyResultJs,
    NoteAssetImportResultJs, NoteLinkCandidateGroupJs, NoteLinkCandidateJs,
    NoteLinkCandidatesResultJs, NoteLinkCountsResultJs, NoteLinkLabelJs, NoteLinksJs,
    NoteMutationResultJs, NoteTagCountJs, NoteViewJs, NoteWriteRequestJs, NotesListPayloadJs,
    NotesListRequestJs, NotesListResultJs, OfficialRepoMirrorConfigJs, OfficialRepoMirrorResultJs,
    OjMetaSpecJs, OjPlatformMetadataJs, OjPlatformsMetadataResultJs, OjWebLoginSpecJs,
    OverridePatchJs, PackageBuildStatusJs, PackageCreateResultJs, PackageFileContentJs,
    PackageInitResultJs, PackageInspectionResultJs, PackageWarningJs, PchBuildActionResultJs,
    PchBuildResultJs, PchCleanActionResultJs, PchCleanResultJs, PchMetaJs, PdfFreshnessJs,
    PickedFolder, PickedPathsJs, PlatformAccountMetricJs, PlatformDisplayTableResultJs,
    PlatformRatingSeriesJs, PlatformSyncReportJs, PluginCommandsListResultJs,
    PluginCredentialFieldJs, PluginExportersListResultJs, PluginImportersListResultJs,
    PluginKvResultJs, PluginPickFileResultJs, PluginPickFilesResultJs, PluginPickedFileJs,
    PluginRenderPngResultJs, PluginRepoCatalogJs, PluginRepoConfigJs, PluginSummaryJs,
    PluginToolGroupJs, PluginToolsListResultJs, PluginUiHtmlJs, PluginWatchEventJs,
    PluginWorkspaceResultJs, PluginsOverviewJs, PolygonImportResultJs, PracticeBoardProblemJs,
    PracticeBundleDataJs, PracticeBundleResultJs, PracticeCaseResultJs, PracticeConfigJs,
    PracticeContestGroupJs, PracticeCounterexampleJs, PracticeCustomGroupJs, PracticeDiffLineJs,
    PracticeGroupsEditJs, PracticeGroupsResultJs, PracticeLogItemJs, PracticeMarkResultJs,
    PracticeMetaJs, PracticeMetaPatchJs, PracticeMetaResultJs, PracticeNewDataJs,
    PracticeNewResultJs, PracticeOpenEditorResultJs, PracticeOpenRequestJs,
    PracticePathPreviewEntryJs, PracticePathPreviewReportJs, PracticePathPreviewRequestJs,
    PracticePathPreviewResultJs, PracticeRunReportJs, PracticeRunResultJs,
    PracticeSettingsResultJs, PracticeSettingsViewJs, PracticeSourceFilePreviewJs,
    PracticeSourcePreviewJs, PracticeSourcePreviewResultJs, PracticeStressOptionsJs,
    PracticeStressReportJs, PracticeStressResultJs, PracticeViewJs, PracticeVpGroupJs,
    PreviewDiagnostic, PreviewLayer, PreviewPage, PreviewRequest, PreviewResult, PreviewStart,
    PreviewView, PrintedSnippetCodeJs, ProblemAssetJs, ProblemAuditRowJs, ProblemDetailJs,
    ProblemMetaPatchJs, ProblemSearchQuery, ProblemSheetItemInputJs, ProblemSheetItemStateJs,
    ProblemSheetSectionInputJs, ProblemSheetSectionStateJs, ProblemSheetStateJs, ProblemSourceJs,
    ProblemSummaryJs, ProgressionPresetOptionJs, RatingPointJs, RatingSpecJs, RatingTierSpecJs,
    RecentContestProblemJs, RecentOfficialContestJs, RecentOfficialContestsResultJs,
    RecommendedProblemJs, RegisteredExporterJs, RegisteredImporterJs, RegisteredPluginCommandJs,
    RenderBlockJs, RenderCellJs, RenderDocResultJs, RenderFootnoteJs, RenderInlineJs,
    RenderListItemJs, RepoCatalogResultJs, RepoFetchErrorJs, RepoPluginEntryJs,
    RepoPluginPermissionJs, ResolvedProblemUrlJs, SamplePairJs, SanitizerFindingJs,
    SanitizerReportJs, SanitizerReportResultJs, SanitizerTargetResultJs, SavePackageFileResultJs,
    SaveReportResultJs, SaveResult, SheetAttributionJs, SkillDomainStateJs, SkillNodeStateJs,
    SkillTreeSummaryJs, SnippetDetailJs, SnippetDetailPayloadJs, SnippetDetailResultJs,
    SnippetListPayloadJs, SnippetListResultJs, SnippetMetaJs, SnippetMetaPatchJs,
    SnippetReverseRefsJs, SnippetSummaryItemJs, SnippetTextFileJs, SnippetVerifyCaseResultJs,
    SnippetVerifyJobResultJs, SnippetVerifyJobStateJs, SnippetVerifyReportJs, SnippetVerifySpecJs,
    SubmissionViewRowJs, SubmissionsPageJs, SyncReportJs, TagCountJs, TagStatJs, TestCasePreviewJs,
    ThemeColorEntryJs, ThemeOverridesJs, ToggleSheetItemAcRequestJs, ToolInputDefaultJs,
    ToolInputSpecJs, ToolSpecJs, ToolchainStatusJs, TraceExportResultJs, TraceStatusJs,
    TrainingContestBindingResultJs, TrainingContestsResultJs, TrainingDashboardJs,
    TrainingDashboardResultJs, TrainingKpiJs, TrainingPracticeResultJs, TrainingProblemSourceJs,
    TrainingProgressionJs, TrainingProgressionResultJs, TrainingSubmissionsQueryJs,
    TrainingSubmissionsResultJs, TrdChapterJs, TrdDetailJs, TrdDetailPayloadJs, TrdDetailResultJs,
    TrdFreezePayloadJs, TrdListResultJs, TrdMetaJs, TrdMetaPatchJs, TrdPreflightIssueJs,
    TrdSummaryItemJs, TrdUnfreezeDiffJs, TrdUnfreezeDiffResultJs, TrdUnfreezeSnippetDiffJs,
    UnfreezeDiffResultJs, UnfreezeProblemDiffJs, UnmatchedExternalFileJs, VerifyPluginResultJs,
    VpAddRunInputJs, VpFinishSummaryResultJs, VpRunResultJs, VpRunsResultJs, VpSessionResultJs,
    VpSessionsResultJs, VpSettingsPatchJs, VpStartInputJs, VpUpdateRunPatchJs, WatchEventJs,
    WebFetchRequestJs, WikiAssetResultJs, WikiDocResultJs, WikiNavResultJs, WikiPackActionResultJs,
    WikiPacksResultJs, WikiProgressJs, WikiResolvePathResultJs, WikiSearchResultJs,
    WikiSkillLinkResultJs, WikiSkillLinksResultJs, WikiSkillResolutionResultJs, WikiSyncResultJs,
    WikiUnlinkSkillResultJs, WorkspaceAssetJs, WorkspaceAssetResultJs, WorkspaceBacklogItemJs,
    WorkspaceContest, WorkspaceExtensionPluginJs, WorkspaceExtensionRepoJs, WorkspaceFacets,
    WorkspaceFile, WorkspaceInfo, WorkspaceItem, WorkspaceMissingExtensionsJs,
    WorkspaceMissingExtensionsResultJs, WorkspaceProblem, WorkspaceProfileResultJs,
    WorkspaceProfileStatusJs,
};

/// The crate's UI set (`nsh.json` `"rust"`).
#[native_module("xcpc-workstation/native")]
fn native(registry: &mut Registry) {
    registry.class::<Preview>();
    registry.register::<PageImage>();
    registry.gpu_renderer("xcpc/preview", gpu_preview::PreviewGpuRenderer::new);
}

/// Thin NSH desktop wrapper around [`xcpc_app::AppController`] and [`xcpc_agent::DesktopAgentHandle`].
#[class]
pub struct Preview {
    pub(crate) app: xcpc_app::AppController,
    pub(crate) ai: xcpc_agent::DesktopAgentHandle,
}

#[class]
impl Preview {
    #[allow(clippy::new_without_default)] // the JS constructor
    /// Opens the workspace named by `XCPC_WORKSPACE`, else the one containing the current
    /// directory, else the most recent workspace recorded in `<dataDir>/prefs.json` (or
    /// legacy `last-workspace`). Pass `process.dataDir` for persistence; `null` disables it.
    pub fn new(data_dir: Option<String>) -> Self {
        linux_chrome::strip_titlebar_icon_once();
        let app = xcpc_app::AppController::new(data_dir);
        app.enable_web_session_bridge();
        Preview {
            app,
            ai: xcpc_agent::DesktopAgentHandle::new(),
        }
    }

    /// The workspace of the test fixture `contest-zh`.
    pub fn fixture() -> String {
        xcpc_app::AppController::fixture()
    }

    /// Markdown as the rich editor's document (JSON); `#tag`s as badges when `inline_tags`.
    pub fn rich_doc_from_markdown(markdown: String, inline_tags: bool) -> String {
        xcpc_app::AppController::rich_doc_from_markdown(&markdown, inline_tags)
    }

    /// The rich editor's document (JSON) as canonical Markdown.
    pub fn rich_doc_to_markdown(doc_json: String) -> String {
        xcpc_app::AppController::rich_doc_to_markdown(&doc_json)
    }

    /// Syncs Linux GTK4 overlaid window-control ink color with the active light/dark theme.
    pub fn set_window_chrome_dark(dark: bool) {
        linux_chrome::set_window_chrome_dark(dark);
    }

    /// Probes whether the platform WebView sandbox (Linux WebKitGTK bubblewrap) can launch
    /// safely without triggering a fatal `bwrap` / `dbus-proxy` abort.
    pub fn webview_sandbox_status() -> WebviewSandboxStatusJs {
        linux_webview::webview_sandbox_status()
    }

    /// Returns raw font file bytes for JetBrains Mono (Regular, Medium, Bold, Italic,
    /// BoldItalic) discovered from `XCPC_FONT_DIRS` and the executable's sibling `fonts/`
    /// directory, ready to pass to `registerFont(bytes)`.
    pub fn ui_fonts() -> Vec<Vec<u8>> {
        xcpc_app::AppController::ui_fonts()
    }

    /// Returns cached `@font-face` CSS rules embedding the host's bundled Inter and
    /// JetBrains Mono WOFF2 fonts as `data:font/woff2;base64,...` URIs so sandboxed
    /// WebView2/WebKitGTK plugins share the exact same typography as the native shell.
    pub fn webview_font_css() -> String {
        let fallback = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/fonts");
        xcpc_app::AppController::webview_font_css(Some(&fallback))
    }

    /// Returns build and runtime diagnostic info for the About view.
    pub fn about_info() -> AboutInfoJs {
        xcpc_app::AppController::about_info()
    }

    /// Reclaims idle pixel caches, Typst AST/comemo caches, and cold OS working-set pages.
    pub fn reclaim_memory(&self, clear_pixels: bool) {
        self.app.reclaim_memory(clear_pixels);
    }

    /// Returns current offline performance trace status and Rust monotonic clock reading.
    pub fn trace_status() -> TraceStatusJs {
        xcpc_app::AppController::trace_status()
    }

    /// Starts (or restarts) an offline performance trace recording session.
    pub fn trace_start() -> TraceStatusJs {
        xcpc_app::AppController::trace_start()
    }

    /// Stops offline performance trace recording while keeping buffered events for export.
    pub fn trace_stop() -> TraceStatusJs {
        xcpc_app::AppController::trace_stop()
    }

    /// Returns true when `XCPC_O11Y=1` requested opening the diagnostics window on launch.
    pub fn o11y_env_enabled() -> bool {
        xcpc_app::AppController::o11y_env_enabled()
    }

    /// Development-only motion slow-down multiplier (`XCPC_MOTION_SLOW=<factor>`).
    /// Release builds always return `1.0` without reading the environment.
    pub fn motion_slow_factor() -> f64 {
        #[cfg(debug_assertions)]
        {
            std::env::var("XCPC_MOTION_SLOW")
                .ok()
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|&v| v.is_finite() && v > 1.0)
                .unwrap_or(1.0)
        }
        #[cfg(not(debug_assertions))]
        {
            1.0
        }
    }

    /// Polls incremental Rust trace events, structured logs, and pixel cache stats as JSON.
    pub fn o11y_poll_delta(after_event_seq: f64, after_log_seq: f64) -> String {
        xcpc_app::AppController::o11y_poll_delta(after_event_seq, after_log_seq)
    }

    /// Clears buffered Rust trace events, always-on logs, and slow events.
    pub fn o11y_clear() {
        xcpc_app::AppController::o11y_clear();
    }

    /// Prompts for a save location and writes a merged Rust + JS Chrome Trace JSON file
    /// (compatible with Perfetto UI and `chrome://tracing`).
    pub async fn trace_export_dialog(
        js_events_json: String,
        js_clock_offset_us: f64,
        title: String,
        button: String,
    ) -> TraceExportResultJs {
        bridge::workspace::trace_export_dialog(js_events_json, js_clock_offset_us, title, button)
            .await
    }

    // ---- Workspace & settings ----------------------------------------------------------

    /// Opens the workspace at `path` instead.
    pub async fn open_workspace(
        this: Instance<Self>,
        path: String,
        read_only: bool,
    ) -> WorkspaceInfo {
        bridge::workspace::open_workspace(this, path, read_only).await
    }

    /// Classifies `path` as `"workspace"`, `"empty"`, or `"non_empty"` for the unified
    /// "Open Folder" flow (D6).
    pub fn inspect_folder(&self, path: String) -> String {
        self.app.inspect_folder(&path)
    }

    /// Initializes a new XCPC workspace at `path` (creating `workspace.toml`, `problems/`,
    /// `contests/`, `.gitignore`, and a static `AGENTS.md` if absent) and switches to it.
    pub async fn init_workspace(
        this: Instance<Self>,
        path: String,
        template: Option<String>,
    ) -> WorkspaceInfo {
        bridge::workspace::init_workspace(this, path, template).await
    }

    /// Initializes a training-first workspace at `path` (lazy `problems/` and `contests/`).
    pub async fn init_training_workspace(
        this: Instance<Self>,
        path: String,
        template: Option<String>,
    ) -> WorkspaceInfo {
        bridge::workspace::init_training_workspace(this, path, template).await
    }

    /// Default path for the one-click personal training workspace (`~/XCPC`).
    pub fn default_personal_workspace_dir(&self) -> String {
        self.app.default_personal_workspace_dir()
    }

    /// Opens or initializes `~/XCPC` as a training-first workspace and switches to it.
    pub async fn quick_start_personal_workspace(this: Instance<Self>) -> WorkspaceInfo {
        bridge::workspace::quick_start_personal_workspace(this).await
    }

    /// Initializes the built-in example workspace at `dir`
    /// in the requested language (`"en"` / `"english"` or `"zh"` / `"chinese"`, default Chinese)
    /// and switches to it.
    pub async fn init_example_workspace(
        this: Instance<Self>,
        dir: String,
        template: Option<String>,
        language: Option<String>,
    ) -> WorkspaceInfo {
        bridge::workspace::init_example_workspace(this, dir, template, language).await
    }

    /// Opens the system folder picker and reports whether the selected directory belongs to
    /// an existing workspace (`isWorkspace`, `workspaceRoot`), allowing the GUI to offer
    /// initializing a new workspace when `isWorkspace` is false.
    pub async fn pick_folder(this: Instance<Self>, labels: Option<DialogLabelsJs>) -> PickedFolder {
        bridge::workspace::pick_folder(this, labels).await
    }

    /// Asks for a folder with the system's dialog and opens the workspace it is in
    /// (it, or the nearest folder above it with a `workspace.toml`). Cancelled, the
    /// workspace stays as it was; a folder in no workspace leaves it too, with the
    /// error said.
    pub async fn pick_workspace(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> WorkspaceInfo {
        bridge::workspace::pick_workspace(this, labels).await
    }

    /// What the workspace has.
    pub fn workspace(&self) -> WorkspaceInfo {
        self.app.workspace()
    }

    /// Recently opened workspace directories, most recent first.
    pub fn recent_workspaces(&self) -> Vec<String> {
        self.app.recent_workspaces()
    }

    /// Removes a workspace path from the recent list without deleting any local files.
    pub fn remove_recent_workspace(&self, path: String) -> Vec<String> {
        self.app.remove_recent_workspace(path)
    }

    /// Closes the currently active workspace, returning to the no-workspace state.
    pub async fn close_workspace(this: Instance<Self>) -> WorkspaceInfo {
        bridge::workspace::close_workspace(this).await
    }

    /// PATH can include network drives. Keep filesystem probes off the UI thread.
    pub async fn cli_status_async(this: Instance<Self>) -> CliStatusJs {
        bridge::workspace::cli_status_async(this).await
    }

    /// Installs or updates the optional CLI in the application data directory.
    pub async fn install_cli_async(this: Instance<Self>) -> ActionResult {
        bridge::workspace::install_cli_async(this).await
    }

    /// Status of workspace portable personal config (`.xcpc/`) for the active workspace.
    pub fn workspace_profile_status(&self) -> WorkspaceProfileResultJs {
        self.app.workspace_profile_status()
    }

    /// Enables or disables saving portable personal config in the active workspace's `.xcpc/`.
    pub fn set_workspace_profile_enabled(&self, enabled: bool) -> WorkspaceProfileResultJs {
        self.app.set_workspace_profile_enabled(enabled)
    }

    /// Compares `.xcpc/profile.toml`'s `[extensions]` against locally installed extensions.
    pub fn workspace_missing_extensions(&self) -> WorkspaceMissingExtensionsResultJs {
        self.app.workspace_missing_extensions()
    }

    // ---- File read / save & live watcher -----------------------------------------------

    /// Reads a file of the workspace for the editor together with its SHA-256 content hash
    /// (empty string when the file does not exist yet).
    pub fn read(&self, path: String) -> WorkspaceFile {
        self.app.read(path)
    }

    /// Atomically saves a workspace file, checking `expectedHash` when provided.
    ///
    /// Returns `{ conflict: true }` without overwriting when the file changed on disk since
    /// `expectedHash`. Successful writes are recorded in `SelfWriteTracker` so they are not
    /// echoed back by `nextChange()`, incrementally refresh the index, and preserve the
    /// compiled preview cache when the saved Markdown matches the already-compiled state.
    pub fn save(&self, path: String, text: String, expected_hash: Option<String>) -> SaveResult {
        self.app.save(path, text, expected_hash)
    }

    /// Long-polling async notification of external filesystem changes inside the active
    /// workspace. Blocks off the UI thread with zero polling until an external change
    /// arrives or the watcher stops (workspace switch or `Preview` disposal).
    ///
    /// When `"changed"` or `"rescan"` resolves, the in-memory `WorkspaceIndex` and compiled
    /// preview cache have already been updated. When `"closed"` resolves, callers should stop
    /// the watch loop (and start a fresh one after switching workspaces).
    pub async fn next_change(this: Instance<Self>) -> WatchEventJs {
        bridge::workspace::next_change(this).await
    }

    // ---- Preview compile, bidirectional locate & export --------------------------------

    /// Compiles `request` via `publish::check` (including `xcpc-lint` diagnostics) and
    /// rasterizes the pages in `view` for `scale` pixels per point. View/scale-only changes
    /// reuse the cached compilation with zero recompile cost.
    pub async fn compile(
        this: Instance<Self>,
        request: PreviewRequest,
        scale: f64,
        view: Vec<PreviewView>,
    ) -> PreviewResult {
        bridge::preview::compile(this, request, scale, view).await
    }

    /// Returns the configured preview renderer override (`"auto" | "gpu" | "cpu"`).
    pub fn gpu_preview_mode(&self) -> String {
        xcpc_app::gpu_docs::renderer_mode_str().to_owned()
    }

    /// Returns `true` once any GPU preview view has successfully initialized a `wgpu::Device`.
    pub fn gpu_preview_available(&self) -> bool {
        xcpc_app::gpu_docs::is_gpu_available()
    }

    /// Speculatively pre-warms adjacent pages at base scale into the pixel cache.
    /// Does not increment `generation` (never cancels an active compile) and yields
    /// immediately whenever any new compile supersedes `expected_gen`.
    pub async fn prewarm_neighbors(this: Instance<Self>, scale: f64, pages: Vec<u32>) -> u32 {
        bridge::preview::prewarm_neighbors(this, scale, pages).await
    }

    /// Where `text`'s Markdown structure lies (headings, emphasis, math, code, markup), as
    /// the conversion reads it, for the editor to style its source.
    pub fn markdown_spans(text: String) -> Vec<MarkdownSpanJs> {
        xcpc_app::AppController::markdown_spans(text)
    }

    /// Exports `request`'s PDF to `build/` in the workspace: its path, or why not.
    pub async fn export(this: Instance<Self>, request: PreviewRequest) -> WorkspaceFile {
        bridge::preview::export(this, request).await
    }

    /// Reports independent PDF freshness (`exists`, `fresh`, `relPath`, `absPath`) for both
    /// the statements book and the editorial book of `request`'s target off the UI thread.
    pub async fn export_status_async(
        this: Instance<Self>,
        request: PreviewRequest,
    ) -> ExportBookStatusJs {
        bridge::preview::export_status_async(this, request).await
    }

    /// Reveals a file or directory (absolute or workspace-relative path) inside the open
    /// workspace in the system file manager. Rejects paths outside the workspace or missing
    /// targets.
    pub async fn reveal_in_folder(this: Instance<Self>, path: String) -> ActionResult {
        bridge::preview::reveal_in_folder(this, path).await
    }

    /// Loads user-global theme overrides from `<dataDir>/theme.toml`.
    pub fn load_theme_overrides(&self) -> ThemeOverridesJs {
        self.app.load_theme_overrides()
    }

    /// Atomically updates the top-level `preset` in `<dataDir>/theme.toml` while preserving
    /// existing comments, formatting, and other sections.
    pub fn set_theme_preset(&self, preset: String) -> ActionResult {
        bridge::preview::set_theme_preset(&self.app, preset)
    }

    /// Detects the operating system UI locale and normalizes it to `"zh-CN"` or `"en"`.
    pub fn system_locale(&self) -> String {
        self.app.system_locale()
    }

    /// Ensures `<dataDir>/theme.toml` exists and reveals it in the system file manager.
    pub async fn open_theme_file(this: Instance<Self>) -> ActionResult {
        bridge::preview::open_theme_file(this).await
    }

    // ---- Phase 12B: Built-in AI assistant settings, credentials & provider probes ------

    /// Loads `<dataDir>/ai/ai.toml` and per-provider credential status off the UI thread.
    pub async fn ai_get_settings_async(this: Instance<Self>) -> AiSettingsResultJs {
        bridge::ai::ai_get_settings_async(this).await
    }

    /// Validates and atomically persists `<dataDir>/ai/ai.toml` off the UI thread.
    pub async fn ai_save_config_async(
        this: Instance<Self>,
        config: AiConfigJs,
    ) -> AiSettingsResultJs {
        bridge::ai::ai_save_config_async(this, config).await
    }

    /// Saves or clears a provider API key via OS keyring (with `0600` file fallback) off the UI thread.
    pub async fn ai_set_api_key_async(
        this: Instance<Self>,
        provider_id: String,
        api_key: String,
    ) -> AiSetApiKeyResultJs {
        bridge::ai::ai_set_api_key_async(this, provider_id, api_key).await
    }

    /// Tests connectivity to `{base_url}/models` asynchronously and returns latency + status.
    pub async fn ai_test_connection_async(
        this: Instance<Self>,
        req: AiProbeRequestJs,
    ) -> AiConnectionTestResultJs {
        bridge::ai::ai_test_connection_async(this, req).await
    }

    /// Fetches `{base_url}/models` asynchronously with vision capability heuristics.
    pub async fn ai_fetch_models_async(
        this: Instance<Self>,
        req: AiProbeRequestJs,
    ) -> AiFetchModelsResultJs {
        bridge::ai::ai_fetch_models_async(this, req).await
    }

    /// Ensures `<dataDir>/ai/ai.toml` exists and reveals it in the system file manager.
    pub async fn open_ai_config_file(this: Instance<Self>) -> ActionResult {
        bridge::ai::open_ai_config_file(this).await
    }

    // ---- Phase 12C: Built-in AI companion sessions, streaming turns & attachments ------

    /// Lists AI sessions for the current workspace bucket (or `_global` when no workspace).
    pub async fn ai_list_sessions_async(this: Instance<Self>) -> AiSessionListResultJs {
        bridge::ai::ai_list_sessions_async(this).await
    }

    /// Creates a new empty AI session in the current workspace bucket.
    pub async fn ai_create_session_async(
        this: Instance<Self>,
        provider_id: Option<String>,
        model_id: Option<String>,
    ) -> AiSessionSummaryResultJs {
        bridge::ai::ai_create_session_async(this, provider_id, model_id).await
    }

    /// Loads a session record and resolves its content-hashed image blobs.
    pub async fn ai_load_session_async(
        this: Instance<Self>,
        session_id: String,
    ) -> AiLoadedSessionResultJs {
        bridge::ai::ai_load_session_async(this, session_id).await
    }

    /// Deletes a session JSONL file from the current bucket.
    pub async fn ai_delete_session_async(
        this: Instance<Self>,
        session_id: String,
    ) -> AiDeleteSessionResultJs {
        bridge::ai::ai_delete_session_async(this, session_id).await
    }

    /// Lists available skills (workspace > user global > built-in) for the `/` menu.
    pub async fn ai_list_skills_async(this: Instance<Self>) -> AiSkillListResultJs {
        bridge::ai::ai_list_skills_async(this).await
    }

    /// Lists matching relative file paths in the workspace and practice root for `@` completion.
    pub async fn ai_list_files_async(this: Instance<Self>, query: String) -> AiFileListResultJs {
        bridge::ai::ai_list_files_async(this, query).await
    }

    /// Starts (or continues / edits-and-resends) an asynchronous streaming AI turn.
    pub async fn ai_start_turn_async(
        this: Instance<Self>,
        req: AiStartTurnRequestJs,
    ) -> AiStartTurnResultJs {
        bridge::ai::ai_start_turn_async(this, req).await
    }

    /// Awaits the next streaming event from the active AI turn (`null` when done).
    pub async fn ai_next_event_async(this: Instance<Self>) -> Option<AiDesktopEventJs> {
        bridge::ai::ai_next_event_async(this).await
    }

    /// Cancels any active AI turn immediately (0ms). Safe no-op when runtime was never initialized.
    pub fn ai_cancel_turn(&self) {
        self.ai.cancel_active();
    }

    /// Compacts the current session history via the active model and appends a checkpoint.
    pub async fn ai_compact_session_async(
        this: Instance<Self>,
        req: AiCompactSessionRequestJs,
    ) -> AiCompactSessionResultJs {
        bridge::ai::ai_compact_session_async(this, req).await
    }

    /// Opens a native image picker (PNG/JPEG/WebP, max 5 MiB) for multimodal composer attachments.
    pub async fn ai_pick_image_async(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> AiPickImageResultJs {
        bridge::ai::ai_pick_image_async(this, labels).await
    }

    // ---- Problem library & editing -----------------------------------------------------

    /// Searches indexed problems using structured filters and normalized text matching.
    pub fn search_problems(&self, query: ProblemSearchQuery) -> Vec<ProblemSummaryJs> {
        self.app.search_problems(query)
    }

    /// Returns sorted distinct tags and external platforms across all indexed problems.
    pub fn workspace_facets(&self) -> WorkspaceFacets {
        self.app.workspace_facets()
    }

    /// Loads full problem details: metadata, statements & editorial with hashes, samples,
    /// solution filenames, and referencing contests.
    pub fn problem_detail(&self, id: String) -> ProblemDetailJs {
        self.app.problem_detail(id)
    }

    /// Reads one solution file under `problems/<id>/solutions/<name>` read-only.
    pub fn read_solution(&self, id: String, name: String) -> WorkspaceFile {
        self.app.read_solution(id, name)
    }

    /// Assembles a standalone Markdown statement with `samples/` embedded before `## 提示` / `## Note`.
    pub fn export_markdown_with_samples(
        &self,
        id: String,
        unsaved_statement: Option<String>,
    ) -> Result<String, JsError> {
        self.app
            .export_markdown_with_samples(id, unsaved_statement)
            .map_err(JsError::Error)
    }

    /// Creates a new problem directory with `problem.toml`, a `statement.md` skeleton, and
    /// an empty `samples/` directory, refreshing the in-memory index.
    pub fn create_problem(&self, id: String, title: String) -> ActionResult {
        self.app.create_problem(id, title)
    }

    /// Recursively duplicates `problems/<sourceId>/` into `problems/<newId>/`, optionally
    /// updating `title` in `problem.toml`, and refreshes the in-memory index.
    pub fn duplicate_problem(
        &self,
        source_id: String,
        new_id: String,
        title: Option<String>,
    ) -> ActionResult {
        self.app.duplicate_problem(source_id, new_id, title)
    }

    /// Partially updates `problems/<id>/problem.toml` via `toml_edit`, preserving comments,
    /// key order, and unknown fields.
    pub fn update_problem_meta(&self, id: String, patch: ProblemMetaPatchJs) -> ActionResult {
        self.app.update_problem_meta(id, patch)
    }

    /// Deletes a problem from the library. Refuses with `code: "problem_referenced"` and
    /// `referencingContests` when any unfrozen contest references it.
    pub fn delete_problem(&self, id: String) -> ActionResult {
        self.app.delete_problem(id)
    }

    // ---- Persistent problem groups & batch operations ----------------------------------

    /// Creates a new persistent problem group in `workspace.toml`.
    pub fn create_group(&self, name: String) -> ActionResult {
        self.app.create_group(name)
    }

    /// Renames a persistent problem group in `workspace.toml` and all member `problem.toml` files.
    pub fn rename_group(&self, old_name: String, new_name: String) -> ActionResult {
        self.app.rename_group(old_name, new_name)
    }

    /// Deletes a persistent problem group from `workspace.toml` and ungroups member problems
    /// without deleting any problems.
    pub fn delete_group(&self, name: String) -> ActionResult {
        self.app.delete_group(name)
    }

    /// Sets or clears the persistent `group` on multiple problems in one batch.
    pub fn batch_set_group(
        &self,
        ids: Vec<String>,
        group: Option<String>,
    ) -> BatchMutationResultJs {
        self.app.batch_set_group(ids, group)
    }

    /// Adds and/or removes tags across multiple problems in one batch.
    pub fn batch_edit_tags(
        &self,
        ids: Vec<String>,
        add: Vec<String>,
        remove: Vec<String>,
    ) -> BatchMutationResultJs {
        self.app.batch_edit_tags(ids, add, remove)
    }

    /// Sets or clears the difficulty (`1..=5`) across multiple problems in one batch.
    pub fn batch_set_difficulty(
        &self,
        ids: Vec<String>,
        difficulty: Option<u32>,
    ) -> BatchMutationResultJs {
        self.app.batch_set_difficulty(ids, difficulty)
    }

    /// Atomically adds multiple problems to an existing contest, refusing if frozen/archived
    /// or if the resulting total exceeds 26 problems.
    pub fn batch_add_to_contest(
        &self,
        contest_id: String,
        problem_ids: Vec<String>,
    ) -> BatchMutationResultJs {
        self.app.batch_add_to_contest(contest_id, problem_ids)
    }

    /// Batch-deletes multiple problems, skipping any referenced by unfrozen contests with
    /// `code: "problem_referenced"` and `referencingContests`.
    pub fn batch_delete_problems(&self, ids: Vec<String>) -> BatchDeleteResultJs {
        self.app.batch_delete_problems(ids)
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
        self.app.start_batch_build(ids, mode, contest_id)
    }

    /// Starts a background batch export task (`format`: `"domjudge"`, `"hydro"`, or
    /// `"merged_pdf"`). Stream progress via `nextBatchEvent(taskId)`.
    pub fn start_batch_export(&self, req: BatchExportRequestJs) -> BatchStartResultJs {
        self.app.start_batch_export(req)
    }

    /// Cooperatively cancels the currently running background batch task, if any.
    pub fn cancel_batch_task(&self) -> ActionResult {
        self.app.cancel_batch_task()
    }

    /// Returns the latest snapshot of the active or most recently completed batch task.
    pub fn batch_task_status(&self) -> BatchTaskSnapshotJs {
        self.app.batch_task_status()
    }

    /// Polling-free streaming event receiver for `taskId` returned by `startBatchBuild` or
    /// `startBatchExport`. Blocks off the UI thread until the next event arrives or the task
    /// stream closes (`kind === "closed"`).
    pub async fn next_batch_event(this: Instance<Self>, task_id: u32) -> BatchTaskEventJs {
        bridge::problems::next_batch_event(this, task_id).await
    }

    /// Saves `samples` into `problems/<id>/samples/` as `01.in`/`01.ans`..`NN.in`/`NN.ans`,
    /// stripping UTF-8 BOM and `\r` atomically and refreshing cache and index.
    pub fn save_samples(&self, id: String, samples: Vec<SamplePairJs>) -> ActionResult {
        self.app.save_samples(id, samples)
    }

    /// Opens the system single-file picker filtered to image formats (`png`, `jpg`, `jpeg`,
    /// `svg`, `webp`, `pdf`) and atomically copies the chosen file into the target problem's
    /// `assets/<clean-name>` (never overwriting existing files). Returns `"assets/<name>"`,
    /// or `null` when cancelled. Rejects read-only workspaces and frozen contests.
    pub async fn pick_and_import_image(
        this: Instance<Self>,
        target: String,
        id: String,
        label: Option<String>,
        labels: Option<DialogLabelsJs>,
    ) -> Result<Option<String>, JsError> {
        bridge::problems::pick_and_import_image(this, target, id, label, labels).await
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
    ) -> Result<String, JsError> {
        self.app
            .import_image_bytes(target, id, label, ext, bytes)
            .map_err(JsError::Error)
    }

    /// Lists all files inside the target problem's `assets/` directory off the UI thread,
    /// returning file size, image dimensions (when readable), and exact Markdown references.
    pub async fn list_problem_assets(
        this: Instance<Self>,
        target: String,
        id: String,
        label: Option<String>,
    ) -> Vec<ProblemAssetJs> {
        bridge::problems::list_problem_assets(this, target, id, label).await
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
        self.app
            .rename_problem_asset(target, id, label, old_name, new_name)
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
        self.app.delete_problem_asset(target, id, label, name)
    }

    /// Batch-deletes all unreferenced assets inside the target problem's `assets/` directory.
    pub fn clean_unused_assets(
        &self,
        target: String,
        id: String,
        label: Option<String>,
    ) -> CleanUnusedAssetsResultJs {
        self.app.clean_unused_assets(target, id, label)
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
        self.app
            .set_asset_width(target, id, label, asset_name, width_pct, doc_path)
    }

    /// Reads an image/asset inside the active workspace as `{ mimeType, base64, width?, height? }`
    /// so `<Image>` renders local files safely as `data:` URIs under NSH's capability sandbox.
    pub fn read_workspace_asset(&self, rel_path: String) -> WorkspaceAssetResultJs {
        self.app.read_workspace_asset(rel_path)
    }

    // ---- Contest composition, overrides, stats, freeze & unfreeze ----------------------

    /// Loads full contest metadata and per-item effective/original values with override flags.
    pub fn contest_detail(&self, id: String) -> ContestDetailJs {
        self.app.contest_detail(id)
    }

    /// Computes 8-tier difficulty distribution and tag counts for `id`.
    pub fn contest_stats(&self, id: String) -> ContestStatsJs {
        self.app.contest_stats(id)
    }

    /// Creates a new empty contest via `compose_contest(id, [], { name })`, refusing if `id`
    /// already exists.
    pub fn create_contest(&self, id: String, name: String) -> ActionResult {
        self.app.create_contest(id, name)
    }

    /// Sets the ordered problem list for contest `id`, re-labelling `A..Z`, preserving
    /// existing overrides on kept problems, and removing overrides for dropped problems.
    pub fn compose_contest(&self, id: String, problem_ids: Vec<String>) -> ActionResult {
        self.app.compose_contest(id, problem_ids)
    }

    /// Removes `problem_id` (and its contest-level overrides) from `contest_id`, re-labelling
    /// the remaining problems `A..Z`. Works even when a referenced problem directory is missing;
    /// refuses frozen, archived, or read-only contests.
    pub fn remove_problem_from_contest(
        &self,
        contest_id: String,
        problem_id: String,
    ) -> ActionResult {
        self.app.remove_problem_from_contest(contest_id, problem_id)
    }

    /// Partially updates `contests/<id>/contest.toml` metadata via `toml_edit`.
    pub fn update_contest_meta(&self, id: String, patch: ContestMetaPatchJs) -> ActionResult {
        self.app.update_contest_meta(id, patch)
    }

    /// Archives or unarchives contest `id` (`archived = true` or removes `archived` in `contest.toml`).
    pub fn set_contest_archived(&self, id: String, archived: bool) -> ActionResult {
        self.app.set_contest_archived(id, archived)
    }

    /// Sets or clears metadata overrides for `label` inside `contestId`. Passing `null`
    /// deletes that override; passing the original library/contest value auto-deletes it.
    pub fn set_override(
        &self,
        contest_id: String,
        label: String,
        patch: OverridePatchJs,
    ) -> ActionResult {
        self.app.set_override(contest_id, label, patch)
    }

    /// Compiles statements (and optional editorial), checks preflight lint, and atomically
    /// freezes `id` into `contests/<id>/snapshot/` off the UI thread.
    pub async fn freeze_contest(this: Instance<Self>, id: String) -> FreezeResultJs {
        bridge::problems::freeze_contest(this, id).await
    }

    /// Byte-for-byte diff between a frozen contest's snapshot and the live library, for the
    /// unfreeze confirmation dialog.
    pub fn unfreeze_diff(&self, id: String) -> UnfreezeDiffResultJs {
        self.app.unfreeze_diff(id)
    }

    /// Unfreezes a frozen contest (GUI-only, after human confirmation), deleting `snapshot/`
    /// and restoring live references.
    pub fn unfreeze_contest(&self, id: String) -> ActionResult {
        self.app.unfreeze_contest(id)
    }

    // ---- Templates & declarative schemas -----------------------------------------------

    /// Returns JSON `{ default, workspaceOptions, templates, presets, fonts }` describing
    /// all workspace templates (`templates/*.typ`) with their evaluated `#let schema`
    /// definitions, installable preset seeds, workspace-level default options, and loaded
    /// font families.
    pub fn list_templates_json(&self) -> String {
        self.app.list_templates_json()
    }

    /// Updates `workspace.toml`'s default `template` and/or `[template-options.<tpl>]`.
    pub fn update_workspace_template(
        &self,
        template: Option<String>,
        clear_template: bool,
        options_json: Option<String>,
    ) -> ActionResult {
        self.app
            .update_workspace_template(template, clear_template, options_json)
    }

    /// Updates `workspace.toml`'s default `editorial-template` and/or `[template-options.<tpl>]`.
    pub fn update_workspace_editorial_template(
        &self,
        editorial_template: Option<String>,
        clear_editorial_template: bool,
        options_json: Option<String>,
    ) -> ActionResult {
        self.app.update_workspace_editorial_template(
            editorial_template,
            clear_editorial_template,
            options_json,
        )
    }

    /// Forks a workspace template `source` into `templates/<newName>.typ`.
    pub fn fork_template(&self, source: String, new_name: String) -> ActionResult {
        self.app.fork_template(source, new_name)
    }

    /// Copies a mounted plugin template (`plugin:<pluginId>/<templateId>`) into `templates/`.
    pub fn eject_plugin_template(
        &self,
        plugin_id: String,
        template_id: String,
        target_name: Option<String>,
    ) -> EjectPluginTemplateResultJs {
        self.app
            .eject_plugin_template(plugin_id, template_id, target_name)
    }

    /// Installs a bundled preset seed (`olymp-classic`, `cnoi-classic`, `minimal`) into
    /// `templates/<targetName>.typ` (defaulting to `<presetId>`).
    pub fn install_preset_template(
        &self,
        preset_id: String,
        target_name: Option<String>,
    ) -> ActionResult {
        self.app.install_preset_template(preset_id, target_name)
    }

    /// Copies the contest's currently effective template to `contests/<contestId>/template.typ`
    /// so it can be edited independently for this contest.
    pub fn detach_contest_template(&self, contest_id: String) -> ActionResult {
        self.app.detach_contest_template(contest_id)
    }

    /// Removes `contests/<contestId>/template.typ`, restoring reference to workspace templates.
    pub fn remove_contest_template(&self, contest_id: String) -> ActionResult {
        self.app.remove_contest_template(contest_id)
    }

    /// Opens `templates/<name>.typ` with the system's default external editor (falling
    /// back to revealing it in the file manager if spawning fails).
    pub async fn open_template_file(this: Instance<Self>, name: String) -> ActionResult {
        bridge::problems::open_template_file(this, name).await
    }

    /// Opens `contests/<contestId>/template.typ` with the system's default external editor
    /// (falling back to revealing it in the file manager if spawning fails).
    pub async fn open_contest_template_file(
        this: Instance<Self>,
        contest_id: String,
    ) -> ActionResult {
        bridge::problems::open_contest_template_file(this, contest_id).await
    }

    /// Opens the system image picker and atomically copies the chosen file into
    /// `contests/<contestId>/assets/` (when `contestId` is given) or workspace `assets/`
    /// (for workspace-level defaults), returning its workspace-relative path or `null`
    /// when cancelled.
    pub async fn pick_and_import_template_image(
        this: Instance<Self>,
        contest_id: Option<String>,
        labels: Option<DialogLabelsJs>,
    ) -> Result<Option<String>, JsError> {
        bridge::problems::pick_and_import_template_image(this, contest_id, labels).await
    }

    /// Ensures `templates/preamble.typ` exists and opens it in the external editor.
    pub async fn open_preamble_file(this: Instance<Self>) -> ActionResult {
        bridge::problems::open_preamble_file(this).await
    }

    // ---- Cmd+K fuzzy jump, Frecency & preferences --------------------------------------

    /// Fuzzy-searches problems, contests, and (when `activeContest` is given) the active
    /// contest's problem labels, ranked with persisted Frecency.
    pub fn fuzzy_jump(&self, query: String, active_contest: Option<String>) -> Vec<FuzzyHitJs> {
        self.app.fuzzy_jump(query, active_contest)
    }

    /// Records a visit (`"problem:<id>"`, `"contest:<id>"`, or
    /// `"contest_item:<contestId>:<label>"`) for Frecency ranking and persists `prefs.json`.
    pub fn record_visit(&self, key: String) {
        self.app.record_visit(key)
    }

    /// Loads persisted desktop preferences from `<dataDir>/prefs.json`.
    pub fn load_prefs(&self) -> AppPrefsJs {
        self.app.load_prefs()
    }

    /// Persists desktop preferences atomically to `<dataDir>/prefs.json` (preserving
    /// persisted Frecency history).
    pub fn save_prefs(&self, prefs: AppPrefsJs) {
        self.app.save_prefs(prefs)
    }

    /// Saves a cold-start preview snapshot (metadata JSON + 1–2 visible pages' pixels)
    /// into `<dataDir>/snapshots/` off the UI thread. Uses `try_lock()` on the compiler
    /// so it skips cleanly if a compilation is in flight. `renderScale` (`scale * dpr`,
    /// clamped to `1.0..=2.0`) controls HiDPI snapshot sharpness.
    pub async fn save_cold_start_snapshot(
        this: Instance<Self>,
        meta_json: String,
        pages: Vec<u32>,
        render_scale: Option<f64>,
    ) -> bool {
        bridge::problems::save_cold_start_snapshot(this, meta_json, pages, render_scale).await
    }

    /// Restores the cold-start preview snapshot from `<dataDir>/snapshots/` if it matches
    /// the active workspace and current on-disk content hash; returns `null` otherwise.
    pub fn load_cold_start_snapshot(&self) -> Option<ColdStartSnapshotJs> {
        self.app.load_cold_start_snapshot()
    }

    // ---- Phase 3A: Local Polygon toolchain & package build -----------------------------

    /// Detects host C++ compilers (`g++` / `clang++`) taking persisted `cxxOverride` and
    /// `XCPC_CXX` into account.
    pub fn toolchain_status(&self) -> ToolchainStatusJs {
        self.app.toolchain_status()
    }

    /// Detects host C++ compilers off the UI thread so cold launch and Build tab entry
    /// never block a frame on `g++ --version` / `clang++ --version` subprocess probing.
    pub async fn toolchain_status_async(this: Instance<Self>) -> ToolchainStatusJs {
        bridge::polygon::toolchain_status_async(this).await
    }

    /// Persists an explicit C++ compiler path override (passing `null` or empty clears it)
    /// and returns the refreshed toolchain detection status.
    pub fn set_cxx_override(&self, path: Option<String>) -> ToolchainStatusJs {
        self.app.set_cxx_override(path)
    }

    /// Validates and persists global C++ compile defaults (`defaultCppStd`, `defineLocal`,
    /// `extraCompileFlags`) into `prefs.json`.
    pub fn set_compile_defaults(
        &self,
        default_cpp_std: Option<String>,
        define_local: bool,
        extra_flags_raw: String,
    ) -> CompileDefaultsResultJs {
        self.app
            .set_compile_defaults(default_cpp_std, define_local, extra_flags_raw)
    }

    // ---- Phase 11A: C++ environment doctor, PCH cache & editor config setup ----------

    /// Runs the 10-item C++ competitor environment doctor off the UI thread.
    pub async fn env_doctor_async(
        this: Instance<Self>,
        target_dir: Option<String>,
        companion_port: Option<u32>,
    ) -> EnvDoctorResultJs {
        bridge::polygon::env_doctor_async(this, target_dir, companion_port).await
    }

    /// Builds (or rebuilds when `force` is true) the active compiler's PCH off the UI thread.
    pub async fn env_pch_build_async(this: Instance<Self>, force: bool) -> PchBuildActionResultJs {
        bridge::polygon::env_pch_build_async(this, force).await
    }

    /// Cleans cached PCH entries (all when `fingerprint` is omitted) off the UI thread.
    pub async fn env_pch_clean_async(
        this: Instance<Self>,
        fingerprint: Option<String>,
    ) -> PchCleanActionResultJs {
        bridge::polygon::env_pch_clean_async(this, fingerprint).await
    }

    /// Generates or losslessly merges VS Code / clangd editor configs off the UI thread.
    pub async fn env_setup_async(
        this: Instance<Self>,
        target_dir: Option<String>,
        editor: Option<String>,
    ) -> EditorSetupResultJs {
        bridge::polygon::env_setup_async(this, target_dir, editor).await
    }

    /// Fast O(1) check for whether `slug` has a local Polygon package.
    pub fn has_package(&self, slug: String) -> bool {
        self.app.has_package(slug)
    }

    /// Pure read-only inspection of a problem package (`hasPackage`, freshness, files,
    /// expanded tests, latest report, gates, and next steps) off the UI thread so Studio
    /// never blocks while hashing package files.
    /// With `contest_id`, freshness follows that contest's overridden limits.
    pub async fn inspect_package_async(
        this: Instance<Self>,
        slug: String,
        contest_id: Option<String>,
    ) -> PackageInspectionResultJs {
        bridge::polygon::inspect_package_async(this, slug, contest_id).await
    }

    /// Scaffolds a problem package with `testlib.h` templates without overwriting existing
    /// files, and returns the refreshed inspection JSON.
    pub fn init_package(&self, slug: String) -> PackageInitResultJs {
        self.app.init_package(slug)
    }

    /// Scaffolds a problem package with optional Phase 3C features (`interactive`, `runs`, `subtasks`).
    pub fn init_package_with_options(
        &self,
        slug: String,
        interactive: bool,
        runs: Option<u32>,
        subtasks: bool,
    ) -> PackageInitResultJs {
        self.app
            .init_package_with_options(slug, interactive, runs, subtasks)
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
        self.app
            .start_package_build(slug, mode, tests, solutions, contest_id)
    }

    /// Spawns a background thread to run `xcpc_judge::stress_package_observed` using the shared
    /// `PackageBuildSlot` (mode `"stress"`).
    pub fn start_package_stress(
        &self,
        slug: String,
        generator: String,
        args: String,
        solutions: Option<Vec<String>>,
        max_iter: Option<u32>,
        timeout_secs: Option<u64>,
    ) -> ActionResult {
        self.app
            .start_package_stress(slug, generator, args, solutions, max_iter, timeout_secs)
    }

    /// Signals cancellation to the currently running background package build, if any.
    pub fn cancel_package_build(&self) -> ActionResult {
        self.app.cancel_package_build()
    }

    /// Returns the latest progress and completion snapshot of the background package build.
    pub fn package_build_status(&self) -> PackageBuildStatusJs {
        self.app.package_build_status()
    }

    /// Validates that `relPath` (file or directory) stays inside `problems/<slug>/` and opens
    /// it in the system default external editor (or file manager for directories).
    pub async fn open_package_file(
        this: Instance<Self>,
        slug: String,
        rel_path: String,
    ) -> ActionResult {
        bridge::polygon::open_package_file(this, slug, rel_path).await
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
        self.app
            .inspect_test_case(slug, selector, head_lines, tail_lines)
    }

    /// Updates `[package].checker` in `problem.toml` (built-in checker name or `"checker.cpp"`).
    pub fn set_package_checker(&self, slug: String, checker: String) -> ActionResult {
        self.app.set_package_checker(slug, checker)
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
        self.app
            .set_solution_config(slug, name, is_main, expect, tags)
    }

    /// Creates a new boilerplate package source file (`solution`, `generator`, `validator`,
    /// `custom_checker`, `interactor`, `grader`, `sample_grader`, `grader_header`,
    /// `validator_self_test_valid`, `validator_self_test_invalid`,
    /// `checker_self_test_ok`, `checker_self_test_wa`).
    pub fn create_package_source(
        &self,
        slug: String,
        kind: String,
        name: String,
    ) -> PackageCreateResultJs {
        self.app.create_package_source(slug, kind, name)
    }

    /// Adds a hand-written test file under `tests/` and appends a `[[test]]` rule.
    pub fn add_hand_test(
        &self,
        slug: String,
        name: Option<String>,
        tag: Option<String>,
        content: String,
    ) -> AddedTestResultJs {
        self.app.add_hand_test(slug, name, tag, content)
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
        self.app
            .add_generator_test(slug, generator, args, repeat, tag, name)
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
        self.app
            .update_generator_test(slug, rule_index, generator, args, repeat, tag, name)
    }

    /// Removes the 0-based `[[test]]` rule from `problem.toml`.
    pub fn remove_test_rule(&self, slug: String, rule_index: u32) -> ActionResult {
        self.app.remove_test_rule(slug, rule_index)
    }

    /// Deletes a solution source file and removes its `[solutions.<name>]` table from `problem.toml`.
    pub fn delete_solution(&self, slug: String, name: String) -> ActionResult {
        self.app.delete_solution(slug, name)
    }

    /// Deletes a generator source file and optionally removes referencing `[[test]]` rules.
    pub fn delete_generator(
        &self,
        slug: String,
        filename: String,
        remove_referencing_tests: bool,
    ) -> ActionResult {
        self.app
            .delete_generator(slug, filename, remove_referencing_tests)
    }

    /// Deletes a validator or checker self-test file inside `problems/<slug>/tests/{validator,checker}/`.
    pub fn delete_self_test(&self, slug: String, rel_path: String) -> ActionResult {
        self.app.delete_self_test(slug, rel_path)
    }

    /// Deletes `interactor.cpp` (or versioned C++ variants) from `problems/<slug>/`.
    pub fn delete_interactor(&self, slug: String) -> ActionResult {
        self.app.delete_interactor(slug)
    }

    /// Enables functional grader mode for `slug`, creating `grader/grader.cpp` (stub if
    /// `interactor.cpp` exists) and `grader/<slug_ident>.h` if absent.
    pub fn enable_grader_mode(&self, slug: String) -> PackageInitResultJs {
        self.app.enable_grader_mode(slug)
    }

    /// Safely removes the entire `grader/` directory inside `problems/<slug>/`.
    pub fn delete_grader_dir(&self, slug: String) -> ActionResult {
        self.app.delete_grader_dir(slug)
    }

    /// Safely deletes a validated package source file inside `problems/<slug>/` (including `grader/`).
    pub fn delete_package_source(&self, slug: String, rel_path: String) -> ActionResult {
        self.app.delete_package_source(slug, rel_path)
    }

    /// Safely renames a grader header (`grader/<old>.{h,hpp}`) to `grader/<new_name>`.
    pub fn rename_grader_header(
        &self,
        slug: String,
        old_rel_path: String,
        new_name: String,
    ) -> PackageCreateResultJs {
        self.app.rename_grader_header(slug, old_rel_path, new_name)
    }

    /// Updates `[package].runs` in `problem.toml` (`null` or `1` returns to single-run default).
    pub fn set_package_runs(&self, slug: String, runs: Option<u32>) -> ActionResult {
        self.app.set_package_runs(slug, runs)
    }

    /// Appends a `[[attachment]]` entry to `problem.toml`.
    pub fn add_package_attachment(
        &self,
        slug: String,
        file: String,
        name: Option<String>,
    ) -> ActionResult {
        self.app.add_package_attachment(slug, file, name)
    }

    /// Opens a native file picker, copies the selected file into `problems/<slug>/attachments/`,
    /// and registers it as a `[[attachment]]` in `problem.toml`.
    pub async fn pick_package_attachment_dialog(
        this: Instance<Self>,
        slug: String,
        title: Option<String>,
    ) -> ActionResult {
        bridge::polygon::pick_package_attachment_dialog(this, slug, title).await
    }

    /// Updates or clears the optional export filename on the `index`-th `[[attachment]]`.
    pub fn update_package_attachment_name(
        &self,
        slug: String,
        index: u32,
        name: Option<String>,
    ) -> ActionResult {
        self.app.update_package_attachment_name(slug, index, name)
    }

    /// Removes the `index`-th `[[attachment]]` entry from `problem.toml`.
    pub fn remove_package_attachment(&self, slug: String, index: u32) -> ActionResult {
        self.app.remove_package_attachment(slug, index)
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
        self.app.upsert_subtask(slug, id, score, depends, scoring)
    }

    /// Deletes a `[[subtask]]` entry by `subtaskId` and optionally clears references.
    pub fn delete_subtask(
        &self,
        slug: String,
        subtask_id: String,
        clear_references: bool,
    ) -> ActionResult {
        self.app.delete_subtask(slug, subtask_id, clear_references)
    }

    /// Sets or clears `[[test]].subtask` on the 0-based `ruleIndex` test rule.
    pub fn set_test_subtask(
        &self,
        slug: String,
        rule_index: u32,
        subtask: Option<String>,
    ) -> ActionResult {
        self.app.set_test_subtask(slug, rule_index, subtask)
    }

    /// Updates `[solutions.<name>]` OI scoring assertions (`scoreJson`, `subtasksJson`).
    pub fn set_solution_scoring(
        &self,
        slug: String,
        name: String,
        score_json: Option<String>,
        subtasks_json: Option<String>,
    ) -> ActionResult {
        self.app
            .set_solution_scoring(slug, name, score_json, subtasks_json)
    }

    /// Deletes the 1-based sample pair (`samples/NN.{in,ans}`) and renumbers remaining samples contiguously.
    pub fn delete_sample(&self, slug: String, sample_index: u32) -> ActionResult {
        self.app.delete_sample(slug, sample_index)
    }

    /// Normalizes CRLF, UTF-8 BOM, and missing trailing newlines across hand-written inputs.
    pub fn normalize_dirty_inputs(&self, slug: String) -> NormalizeDirtyResultJs {
        self.app.normalize_dirty_inputs(slug)
    }

    /// Restores the original bytes from the most recent `normalizeDirtyInputs` call for `slug`.
    pub fn undo_normalize_dirty_inputs(&self, slug: String) -> ActionResult {
        self.app.undo_normalize_dirty_inputs(slug)
    }

    /// Bounded read of a package file inside `problems/<slug>/` for the lightweight quick-editor
    /// (enforces a strict 256 KiB cap).
    pub fn read_package_file(&self, slug: String, rel_path: String) -> PackageFileContentJs {
        self.app.read_package_file(slug, rel_path)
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
        self.app
            .save_package_file(slug, rel_path, content, expected_hash)
    }

    // ---- Phase 3B: Polygon import & OJ package export ----------------------------------

    /// Opens the system file picker filtered to `.zip` archives, imports the chosen Polygon
    /// single-problem or contest package off the UI thread, and refreshes the workspace index.
    pub async fn pick_and_import_polygon(
        this: Instance<Self>,
        target_id: Option<String>,
        labels: Option<DialogLabelsJs>,
    ) -> PolygonImportResultJs {
        bridge::polygon::pick_and_import_polygon(this, target_id, labels).await
    }

    /// Imports a Polygon single-problem or contest ZIP at `zipPath` off the UI thread and
    /// refreshes the workspace index.
    pub async fn import_polygon(
        this: Instance<Self>,
        zip_path: String,
        target_id: Option<String>,
    ) -> PolygonImportResultJs {
        bridge::polygon::import_polygon(this, zip_path, target_id).await
    }

    /// Exports a DOMjudge (`"domjudge"`) or Hydro (`"hydro"`) minimal-set OJ package off the
    /// UI thread with strict verification gate enabled (`force: false`).
    pub async fn export_oj_package(
        this: Instance<Self>,
        format: String,
        target: String,
        id: String,
    ) -> ExportOjResultJs {
        bridge::polygon::export_oj_package(this, format, target, id).await
    }

    // ---- Phase 3D: Sanitizer, external trial run, adopt & contest readiness audit ------

    /// Loads the latest isolated sanitizer report (`build/problems/<slug>/sanitizer-report.json`),
    /// returning `ok: true, report: null` when no sanitizer run has been recorded yet.
    pub fn load_sanitizer_report(&self, slug: String) -> SanitizerReportResultJs {
        self.app.load_sanitizer_report(slug)
    }

    /// Runs ASan/UBSan check on `slug` off the UI thread and returns the typed `SanitizerReportJs`.
    pub async fn sanitize_problem(
        this: Instance<Self>,
        slug: String,
        tests: Option<Vec<String>>,
        solutions: Option<Vec<String>>,
    ) -> SanitizerReportResultJs {
        bridge::polygon::sanitize_problem(this, slug, tests, solutions).await
    }

    /// Opens the native multi-file picker filtered to C++ source files (`.cpp`, `.cc`, `.cxx`).
    pub async fn pick_cpp_files(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> PickedPathsJs {
        bridge::polygon::pick_cpp_files(this, labels).await
    }

    /// Opens the native folder picker for selecting an external tester directory.
    pub async fn pick_external_folder(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> PickedFolder {
        bridge::polygon::pick_external_folder(this, labels).await
    }

    /// Zero-pollution trial run of external `.cpp` files against `slug` off the UI thread.
    /// Returns typed `ExternalProblemReportJs` in `report` and Markdown in `markdown`.
    pub async fn run_external_problem_solutions(
        this: Instance<Self>,
        slug: String,
        files: Vec<String>,
        auto_build: bool,
    ) -> ExternalProblemReportResultJs {
        bridge::polygon::run_external_problem_solutions(this, slug, files, auto_build).await
    }

    /// Zero-pollution trial run of a single-directory or multi-tester directory against `contestId`
    /// off the UI thread. Returns typed `ExternalContestReportJs` + rendered Markdown.
    pub async fn run_external_contest_solutions(
        this: Instance<Self>,
        contest_id: String,
        dir: String,
        auto_build: bool,
    ) -> ExternalContestReportResultJs {
        bridge::polygon::run_external_contest_solutions(this, contest_id, dir, auto_build).await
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
        self.app
            .adopt_external_solution(slug, source_file, name, expect, tags, is_main)
    }

    /// Performs a read-only contest readiness audit across all problems in `contestId` off the
    /// UI thread (populating `xcpc-lint` counts per problem), returning typed
    /// `ContestAuditReportJs` + rendered Markdown.
    pub async fn audit_contest(this: Instance<Self>, contest_id: String) -> ContestAuditResultJs {
        bridge::polygon::audit_contest(this, contest_id).await
    }

    /// Opens the native save dialog and writes a Markdown report atomically off the UI thread.
    pub async fn save_markdown_report(
        this: Instance<Self>,
        suggested_name: String,
        content: String,
        labels: Option<DialogLabelsJs>,
    ) -> SaveReportResultJs {
        bridge::polygon::save_markdown_report(this, suggested_name, content, labels).await
    }

    // ---- Phase 4A: Training status, URL resolution, Plugins & OJ Sync ------------------

    /// Resolves an external OJ problem URL via enabled `oj_source` plugins and `oj_sync.db`.
    pub async fn resolve_problem_url(this: Instance<Self>, url: String) -> ResolvedProblemUrlJs {
        bridge::training::resolve_problem_url(this, url).await
    }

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
        self.app
            .create_problem_from_url(id, title, platform, source_id, url, tags, difficulty)
    }

    /// Returns all discovered plugins, subscribed repositories, and global sync settings.
    pub fn get_plugins_overview(&self) -> PluginsOverviewJs {
        self.app.get_plugins_overview()
    }

    /// Enables or disables a discovered plugin by ID.
    pub fn set_plugin_enabled(&self, id: String, enabled: bool) -> ActionResult {
        self.app.set_plugin_enabled(id, enabled)
    }

    /// Marks whether a plugin has an active desktop WebView login session.
    pub fn set_plugin_web_logged_in(&self, id: String, logged_in: bool) -> ActionResult {
        self.app.set_plugin_web_logged_in(id, logged_in)
    }

    /// Waits up to 1.5s for the next queued WebView proxy fetch request from a plugin.
    pub async fn next_web_fetch_request(this: Instance<Self>) -> Option<WebFetchRequestJs> {
        bridge::training::next_web_fetch_request(this).await
    }

    /// Completes a queued WebView proxy fetch request with the response from `<WebView>.evaluate`.
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_web_fetch_request(
        &self,
        id: String,
        ok: bool,
        status: u32,
        headers_json: String,
        body: String,
        body_base64: Option<String>,
        error: Option<String>,
    ) {
        xcpc_app::DesktopWebSessionBridge::global().resolve_request(
            &id,
            ok,
            status.min(u16::MAX as u32) as u16,
            &headers_json,
            body,
            body_base64,
            error,
        );
    }

    /// Explicitly trusts a plugin awaiting permission confirmation (`pendingTrust = false`).
    pub fn trust_plugin(&self, id: String) -> ActionResult {
        self.app.trust_plugin(id)
    }

    /// Trusts multiple installed plugins in a single batch confirmation (Phase 10.5 §4.3).
    pub fn trust_plugins_batch(&self, ids: Vec<String>) -> ActionResult {
        self.app.trust_plugins_batch(ids)
    }

    /// Re-scans `<dataDir>/plugins/` and returns the refreshed plugins overview.
    pub fn reload_plugins(&self) -> PluginsOverviewJs {
        self.app.reload_plugins()
    }

    /// Exports an embedded built-in plugin to `<dataDir>/plugins/<id>/` for local customization.
    pub fn export_builtin_plugin(&self, id: String) -> ExportPluginResultJs {
        self.app.export_builtin_plugin(id)
    }

    /// Opens a native folder or `.zip` picker (`kind`: `"dir" | "zip"`) and installs the plugin.
    pub async fn install_plugin_from_dialog(
        this: Instance<Self>,
        kind: String,
        labels: Option<DialogLabelsJs>,
    ) -> InstallPluginResultJs {
        bridge::plugins::install_plugin_from_dialog(this, kind, labels).await
    }

    /// Subscribes to a decentralized plugin repository (`index.json` URL).
    pub fn add_plugin_repo(&self, url: String) -> ActionResult {
        self.app.add_plugin_repo(url)
    }

    /// Unsubscribes from a decentralized plugin repository URL.
    pub fn remove_plugin_repo(&self, url: String) -> ActionResult {
        self.app.remove_plugin_repo(url)
    }

    /// Restores the official plugin repository subscription if it was removed.
    pub fn restore_official_plugin_repo(&self) -> ActionResult {
        self.app.restore_official_plugin_repo()
    }

    /// Returns the official plugin repository mirror configuration and effective mirror URL.
    pub fn get_official_plugin_repo_mirror(&self) -> OfficialRepoMirrorResultJs {
        self.app.get_official_plugin_repo_mirror()
    }

    /// Configures the official plugin repository mirror URL/prefix and preference order.
    pub fn set_official_plugin_repo_mirror(
        &self,
        mirror_url: Option<String>,
        prefer_mirror: bool,
    ) -> OfficialRepoMirrorResultJs {
        self.app
            .set_official_plugin_repo_mirror(mirror_url, prefer_mirror)
    }

    /// Fetches a decentralized plugin repository's `index.json` catalog off the UI thread.
    pub async fn fetch_plugin_repo_catalog(
        this: Instance<Self>,
        url: String,
    ) -> RepoCatalogResultJs {
        bridge::plugins::fetch_plugin_repo_catalog(this, url).await
    }

    /// Fetches all subscribed plugin repositories' catalogs off the UI thread, returning
    /// aggregated plugin entries alongside per-repository fetch errors.
    pub async fn fetch_all_plugin_repo_catalogs(this: Instance<Self>) -> PluginRepoCatalogJs {
        bridge::plugins::fetch_all_plugin_repo_catalogs(this).await
    }

    /// Downloads, verifies SHA-256, and installs a plugin from a decentralized repository.
    pub async fn install_plugin_from_repo(
        this: Instance<Self>,
        repo_url: String,
        plugin_id: String,
    ) -> InstallPluginResultJs {
        bridge::plugins::install_plugin_from_repo(this, repo_url, plugin_id).await
    }

    /// Sets (or clears when empty) the single OJ handle for `platform`.
    pub fn set_sync_handle(&self, platform: String, handle: String) -> ActionResult {
        self.app.set_sync_handle(platform, handle)
    }

    /// Toggles silent OJ auto-sync on application startup.
    pub fn set_auto_sync_on_startup(&self, enabled: bool) -> ActionResult {
        self.app.set_auto_sync_on_startup(enabled)
    }

    /// Stores (or deletes when empty) a plugin credential in the OS keyring.
    pub fn set_plugin_credential(
        &self,
        plugin_id: String,
        key: String,
        value: String,
    ) -> ActionResult {
        self.app.set_plugin_credential(plugin_id, key, value)
    }

    /// Runs a plugin's `verify(ctx)` action off the UI thread.
    /// When `handle` is provided, verifies that candidate handle without requiring it to be saved first.
    pub async fn verify_plugin(
        this: Instance<Self>,
        plugin_id: String,
        handle: Option<String>,
    ) -> VerifyPluginResultJs {
        bridge::plugins::verify_plugin(this, plugin_id, handle).await
    }

    /// Runs OJ sync in a background thread so the UI never blocks.
    pub async fn sync_oj(
        this: Instance<Self>,
        platform: Option<String>,
        full: bool,
    ) -> SyncReportJs {
        bridge::training::sync_oj(this, platform, full).await
    }

    /// Triggers silent startup auto-sync once per session in a background thread when
    /// enabled and at least one enabled `oj_source` plugin has a configured handle.
    pub async fn startup_sync_if_enabled(this: Instance<Self>) -> bool {
        bridge::training::startup_sync_if_enabled(this).await
    }

    // ---- Phase 4B: Training Dashboard, Contests Calendar, Submissions & Ingest ---------

    /// Computes the training dashboard analytics payload.
    pub fn training_dashboard(
        &self,
        window: Option<String>,
        heatmap_year: Option<i32>,
        tag_min_difficulty: Option<u32>,
    ) -> TrainingDashboardResultJs {
        self.app
            .training_dashboard(window, heatmap_year, tag_min_difficulty)
    }

    /// Computes the training dashboard analytics payload off the UI thread so switching to
    /// the Training space never blocks a frame on SQLite aggregation.
    pub async fn training_dashboard_async(
        this: Instance<Self>,
        window: Option<String>,
        heatmap_year: Option<i32>,
        tag_min_difficulty: Option<u32>,
    ) -> TrainingDashboardResultJs {
        bridge::training::training_dashboard_async(this, window, heatmap_year, tag_min_difficulty)
            .await
    }

    /// Computes full-history training progression off the UI thread so switching to
    /// the Progression tab never blocks a frame on SQLite / snippet scanning.
    pub async fn training_progression_async(
        this: Instance<Self>,
        preset: Option<String>,
    ) -> TrainingProgressionResultJs {
        bridge::training::training_progression_async(this, preset).await
    }

    /// Sets or clears a manual status override (`auto | learning | proficient`) for a skill node
    /// in `training/skill-states.toml` and returns the updated `TrainingProgression`.
    pub fn training_skill_set(
        &self,
        node_id: String,
        status: String,
    ) -> TrainingProgressionResultJs {
        self.app.training_skill_set(node_id, status)
    }

    /// Batch-updates manual status overrides (`auto | learning | proficient`) for all nodes in a
    /// skill domain inside `training/skill-states.toml` and returns the updated
    /// `TrainingProgression`.
    pub fn training_domain_skill_set(
        &self,
        domain_id: String,
        status: String,
    ) -> TrainingProgressionResultJs {
        self.app.training_domain_skill_set(domain_id, status)
    }

    /// Marks all currently unlocked achievements as seen in `oj_sync.db`.
    pub fn training_achievements_mark_seen(&self) -> ActionResult {
        self.app.training_achievements_mark_seen()
    }

    /// Toggles local AC status for a problem sheet item in `training/logs.jsonl` and returns updated progression.
    pub fn training_sheet_toggle_ac(
        &self,
        req: ToggleSheetItemAcRequestJs,
    ) -> TrainingProgressionResultJs {
        self.app.toggle_sheet_item_ac(req)
    }

    /// Creates a new editable workspace problem sheet (`training/sheets/<id>.toml`) and returns updated progression.
    pub fn training_sheet_create(
        &self,
        req: CreateWorkspaceSheetRequestJs,
    ) -> TrainingProgressionResultJs {
        self.app.create_workspace_problem_sheet(req)
    }

    /// Upserts a section inside a workspace problem sheet and returns updated progression.
    pub fn training_sheet_upsert_section(
        &self,
        sheet_id: String,
        section: ProblemSheetSectionInputJs,
    ) -> TrainingProgressionResultJs {
        self.app.upsert_workspace_sheet_section(sheet_id, section)
    }

    /// Adds a problem item to a section inside a workspace problem sheet and returns updated progression.
    pub fn training_sheet_add_item(
        &self,
        sheet_id: String,
        section_id: String,
        item: ProblemSheetItemInputJs,
    ) -> TrainingProgressionResultJs {
        self.app
            .add_workspace_sheet_item(sheet_id, section_id, item)
    }

    /// Queries aggregated upcoming / running (and optional finished) OJ contests.
    pub fn training_contests(
        &self,
        platform: Option<String>,
        include_finished: bool,
    ) -> TrainingContestsResultJs {
        self.app.training_contests(platform, include_finished)
    }

    /// Queries synced submissions (raw or deduplicated per problem), enriched with
    /// `library_problem_id` from the open workspace.
    pub fn training_submissions(
        &self,
        query: TrainingSubmissionsQueryJs,
    ) -> TrainingSubmissionsResultJs {
        self.app.training_submissions(query)
    }

    /// Returns typed metadata for all discovered `oj_source` plugins (`[difficulty]`, `[rating]`,
    /// `[oj]`), used to show native difficulty as a reference.
    pub fn oj_platforms_metadata(&self) -> OjPlatformsMetadataResultJs {
        self.app.oj_platforms_metadata()
    }

    /// Matches a raw difficulty value against a plugin `[difficulty]` spec using Rust Core rules.
    pub fn match_difficulty_tier(
        spec: DifficultySpecJs,
        raw_rating: i32,
    ) -> Option<DifficultyTierSpecJs> {
        xcpc_app::AppController::match_difficulty_tier(spec, raw_rating)
    }

    /// Matches a user/contest rating against a plugin `[rating]` spec using Rust Core rules.
    pub fn match_rating_tier(spec: RatingSpecJs, rating: i32) -> Option<RatingTierSpecJs> {
        xcpc_app::AppController::match_rating_tier(spec, rating)
    }

    /// Sets (or clears, with `null`) the self-rated difficulty (`1..=5`) of training keys
    /// (`codeforces:1999a`, `board:<contest>/<label>`) in `training/difficulty.toml`.
    pub fn set_training_difficulty(
        &self,
        keys: Vec<String>,
        difficulty: Option<u32>,
    ) -> ActionResult {
        self.app.set_training_difficulty(keys, difficulty)
    }

    /// Records a manual training log entry (workspace check-in or standalone) into
    /// `training/logs.jsonl`, optionally creating a linked library problem.
    pub fn training_log_record(&self, req: ManualLogRequestJs) -> ManualLogResultJs {
        self.app.training_log_record(req)
    }

    /// 笔记: the timeline (`{ query?, tag?, link?, limit? }`), tag counts and link names.
    pub fn notes_list(&self, req: Option<NotesListRequestJs>) -> NotesListResultJs {
        self.app.notes_list(req)
    }

    /// 笔记: async variant of `notes_list` so inspector panes never block the UI thread.
    pub async fn notes_list_async(
        this: Instance<Self>,
        req: Option<NotesListRequestJs>,
    ) -> NotesListResultJs {
        bridge::training::notes_list_async(this, req).await
    }

    /// 笔记: creates or rewrites a note (`{ id?, body, links?, pinned? }`).
    pub fn notes_write(&self, req: NoteWriteRequestJs) -> NoteMutationResultJs {
        self.app.notes_write(req)
    }

    /// 笔记: pins or unpins a note.
    pub fn notes_set_pinned(&self, id: String, pinned: bool) -> NoteMutationResultJs {
        self.app.notes_set_pinned(id, pinned)
    }

    /// 笔记: deletes a note.
    pub fn notes_delete(&self, id: String) -> ActionResult {
        self.app.notes_delete(id)
    }

    /// 笔记: how many notes link each object (`{ "<kind>:<target>": n, "contest:<id>": n }`).
    pub fn notes_link_counts(&self) -> NoteLinkCountsResultJs {
        self.app.notes_link_counts()
    }

    /// 笔记: the `@` picker's candidates for `query`, grouped by kind.
    pub fn notes_link_candidates(&self, query: String) -> NoteLinkCandidatesResultJs {
        self.app.notes_link_candidates(query)
    }

    /// 笔记: async variant of `notes_link_candidates` so `@` mention lookup never blocks the UI thread.
    pub async fn notes_link_candidates_async(
        this: Instance<Self>,
        query: String,
    ) -> NoteLinkCandidatesResultJs {
        bridge::training::notes_link_candidates_async(this, query).await
    }

    /// 笔记: saves a pasted image under `notes/assets/`, returning `assets/<name>`.
    pub fn notes_import_image(&self, ext: String, bytes: Vec<u8>) -> Result<String, JsError> {
        self.app
            .notes_import_image(ext, bytes)
            .map_err(JsError::Error)
    }

    /// 笔记: imports a local image or attachment into `notes/assets/`.
    pub fn notes_import_asset_file(&self, source_path: String) -> NoteAssetImportResultJs {
        self.app.notes_import_asset_file(source_path)
    }

    /// 笔记: opens a system file picker and imports the selected image/attachment into `notes/assets/`.
    pub async fn pick_and_import_note_asset(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> NoteAssetImportResultJs {
        bridge::training::pick_and_import_note_asset(this, labels).await
    }

    /// 笔记: renders arbitrary markdown (with KaTeX) for live split-pane preview.
    pub fn notes_render_markdown(&self, text: String) -> RenderDocResultJs {
        self.app.notes_render_markdown(text)
    }

    /// 笔记: an image a note shows (`assets/<name>`), as base64.
    pub fn notes_read_asset(&self, rel: String) -> WorkspaceAssetResultJs {
        self.app.notes_read_asset(rel)
    }

    /// 训练 → 做题: VP groups (status per problem) and loose problems.
    pub fn training_practice(&self) -> TrainingPracticeResultJs {
        self.app.training_practice()
    }

    /// Async variant of `training_practice` so large problem sets never block the UI thread.
    pub async fn training_practice_async(this: Instance<Self>) -> TrainingPracticeResultJs {
        bridge::training::training_practice_async(this).await
    }

    /// Async scoped binding lookup for a single board contest so opening a contest never blocks the UI thread.
    pub async fn training_contest_binding_async(
        this: Instance<Self>,
        contest_id: String,
    ) -> TrainingContestBindingResultJs {
        bridge::training::training_contest_binding_async(this, contest_id).await
    }

    /// Sets a 做题 problem's status by key (`board:<contest>/<label>` or a loose problem's key).
    pub fn training_practice_set_status(&self, key: String, status: String) -> ActionResult {
        self.app.training_practice_set_status(key, status)
    }

    /// Edits the custom 做题 groups (`{ op: create|rename|delete|move, … }`) → `{ groups }`.
    pub fn training_practice_groups_edit(
        &self,
        req: PracticeGroupsEditJs,
    ) -> PracticeGroupsResultJs {
        self.app.training_practice_groups_edit(req)
    }

    /// Binds a VP'd contest to an OJ contest URL (empty URL unbinds).
    pub fn training_bind_contest(&self, contest_id: String, url: String) -> BindContestResultJs {
        self.app.training_bind_contest(contest_id, url)
    }

    /// Binds one VP problem to an OJ problem URL by hand (empty URL drops it).
    pub fn training_bind_problem(
        &self,
        contest_id: String,
        label: String,
        url: String,
    ) -> BindProblemResultJs {
        self.app.training_bind_problem(contest_id, label, url)
    }

    // ---- Phase 11C: practice workbench & Competitive Companion receiver ---------------

    /// 设置 → 做题: `{ config, root }`.
    pub fn practice_settings(&self) -> PracticeSettingsResultJs {
        self.app.practice_settings()
    }

    /// Saves the practice settings (`PracticeConfigJs`) and re-syncs the receiver.
    pub fn set_practice_settings(&self, config: PracticeConfigJs) -> PracticeSettingsResultJs {
        self.app.set_practice_settings(config)
    }

    /// Starts / stops the receiver to match the settings; `{ running, ports }`.
    pub fn companion_sync(&self) -> CompanionStatusJs {
        self.app.companion_sync()
    }

    /// Long-polls the receiver's next event, or `null` after ~25 s of quiet.
    pub async fn next_companion_event(this: Instance<Self>) -> Option<CompanionEventJs> {
        bridge::practice::next_companion_event(this).await
    }

    /// 训练 → 做题 → 本地: `{ root, problems }`.
    pub fn practice_local_list(&self) -> LocalPracticeListResultJs {
        self.app.practice_local_list()
    }

    /// Opens (creating on first use) a practice directory: `{ target, title?, url? }`.
    pub fn practice_open(&self, req: PracticeOpenRequestJs) -> BenchDetailResultJs {
        self.app.practice_open(req)
    }

    /// The workbench's detail for one directory.
    pub fn practice_detail(&self, dir: String) -> BenchDetailResultJs {
        self.app.practice_detail(dir)
    }

    /// Read-only source preview (capped at 128 KiB) for a practice problem directory.
    pub fn practice_read_source(&self, dir: String) -> PracticeSourcePreviewResultJs {
        self.app.practice_read_source(dir)
    }

    /// 「添加题目」: a problem link or a title → `{ dir, logKey }` (folder made, recorded as 待做).
    pub fn practice_new(&self, input: String) -> PracticeNewResultJs {
        self.app.practice_new(input)
    }

    /// Previews contest / single / VP path templates, source filename, and platform aliases.
    pub fn practice_path_preview(
        &self,
        req: PracticePathPreviewRequestJs,
    ) -> PracticePathPreviewResultJs {
        self.app.practice_path_preview(req)
    }

    /// Writes a sample (`name` null → next `NN`); returns the refreshed detail.
    pub fn practice_save_sample(
        &self,
        dir: String,
        name: Option<String>,
        input: String,
        expected: String,
    ) -> BenchDetailResultJs {
        self.app.practice_save_sample(dir, name, input, expected)
    }

    /// Deletes a sample; returns the refreshed detail.
    pub fn practice_delete_sample(&self, dir: String, name: String) -> BenchDetailResultJs {
        self.app.practice_delete_sample(dir, name)
    }

    /// Patches `meta.toml` (`checker`, limits, `elapsedSeconds`).
    pub fn practice_update_meta(
        &self,
        dir: String,
        patch: PracticeMetaPatchJs,
    ) -> PracticeMetaResultJs {
        self.app.practice_update_meta(dir, patch)
    }

    /// `main.cpp`'s modification stamp (`""` when missing).
    pub fn practice_source_stamp(&self, dir: String) -> String {
        self.app.practice_source_stamp(dir)
    }

    /// Stops the running sample judge; the run resolves with code `cancelled`.
    pub fn practice_run_cancel(&self) {
        self.app.practice_run_cancel();
    }

    /// Sample cases or stress seeds the running judge has finished (0 when idle).
    pub fn practice_run_progress(&self) -> u32 {
        self.app.practice_run_progress()
    }

    /// Atomically scaffolds missing `stress/brute.cpp` and `stress/gen.cpp` starter files.
    pub fn practice_stress_init(&self, dir: String) -> BenchDetailResultJs {
        self.app.practice_stress_init(dir)
    }

    /// Atomically saves a stress counterexample into `samples/` and returns the refreshed detail.
    pub fn practice_save_stress_sample(
        &self,
        dir: String,
        input: String,
        expected: String,
    ) -> BenchDetailResultJs {
        self.app.practice_save_stress_sample(dir, input, expected)
    }

    /// Runs 3-file practice stress testing off the UI thread.
    pub async fn practice_stress_async(
        this: Instance<Self>,
        dir: String,
        opts: Option<PracticeStressOptionsJs>,
    ) -> PracticeStressResultJs {
        bridge::practice::practice_stress_async(this, dir, opts).await
    }

    /// 复制代码 off the UI thread: `main.cpp` as one file, expanding the snippets it uses and
    /// compiling once to make sure (`{ code, allSnippets, snippets }`).
    pub async fn practice_bundle_async(
        this: Instance<Self>,
        dir: String,
    ) -> PracticeBundleResultJs {
        bridge::practice::practice_bundle_async(this, dir).await
    }

    /// Opens `main.cpp` (or `file`) in the configured external editor.
    pub fn practice_open_editor(
        &self,
        dir: String,
        file: Option<String>,
    ) -> PracticeOpenEditorResultJs {
        self.app.practice_open_editor(dir, file)
    }

    /// Records the problem status (`todo` / `attempted` / `ac`) in 做题.
    pub fn practice_mark(&self, dir: String, status: String) -> PracticeMarkResultJs {
        self.app.practice_mark(dir, status)
    }

    /// Opens the `main.cpp` template file in the editor (creating it from the current one).
    pub fn practice_template_edit(&self) -> PracticeOpenEditorResultJs {
        self.app.practice_template_edit()
    }

    /// Goes back to the built-in `main.cpp` template; returns the refreshed settings.
    pub fn practice_template_reset(&self) -> PracticeSettingsResultJs {
        self.app.practice_template_reset()
    }

    /// Compiles `main.cpp` and runs every sample off the UI thread.
    pub async fn practice_run_async(
        this: Instance<Self>,
        dir: String,
        sanitize: bool,
    ) -> PracticeRunResultJs {
        bridge::practice::practice_run_async(this, dir, sanitize).await
    }

    /// Waits off the UI thread until `main.cpp`'s stamp differs from `stamp` (a save), or
    /// `timeout_ms` passes; returns the current stamp.
    pub async fn practice_wait_source_change(
        this: Instance<Self>,
        dir: String,
        stamp: String,
        timeout_ms: u32,
    ) -> String {
        bridge::practice::practice_wait_source_change(this, dir, stamp, timeout_ms).await
    }

    /// Imports unsolved problems of a recent official OJ contest as an upsolve group (Phase 10.5 §2.2).
    pub fn training_import_contest_upsolve(
        &self,
        platform: String,
        contest_id: String,
        contest_name: Option<String>,
    ) -> ImportContestUpsolveResultJs {
        self.app
            .training_import_contest_upsolve(platform, contest_id, contest_name)
    }

    /// Lists recent official OJ contests with per-problem upsolve status.
    pub fn training_recent_official_contests(
        &self,
        limit: Option<u32>,
    ) -> RecentOfficialContestsResultJs {
        self.app.training_recent_official_contests(limit)
    }

    /// Opens an external `http://` or `https://` URL in the user's default browser.
    pub fn open_external_url(url: String) -> ActionResult {
        xcpc_app::AppController::open_external_url(url)
    }

    // ---- Phase 4C: Toolbox, Plugin UI SDK, Commands & Importer/Exporter ----------------

    /// Lists all enabled `tool` plugins and their declared headless tools.
    pub fn plugin_list_tools(&self) -> PluginToolsListResultJs {
        self.app.plugin_list_tools()
    }

    /// Executes a headless plugin tool action `runTool(toolId, inputs, ctx)` off the UI thread.
    pub async fn plugin_run_tool(
        this: Instance<Self>,
        plugin_id: String,
        tool_id: String,
        inputs_json: String,
    ) -> JsonReportResultJs {
        bridge::plugins::plugin_run_tool(this, plugin_id, tool_id, inputs_json).await
    }

    /// Loads the pure-Web HTML entry (`ui.html`) for an enabled, trusted UI plugin.
    pub fn load_plugin_ui_html(&self, plugin_id: String) -> PluginUiHtmlJs {
        self.app.load_plugin_ui_html(plugin_id)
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
        self.app
            .plugin_workspace_query(plugin_id, method, args_json)
    }

    /// Returns the user's bound OJ accounts (platform, handle, cached rating/rank) for an
    /// enabled, trusted plugin. Exposes no credentials or private submission data.
    pub fn plugin_list_oj_accounts(&self, plugin_id: String) -> PluginWorkspaceResultJs {
        self.app.plugin_list_oj_accounts(plugin_id)
    }

    /// Renders an SVG string to a PNG image (base64-encoded) via `resvg` + `tiny-skia`.
    pub fn plugin_render_svg_png(svg: String, scale: Option<f64>) -> PluginRenderPngResultJs {
        xcpc_app::AppController::plugin_render_svg_png(svg, scale)
    }

    /// Renders an untrusted Typst snippet off the UI thread for an enabled, trusted plugin.
    pub async fn plugin_render_typst(
        this: Instance<Self>,
        plugin_id: String,
        source: String,
        opts_json: Option<String>,
    ) -> PluginWorkspaceResultJs {
        bridge::plugins::plugin_render_typst(this, plugin_id, source, opts_json).await
    }

    /// Converts LaTeX math via MiTeX and renders it off the UI thread for an enabled, trusted plugin.
    pub async fn plugin_render_math(
        this: Instance<Self>,
        plugin_id: String,
        latex: String,
        opts_json: Option<String>,
    ) -> PluginWorkspaceResultJs {
        bridge::plugins::plugin_render_math(this, plugin_id, latex, opts_json).await
    }

    /// Opens a native save dialog and atomically writes an arbitrary base64-encoded binary file
    /// (up to 50 MiB decoded) for `window.xcpc.files.saveBinary(...)`.
    pub async fn plugin_save_binary_dialog(
        base64_data: String,
        default_name: String,
        title: Option<String>,
        extensions: Option<Vec<String>>,
    ) -> SaveReportResultJs {
        bridge::plugins::plugin_save_binary_dialog(base64_data, default_name, title, extensions)
            .await
    }

    /// Opens a native save dialog and atomically writes a base64-encoded PNG file.
    pub async fn plugin_save_png_dialog(
        png_base64: String,
        default_name: String,
        labels: Option<DialogLabelsJs>,
    ) -> SaveReportResultJs {
        bridge::plugins::plugin_save_png_dialog(png_base64, default_name, labels).await
    }

    /// Writes a PNG image (raw base64 or `data:image/png;base64,...`) to the native
    /// clipboard as both `CF_DIB` and `"PNG"` on Windows; returns `unsupported_platform`
    /// elsewhere so JS falls back to NSH's built-in `Clipboard.writeImage`.
    pub async fn plugin_write_clipboard_image(png_src: String) -> ActionResult {
        bridge::plugins::plugin_write_clipboard_image(png_src).await
    }

    /// Opens a native save dialog and atomically writes a UTF-8 text file (e.g. SVG / Markdown).
    pub async fn plugin_save_text_dialog(
        text: String,
        default_name: String,
        labels: Option<DialogLabelsJs>,
    ) -> SaveReportResultJs {
        bridge::plugins::plugin_save_text_dialog(text, default_name, labels).await
    }

    /// Lists commands registered by enabled plugins matching `context` (`"global" | "problem" | "contest"`).
    pub fn plugin_list_commands(&self, context: Option<String>) -> PluginCommandsListResultJs {
        self.app.plugin_list_commands(context)
    }

    /// Synchronously reads a key from the plugin's persistent KV store (`<dataDir>/plugin_kv/<id>.json`).
    pub fn plugin_kv_get(&self, plugin_id: String, key: String) -> PluginKvResultJs {
        self.app.plugin_kv_get(plugin_id, key)
    }

    /// Synchronously writes a JSON-encoded value into the plugin's persistent KV store.
    pub fn plugin_kv_set(
        &self,
        plugin_id: String,
        key: String,
        value_json: String,
    ) -> ActionResult {
        self.app.plugin_kv_set(plugin_id, key, value_json)
    }

    /// Synchronously removes a key from the plugin's persistent KV store.
    pub fn plugin_kv_remove(&self, plugin_id: String, key: String) -> ActionResult {
        self.app.plugin_kv_remove(plugin_id, key)
    }

    /// Uninstalls a locally installed plugin, unlinks a dev-linked plugin (never deleting source dir),
    /// or reverts a local override back to the built-in version.
    pub fn uninstall_plugin(&self, id: String) -> InstallPluginResultJs {
        self.app.uninstall_plugin(id)
    }

    /// Prompts the user to pick a single local file (up to 16 MiB) and returns its UTF-8 text (when valid)
    /// and base64 bytes for `sdk.pickFile(...)`.
    pub async fn plugin_pick_file_dialog(
        extensions: Option<Vec<String>>,
        title: Option<String>,
    ) -> PluginPickFileResultJs {
        bridge::plugins::plugin_pick_file_dialog(extensions, title).await
    }

    /// Prompts the user to pick one or more local files (default 10 MiB/file, 30 MiB total)
    /// and returns their filenames, optional UTF-8 text, and base64 bytes for `files.pickFiles`.
    pub async fn plugin_pick_files_dialog(
        extensions: Option<Vec<String>>,
        title: Option<String>,
        multiple: Option<bool>,
        max_bytes: Option<u32>,
    ) -> PluginPickFilesResultJs {
        bridge::plugins::plugin_pick_files_dialog(extensions, title, multiple, max_bytes).await
    }

    /// Long-polling async notification when plugin files (`manifest.toml`, `index.js`, `ui.html`,
    /// `ui.js`, or `plugin_links.json`) change in `<dataDir>/plugins/` or any registered linked target dir.
    pub async fn next_plugin_change(this: Instance<Self>) -> PluginWatchEventJs {
        bridge::plugins::next_plugin_change(this).await
    }

    /// Runs a plugin command `runCommand(commandId, ctx)` off the UI thread.
    pub async fn plugin_run_command(
        this: Instance<Self>,
        plugin_id: String,
        command_id: String,
        context_payload_json: String,
    ) -> JsonReportResultJs {
        bridge::plugins::plugin_run_command(this, plugin_id, command_id, context_payload_json).await
    }

    /// Lists all importers declared by enabled plugins.
    pub fn plugin_list_importers(&self) -> PluginImportersListResultJs {
        self.app.plugin_list_importers()
    }

    /// Picks file(s) via the native dialog, runs a plugin importer, and atomically applies the draft.
    pub async fn plugin_run_importer(
        this: Instance<Self>,
        plugin_id: String,
        importer_id: String,
        labels: Option<DialogLabelsJs>,
    ) -> JsonReportResultJs {
        bridge::plugins::plugin_run_importer(this, plugin_id, importer_id, labels).await
    }

    /// Lists all exporters declared by enabled plugins.
    pub fn plugin_list_exporters(&self) -> PluginExportersListResultJs {
        self.app.plugin_list_exporters()
    }

    /// Runs a plugin exporter for a problem or contest and atomically writes output under `build/exports/`.
    pub async fn plugin_run_exporter(
        this: Instance<Self>,
        plugin_id: String,
        exporter_id: String,
        kind: String,
        id: String,
    ) -> JsonReportResultJs {
        bridge::plugins::plugin_run_exporter(this, plugin_id, exporter_id, kind, id).await
    }

    // ---- Phase 5: Algorithm Snippets, Bundler & Living TRDs ----------------------------

    /// Lists all workspace snippets with verification status, reverse dependencies, and tags.
    pub fn list_snippets(&self) -> SnippetListResultJs {
        self.app.list_snippets()
    }

    /// Loads one snippet's full detail, verification status, and last cached report.
    pub fn load_snippet(&self, slug: String) -> SnippetDetailResultJs {
        self.app.load_snippet(slug)
    }

    /// Creates a new snippet under `snippets/<slug>/`.
    pub fn create_snippet(
        &self,
        slug: String,
        meta: SnippetMetaJs,
        code: Option<String>,
        notes: Option<String>,
    ) -> ActionResult {
        self.app.create_snippet(slug, meta, code, notes)
    }

    /// Suggests a unique ASCII slug for a `"snippet"` or `"problem"` title (Chinese -> pinyin).
    pub fn suggest_slug(&self, title: String, kind: String) -> String {
        self.app.suggest_slug(title, kind)
    }

    /// Returns the Core platform display table (full & short names).
    pub fn platform_display_table(&self) -> PlatformDisplayTableResultJs {
        self.app.platform_display_table()
    }

    /// Partially updates `snippets/<slug>/snippet.toml` via `toml_edit`.
    pub fn update_snippet_meta(&self, slug: String, patch: SnippetMetaPatchJs) -> ActionResult {
        self.app.update_snippet_meta(slug, patch)
    }

    /// Atomically writes a single file inside `snippets/<slug>/` (`code.hpp`, `notes.md`,
    /// `test.cpp`, `verify_*.cpp`, etc.).
    pub fn write_snippet_file(
        &self,
        slug: String,
        file_name: String,
        content: String,
    ) -> ActionResult {
        self.app.write_snippet_file(slug, file_name, content)
    }

    /// Deletes `snippets/<slug>/`.
    pub fn delete_snippet(&self, slug: String) -> ActionResult {
        self.app.delete_snippet(slug)
    }

    /// Starts background verification (`mode`: `"single" | "cascade" | "all"`).
    pub fn start_snippet_verify(
        &self,
        mode: String,
        slug: Option<String>,
        force: bool,
    ) -> ActionResult {
        self.app.start_snippet_verify(mode, slug, force)
    }

    /// Returns the current background snippet verification status and reports.
    pub fn snippet_verify_status(&self) -> SnippetVerifyJobResultJs {
        self.app.snippet_verify_status()
    }

    /// Persists Library Checker mirror URL and local repository path in `prefs.json`.
    pub fn set_library_checker_config(
        &self,
        mirror_url: Option<String>,
        local_repo_path: Option<String>,
    ) -> ActionResult {
        self.app
            .set_library_checker_config(mirror_url, local_repo_path)
    }

    /// Expands a workspace snippet and all its transitive local `#include`s into one C++ file.
    pub fn bundle_snippet(&self, slug: String, compact: bool) -> BundleSnippetResultJs {
        self.app.bundle_snippet(slug, compact)
    }

    /// Lists all workspace TRD summaries.
    pub fn list_trds(&self) -> TrdListResultJs {
        self.app.list_trds()
    }

    /// Loads one TRD's detail, preflight issues, and local template schema.
    pub fn load_trd(&self, id: String) -> TrdDetailResultJs {
        self.app.load_trd(id)
    }

    /// Creates or replaces a TRD's chapters and optional metadata patch.
    pub fn compose_trd(
        &self,
        id: String,
        chapters: Vec<TrdChapterJs>,
        meta_patch: Option<TrdMetaPatchJs>,
    ) -> ActionResult {
        self.app.compose_trd(id, chapters, meta_patch)
    }

    /// Partially updates `trds/<id>/trd.toml` metadata via `toml_edit`.
    pub fn update_trd_meta(&self, id: String, patch: TrdMetaPatchJs) -> ActionResult {
        self.app.update_trd_meta(id, patch)
    }

    /// Deletes an unfrozen, unarchived TRD directory.
    pub fn delete_trd(&self, id: String) -> ActionResult {
        self.app.delete_trd(id)
    }

    /// Archives or unarchives a TRD.
    pub fn set_trd_archived(&self, id: String, archived: bool) -> ActionResult {
        self.app.set_trd_archived(id, archived)
    }

    /// Compiles and exports `trds/<id>/` to PDF off the UI thread.
    pub async fn export_trd_pdf(this: Instance<Self>, id: String) -> WorkspaceFile {
        bridge::snippets::export_trd_pdf(this, id).await
    }

    /// Checks whether the default exported PDF for `trds/<id>/` exists on disk.
    pub fn trd_export_status(&self, id: String) -> PdfFreshnessJs {
        self.app.trd_export_status(id)
    }

    /// Freezes (finalizes) a TRD snapshot with its compiled PDF off the UI thread.
    pub async fn freeze_trd(this: Instance<Self>, id: String, strict: bool) -> FreezeTrdResultJs {
        bridge::snippets::freeze_trd(this, id, strict).await
    }

    /// Computes the diff between a frozen TRD's snapshot and live workspace snippets.
    pub fn diff_trd_for_unfreeze(&self, id: String) -> TrdUnfreezeDiffResultJs {
        self.app.diff_trd_for_unfreeze(id)
    }

    /// Unfreezes (reopens) a frozen TRD for live editing.
    pub fn unfreeze_trd(&self, id: String) -> ActionResult {
        self.app.unfreeze_trd(id)
    }

    /// Lists TRD templates (`TemplateKind::Trd`), TRD presets, and loaded font families.
    pub fn list_trd_templates_json(&self) -> String {
        self.app.list_trd_templates_json()
    }

    // ── Phase 9A: Info Hub ──────────────────────────────────────────────────

    /// Lists configured native and plugin information sources.
    pub fn info_list_sources(
        &self,
        kind: Option<String>,
        enabled_only: bool,
    ) -> InfoSourcesResultJs {
        self.app.info_list_sources(kind, enabled_only)
    }

    /// Adds a native RSS/Atom/JSON Feed URL source.
    pub fn info_add_feed_source(
        &self,
        url: String,
        name: Option<String>,
        ttl_seconds: Option<u32>,
    ) -> InfoSourceResultJs {
        self.app
            .info_add_feed_source(url, name, ttl_seconds.map(i64::from))
    }

    /// Adds a remote or local navigation directory manifest source (TOML/JSON).
    pub fn info_add_nav_source(
        &self,
        url_or_path: String,
        name: Option<String>,
        ttl_seconds: Option<u32>,
    ) -> InfoSourceResultJs {
        self.app
            .info_add_nav_source(url_or_path, name, ttl_seconds.map(i64::from))
    }

    /// Updates a source's display name, refresh interval, or enabled flag.
    pub fn info_update_source(
        &self,
        id: String,
        name: Option<String>,
        ttl_seconds: Option<u32>,
        enabled: Option<bool>,
    ) -> InfoSourceResultJs {
        self.app
            .info_update_source(id, name, ttl_seconds.map(i64::from), enabled)
    }

    /// Updates a dynamic feed source's query-time keyword filter.
    pub fn info_set_source_filter(
        &self,
        id: String,
        exclude_keywords: Vec<String>,
        include_keywords: Vec<String>,
    ) -> InfoSourceResultJs {
        self.app
            .info_set_source_filter(id, exclude_keywords, include_keywords)
    }

    /// Removes a native information source by ID.
    pub fn info_remove_source(&self, id: String) -> ActionResult {
        self.app.info_remove_source(id)
    }

    /// Synchronizes one or all information sources on a background thread without blocking UI.
    pub async fn info_sync_async(
        this: Instance<Self>,
        source_id: Option<String>,
        force: bool,
    ) -> InfoSyncResultsJs {
        bridge::info::info_sync_async(this, source_id, force).await
    }

    /// Lists cached dynamic feed item summaries matching optional filters.
    pub fn info_list_items(
        &self,
        source_id: Option<String>,
        unread_only: bool,
        starred_only: bool,
        query: Option<String>,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> InfoItemsResultJs {
        self.app
            .info_list_items(source_id, unread_only, starred_only, query, limit, offset)
    }

    /// Loads one feed item with its body built for the reader (`{ item, render }`), off the UI
    /// thread: the reader keeps the previous article until this one is ready.
    pub async fn info_render_item_async(
        this: Instance<Self>,
        id: String,
    ) -> InfoRenderedItemResultJs {
        bridge::info::info_render_item_async(this, id).await
    }

    /// Marks one feed item as read or unread.
    pub fn info_mark_item_read(&self, id: String, is_read: bool) -> ActionResult {
        self.app.info_mark_item_read(id, is_read)
    }

    /// Marks all feed items (optionally scoped to one source) as read.
    pub fn info_mark_all_read(&self, source_id: Option<String>) -> InfoMarkAllReadResultJs {
        self.app.info_mark_all_read(source_id)
    }

    /// Sets the starred state of a feed item explicitly.
    pub fn info_set_item_star(&self, id: String, is_starred: bool) -> ActionResult {
        self.app.info_set_item_star(id, is_starred)
    }

    /// Lists aggregated navigation categories, entries, and pinned items.
    pub fn info_list_nav(
        &self,
        category: Option<String>,
        query: Option<String>,
        pinned_only: bool,
    ) -> InfoNavListResultJs {
        self.app.info_list_nav(category, query, pinned_only)
    }

    /// Cached site icons for navigation entries and feed sources, without network access.
    /// Keys are page URLs, or `img:<url>` for an explicit icon image.
    pub fn info_icons_cached(&self, keys: Vec<String>) -> InfoIconsResultJs {
        self.app.info_icons_cached(keys)
    }

    /// Fetches missing or stale site icons on a background thread (straight from each site).
    pub async fn info_icons_resolve_async(
        this: Instance<Self>,
        keys: Vec<String>,
    ) -> InfoIconsResultJs {
        bridge::info::info_icons_resolve_async(this, keys).await
    }

    /// Adds a personal custom navigation link or directory item.
    pub fn info_add_custom_nav(&self, input: CustomNavInputJs) -> CustomNavEntryResultJs {
        self.app.info_add_custom_nav(input)
    }

    /// Updates a personal custom navigation link or directory item.
    pub fn info_update_custom_nav(
        &self,
        id: String,
        patch: CustomNavPatchJs,
    ) -> CustomNavEntryResultJs {
        self.app.info_update_custom_nav(id, patch)
    }

    /// Removes a personal custom navigation link.
    pub fn info_remove_custom_nav(&self, id: String) -> ActionResult {
        self.app.info_remove_custom_nav(id)
    }

    /// Pins a navigation entry (native, plugin, or custom) to the top section.
    pub fn info_pin_nav(&self, entry_id: String) -> ActionResult {
        self.app.info_pin_nav(entry_id)
    }

    /// Unpins a navigation entry.
    pub fn info_unpin_nav(&self, entry_id: String) -> ActionResult {
        self.app.info_unpin_nav(entry_id)
    }

    /// Prompts for a local OPML/XML file (up to 2 MiB) and imports its feed sources.
    pub async fn info_import_opml_dialog(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> InfoOpmlImportResultJs {
        bridge::info::info_import_opml_dialog(this, labels).await
    }

    /// Exports native feed subscriptions to an OPML 2.0 file chosen via system save dialog.
    pub async fn info_export_opml_dialog(
        this: Instance<Self>,
        title: Option<String>,
        default_name: Option<String>,
        labels: Option<DialogLabelsJs>,
    ) -> ActionResult {
        bridge::info::info_export_opml_dialog(this, title, default_name, labels).await
    }

    // ── Phase 9B: Boards & Local VP ─────────────────────────────────────────

    /// Adds a native remote board source (`xcpcio` | `clics` | `srk`; auto-detected when `kind` is `None`).
    pub fn info_add_board_source(
        &self,
        url: String,
        kind: Option<String>,
        name: Option<String>,
        ttl_seconds: Option<u32>,
    ) -> InfoSourceResultJs {
        self.app
            .info_add_board_source(url, kind, name, ttl_seconds.map(i64::from))
    }

    /// Prompts for a local board file (`.srk.json` / `.json` / `.zip`) or directory and imports it
    /// on a background thread.
    pub async fn info_import_local_board_dialog(
        this: Instance<Self>,
        pick_folder: bool,
        labels: Option<DialogLabelsJs>,
    ) -> BoardContestSummaryResultJs {
        bridge::info::info_import_local_board_dialog(this, pick_folder, labels).await
    }

    /// Clears all cached board contest payloads without touching VP session history.
    pub fn info_clear_board_cache(&self) -> BoardCacheClearResultJs {
        self.app.info_clear_board_cache()
    }

    /// Lists indexed board contests with optional filters.
    #[allow(clippy::too_many_arguments)]
    pub fn info_list_boards(
        &self,
        source_id: Option<String>,
        query: Option<String>,
        year: Option<i32>,
        category: Option<String>,
        cached_only: bool,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> BoardContestsResultJs {
        self.app
            .info_list_boards(source_id, query, year, category, cached_only, limit, offset)
    }

    /// Lists indexed board contests pre-paired with warmups and grouped into canonical taxonomy tabs.
    #[allow(clippy::too_many_arguments)]
    pub fn info_list_board_directory(
        &self,
        source_id: Option<String>,
        query: Option<String>,
        year: Option<i32>,
        category: Option<String>,
        cached_only: bool,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> BoardDirectoryResultJs {
        bridge::info::info_list_board_directory(
            self,
            source_id,
            query,
            year,
            category,
            cached_only,
            limit,
            offset,
        )
    }

    /// Recomputes standings for a contest on a background thread (lazily fetches uncached data).
    #[allow(clippy::too_many_arguments)]
    pub async fn info_get_board_standings_async(
        this: Instance<Self>,
        contest_id: String,
        cutoff_seconds: Option<u32>,
        apply_freeze: bool,
        rule_set: Option<String>,
        group_filter: Option<String>,
        team_query: Option<String>,
        org_query: Option<String>,
    ) -> BoardStandingsResultJs {
        bridge::info::info_get_board_standings_async(
            this,
            contest_id,
            cutoff_seconds,
            apply_freeze,
            rule_set,
            group_filter,
            team_query,
            org_query,
        )
        .await
    }

    /// Returns a single team's chronological submission timeline on a background thread.
    pub async fn info_get_board_team_timeline_async(
        this: Instance<Self>,
        contest_id: String,
        team_id: String,
        cutoff_seconds: Option<u32>,
        apply_freeze: bool,
    ) -> BoardTeamTimelineResultJs {
        bridge::info::info_get_board_team_timeline_async(
            this,
            contest_id,
            team_id,
            cutoff_seconds,
            apply_freeze,
        )
        .await
    }

    /// Starts a new local Virtual Participation (VP) session.
    pub fn info_start_vp(&self, input: VpStartInputJs) -> VpSessionResultJs {
        self.app.info_start_vp(input)
    }

    /// Fetches a single VP session by ID.
    pub fn info_get_vp_session(&self, session_id: String) -> VpSessionResultJs {
        self.app.info_get_vp_session(session_id)
    }

    /// Lists persisted VP sessions, optionally filtered by `contest_id` and `limit`.
    pub fn info_list_vp_sessions(
        &self,
        contest_id: Option<String>,
        limit: Option<u32>,
    ) -> VpSessionsResultJs {
        self.app.info_list_vp_sessions(contest_id, limit)
    }

    /// Lists all recorded runs (manual + OJ-synced) for a VP session.
    pub fn info_list_vp_runs(&self, session_id: String) -> VpRunsResultJs {
        self.app.info_list_vp_runs(session_id)
    }

    /// Updates a VP session's accumulated elapsed timer in seconds.
    pub fn info_update_vp_elapsed(
        &self,
        session_id: String,
        elapsed_seconds: u32,
    ) -> VpSessionResultJs {
        self.app
            .info_update_vp_elapsed(session_id, u64::from(elapsed_seconds))
    }

    /// Updates a VP session's settings.
    pub fn info_update_vp_settings(
        &self,
        session_id: String,
        patch: VpSettingsPatchJs,
    ) -> VpSessionResultJs {
        self.app.info_update_vp_settings(session_id, patch)
    }

    /// Adds a manual submission run to a VP session.
    pub fn info_add_vp_run(&self, session_id: String, input: VpAddRunInputJs) -> VpRunResultJs {
        self.app.info_add_vp_run(session_id, input)
    }

    /// Updates an existing VP run.
    pub fn info_update_vp_run(&self, run_id: String, patch: VpUpdateRunPatchJs) -> VpRunResultJs {
        self.app.info_update_vp_run(run_id, patch)
    }

    /// Deletes a VP run by ID.
    pub fn info_delete_vp_run(&self, session_id: String, run_id: String) -> ActionResult {
        self.app.info_delete_vp_run(session_id, run_id)
    }

    /// Recomputes live (or finished) standings for a VP session on a background thread.
    pub async fn info_compute_vp_standings_async(
        this: Instance<Self>,
        session_id: String,
        group_filter: Option<String>,
        team_query: Option<String>,
        org_query: Option<String>,
    ) -> BoardStandingsResultJs {
        bridge::info::info_compute_vp_standings_async(
            this,
            session_id,
            group_filter,
            team_query,
            org_query,
        )
        .await
    }

    /// Finishes a VP session on a background thread, locking final rank/medal and upsolve list.
    pub async fn info_finish_vp_async(
        this: Instance<Self>,
        session_id: String,
        elapsed_seconds: Option<u32>,
    ) -> VpFinishSummaryResultJs {
        bridge::info::info_finish_vp_async(this, session_id, elapsed_seconds).await
    }

    /// Deletes a VP session and its runs.
    pub fn info_delete_vp_session(&self, session_id: String) -> ActionResult {
        self.app.info_delete_vp_session(session_id)
    }

    // ── Phase 9C: Offline Algorithm Wiki & Knowledge Packs ───────────────────

    /// Lists all mounted local directories, imported `.kpack.tar.zst` archives, and plugin wiki packs.
    pub fn info_wiki_list_packs(&self) -> WikiPacksResultJs {
        self.app.info_wiki_list_packs()
    }

    /// Mounts a local Markdown / MkDocs / Git checkout directory directly (zero-copy) and indexes it.
    pub fn info_wiki_mount_local(
        &self,
        path: String,
        name: Option<String>,
    ) -> WikiPackActionResultJs {
        self.app.info_wiki_mount_local(path, name)
    }

    /// Prompts for a local wiki directory (e.g. OI-wiki, CP-Algorithms, or personal notes)
    /// and mounts/indexes it on a background thread.
    pub async fn info_wiki_mount_local_dialog(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> WikiPackActionResultJs {
        bridge::info::info_wiki_mount_local_dialog(this, labels).await
    }

    /// Progress of the wiki sync running now: `{ active, done, total }` (polled by the toast).
    pub fn info_wiki_progress(&self) -> WikiProgressJs {
        self.app.info_wiki_progress()
    }

    /// Prompts for the new location of a wiki pack whose folder moved, then re-points and syncs it
    /// on a background thread (the pack keeps its id, documents and notes).
    pub async fn info_wiki_relocate_pack_dialog(
        this: Instance<Self>,
        pack_id: String,
        labels: Option<DialogLabelsJs>,
    ) -> WikiPackActionResultJs {
        bridge::info::info_wiki_relocate_pack_dialog(this, pack_id, labels).await
    }

    /// Prompts for a `.kpack.tar.zst` archive file and imports/indexes it on a background thread.
    pub async fn info_wiki_import_kpack_dialog(
        this: Instance<Self>,
        labels: Option<DialogLabelsJs>,
    ) -> WikiPackActionResultJs {
        bridge::info::info_wiki_import_kpack_dialog(this, labels).await
    }

    /// Removes a mounted or imported wiki pack (preserving user notes as `orphaned`).
    pub fn info_wiki_remove_pack(&self, pack_id: String) -> ActionResult {
        self.app.info_wiki_remove_pack(pack_id)
    }

    /// Incrementally syncs one wiki pack (or all packs when `pack_id` is `None`) synchronously.
    pub fn info_wiki_sync(&self, pack_id: Option<String>) -> WikiSyncResultJs {
        self.app.info_wiki_sync(pack_id)
    }

    /// Incrementally syncs one wiki pack (or all packs when `pack_id` is `None`) on a background thread.
    pub async fn info_wiki_sync_async(
        this: Instance<Self>,
        pack_id: Option<String>,
    ) -> WikiSyncResultJs {
        bridge::info::info_wiki_sync_async(this, pack_id).await
    }

    /// Returns the navigation tree for a mounted / installed wiki pack.
    pub fn info_wiki_get_nav(&self, pack_id: String) -> WikiNavResultJs {
        self.app.info_wiki_get_nav(pack_id)
    }

    /// Returns a full rendered wiki document for the desktop reader.
    pub fn info_wiki_get_doc(&self, doc_uid: String) -> WikiDocResultJs {
        self.app.info_wiki_get_doc(doc_uid)
    }

    /// Resolves a `xcpc-wiki://<pack_id>/<rel_path>` target to its `doc_uid`.
    pub fn info_wiki_resolve_path(
        &self,
        pack_id: String,
        rel_path: String,
    ) -> WikiResolvePathResultJs {
        self.app.info_wiki_resolve_path(pack_id, rel_path)
    }

    /// Safely reads a local image/asset inside a mounted wiki pack (`{ mimeType, base64 }`).
    pub fn info_wiki_read_asset(&self, pack_id: String, rel_path: String) -> WikiAssetResultJs {
        self.app.info_wiki_read_asset(pack_id, rel_path)
    }

    /// Runs 3-layer hybrid Chinese FTS5 search across mounted wiki packs and notes.
    pub fn info_wiki_search(
        &self,
        query: String,
        pack_id: Option<String>,
        skill_node_id: Option<String>,
        limit: Option<u32>,
    ) -> WikiSearchResultJs {
        self.app
            .info_wiki_search(query, pack_id, skill_node_id, limit.map(|n| n as usize))
    }

    /// Resolves a skill node to its linked wiki docs, workspace proficiency, and snippets.
    pub fn info_wiki_resolve_skill(&self, skill_node_id: String) -> WikiSkillResolutionResultJs {
        self.app.info_wiki_resolve_skill(skill_node_id)
    }

    /// Lists skill links for a wiki document, enriched with workspace proficiency when open.
    pub fn info_wiki_get_skill_links_for_doc(&self, doc_uid: String) -> WikiSkillLinksResultJs {
        self.app.info_wiki_get_skill_links_for_doc(doc_uid)
    }

    /// Manually links a skill node ID to a wiki document (`origin = "user"`).
    pub fn info_wiki_link_skill(
        &self,
        skill_node_id: String,
        doc_uid: String,
        anchor_hint: Option<String>,
        link_kind: Option<String>,
    ) -> WikiSkillLinkResultJs {
        self.app
            .info_wiki_link_skill(skill_node_id, doc_uid, anchor_hint, link_kind)
    }

    /// Removes a user-created skill-to-wiki link (`origin = "user"`).
    pub fn info_wiki_unlink_skill(
        &self,
        skill_node_id: String,
        doc_uid: String,
    ) -> WikiUnlinkSkillResultJs {
        self.app.info_wiki_unlink_skill(skill_node_id, doc_uid)
    }
}

#[cfg(test)]
mod tests;
