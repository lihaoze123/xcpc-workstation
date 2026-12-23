pub mod archive;
pub mod builtin;
pub mod commands;
pub mod credentials;
pub mod error;
pub mod http;
pub mod info;
pub mod io_ext;
pub mod knowledge;
pub mod kv;
pub mod manager;
pub mod manifest;
pub mod oj;
pub mod render;
pub mod runtime;
mod safe_fs;
pub mod tool;
pub mod workspace;

pub use archive::{
    CreateZipEntry, MAX_ARCHIVE_ENTRIES, MAX_ARCHIVE_INPUT_BYTES, MAX_ARCHIVE_UNPACKED_BYTES,
    ZipEntryData, ZipEntryMeta, create_zip, list_zip, read_zip, sha256_encoded,
};
pub use commands::{PluginCommandAction, RegisteredPluginCommand};
pub use credentials::{CredentialStore, MemoryCredentialStore, SystemKeyringStore};
pub use error::{PluginError, Result};
pub use http::{
    HttpClient, HttpRequest, HttpResponse, HttpResponseType, MockHttpClient, UreqHttpClient,
    WebSessionProxy, set_web_session_proxy, try_web_session_fetch, web_session_is_logged_in,
};
pub use info::{
    DeclarativeFeedDescriptor, DeclarativeFeedExtract, DeclarativeFeedMode, InfoFeedFetchContext,
    InfoFeedFetchResult, InfoFeedItemInput, InfoNavCategoryInput, InfoNavEntryInput,
    InfoNavFetchResult, InfoPackLoadError, InfoPluginClient, LoadedDeclarativeFeed,
    LoadedInfoPacks, LoadedNavPack, LoadedSingleInfoPack, MAX_DECLARATIVE_FEED_BYTES,
    MAX_NAV_COPY_VALUE_CHARS, MAX_NAV_DETAIL_CHARS, MAX_NAV_PACK_CATEGORIES, MAX_NAV_PACK_ENTRIES,
    MAX_NAV_PACKS_TOTAL_BYTES, NavColumnLabels, NavPackCategory, NavPackDocument, NavPackEntry,
    PluginBoardContestContext, PluginBoardContestData, PluginBoardContestMeta, PluginBoardGroup,
    PluginBoardIndexContext, PluginBoardIndexEntry, PluginBoardIndexResult, PluginBoardMedals,
    PluginBoardRun, PluginBoardTeam, RegisteredBoardSource, load_declarative_feed_file,
    load_info_pack_from_dir, load_nav_pack_file, validate_board_contest_data,
    validate_board_index_result, validate_declarative_feed_descriptor, validate_info_nav_result,
    validate_nav_pack_document,
};
pub use io_ext::{
    ContestDraft, DraftSample, ExportContext, ExportFileEntry, ExportOutput, ImportAppliedReport,
    ImportDraft, ImportFileInput, ProblemDraft, RegisteredExporter, RegisteredImporter,
    apply_import_draft, write_export_output,
};
pub use knowledge::{
    KnowledgePackLayoutFlavor, KnowledgePackLoadError, KnowledgePackMeta, KnowledgePackTargetKind,
    KnowledgePackTaslAttribution, LoadedKnowledgePack, LoadedKnowledgePacks,
    MAX_KNOWLEDGE_PACK_BYTES, MAX_KNOWLEDGE_PACK_TOML_BYTES, is_cc_by_sa_license,
    is_noncommercial_license, load_knowledge_pack_from_dir, validate_knowledge_pack_license,
    validate_pack_toml_str,
};
pub use kv::KvStore;
pub use manager::{
    AggregatedRepoCatalog, AggregatedRepoPlugin, InstalledPlugin, LEGACY_OFFICIAL_PLUGIN_REPO_URL,
    LoadedPlugin, LoadedPluginUiHtml, LoadedSingleTrainingPack, LoadedTrainingPackOverlay,
    LoadedTrainingPackPreset, LoadedTrainingPackSheet, LoadedTrainingPacks,
    MAX_PLUGIN_FONT_FILE_BYTES, MAX_PLUGIN_UNPACKED_TOTAL_BYTES, OFFICIAL_PLUGIN_REPO_ENV,
    OFFICIAL_PLUGIN_REPO_MIRROR_ENV, OFFICIAL_PLUGIN_REPO_MIRROR_URL, OFFICIAL_PLUGIN_REPO_NAME,
    OFFICIAL_PLUGIN_REPO_URL, OFFICIAL_PLUGIN_SDK_PACKAGE, OFFICIAL_PLUGIN_SDK_VERSION,
    OfficialRepoMirrorConfig, PluginCheckIssue, PluginCheckReport, PluginLinkEntry, PluginManager,
    PluginOrigin, PluginPackReport, PluginRepoConfig, PluginTestReport, RepoCatalog,
    RepoFetchError, RepoPluginEntry, ScaffoldKind, TrainingPackLoadError, TrainingPackWarning,
    apply_official_repo_mirror, check_plugin_dir, default_official_repo_mirror_url,
    extract_zip_safe, init_plugin_scaffold, init_plugin_scaffold_vite, load_training_pack_from_dir,
    official_repo_url, pack_plugin_dir, sha256_hex, test_plugin_dir, test_plugin_dir_with_writer,
    validate_plugin_package_limits, validate_repo_url,
};
pub use manifest::{
    AchievementPackSpec, BoardSourceDecl, CommandContext, CommandSpec, CredentialFieldSpec,
    DeclarativeFeedSpec, DifficultyKind, DifficultySpec, DifficultyTierSpec, ExporterSpec,
    ImporterSpec, InfoFeedSpec, InfoProvides, KnowledgePackSpec, NavPackSpec, OjMetaSpec,
    OjPluginMetadata, OjWebLoginSpec, PluginCapability, PluginManifest, PluginPermissionSummary,
    PluginPermissions, ProblemSheetSpec, RatingSpec, RatingTierSpec, SkillTreeMode, SkillTreeSpec,
    TemplateSpec, ToolInputSpec, ToolSpec, is_domain_allowed, requires_trust,
};
pub use oj::{
    OjAccountSync, OjContest, OjContext, OjPluginClient, OjProblemDetail, OjRatingChange, OjSample,
    OjSubmission, OjSubmissionsBatch, OjSummarySync, OjVerifyResult, ParsedProblemUrl,
};
pub use render::{
    HighlightLine, HighlightResult, HighlightToken, RenderMathOptions, RenderTypstOptions,
    RenderedRgba, RenderedTypstOutput, highlight_code, render_math_snippet, render_typst_snippet,
    svg_to_png_base64, svg_to_rgba,
};
pub use runtime::{CallResult, HostContext, PluginLogEntry, PluginRuntime, SandboxLimits};
pub use tool::{GraphEdge, GraphNode, PluginToolGroup, ToolExecutionResult, ToolOutputBlock};
pub use workspace::{
    CreateProblemInput, MAX_PLUGIN_SAMPLE_BYTES, MAX_PLUGIN_SAMPLES, SetSamplesResult,
    StorageWorkspaceBridge, UpdateProblemPatch, UpsertSnippetInput, WorkspaceContestDetail,
    WorkspaceContestItem, WorkspaceContestSummary, WorkspaceProblemDetail, WorkspaceProblemSource,
    WorkspaceProblemSummary, WorkspaceReader, WorkspaceSample, WorkspaceSnippetDetail,
    WorkspaceSnippetSummary, WorkspaceTrdDetail, WorkspaceTrdSection, WorkspaceTrdSummary,
    WorkspaceWriter,
};

#[cfg(test)]
mod tests;
