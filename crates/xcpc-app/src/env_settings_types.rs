//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]`) for Workspace Profile,
//! Settings (Compile Defaults & Official Plugin Repo Mirror), Env (Doctor, PCH, Editor Setup),
//! and Readiness (Sanitizer, External Trial Run, Contest Audit).
//!
//! Reflected directly into `.nsh/types/xcpc-workstation/native.d.ts` by `nsh check`.
//! Rust `i64`/`u64`/`usize` timestamps, byte sizes, and counters are converted to `f64`/`u32`
//! at this boundary, matching `crates/xcpc-app/src/types.rs`.

use xcpc_domain::AuditFailOn;
use xcpc_judge::{
    AuditPolicyResult, AuditRiskFlag, AuditRiskLevel, CompileDiagnostic, CompileFailure,
    CompilerKind, ContestAuditReport, ContestAuditSummary, ContestProblemRef, EditorFileReport,
    EditorFileStatus, EditorSetupReport, EditorTarget, EnvCheckItem, EnvCheckStatus,
    EnvDoctorReport, EnvFixAction, ExternalContestMode, ExternalContestReport,
    ExternalFirstFailure, ExternalProblemReport, ExternalSubmissionResult, PchBuildResult,
    PchCleanResult, PchMeta, ProblemAuditRow, SanitizerAuditStatus, SanitizerFinding,
    SanitizerReport, SanitizerStatus, SanitizerTargetKind, SanitizerTargetResult,
    SelfTestAuditStatus, UnmatchedExternalFile, VerificationStatus,
};
use xcpc_plugin::OfficialRepoMirrorConfig;
use xcpc_storage::{WorkspaceExtensionPlugin, WorkspaceExtensionRepo};

use crate::prefs::CompileDefaults;
use crate::types::{DetectedCompilerJs, InstallCommandJs};
use crate::workspace_config::{WorkspaceMissingExtensions, WorkspaceProfileStatus};

fn u32_sat(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

// ---- Workspace Profile -----------------------------------------------------------------

/// Workspace portable-config status (`.xcpc/`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceProfileStatusJs {
    pub active: bool,
    pub has_profile_file: bool,
    pub has_info_file: bool,
    pub has_theme_file: bool,
    pub gitignore_ignores_xcpc: bool,
    pub read_only: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub profile_nav_hidden: Option<Vec<String>>,
}

impl From<WorkspaceProfileStatus> for WorkspaceProfileStatusJs {
    fn from(s: WorkspaceProfileStatus) -> Self {
        Self {
            active: s.active,
            has_profile_file: s.has_profile_file,
            has_info_file: s.has_info_file,
            has_theme_file: s.has_theme_file,
            gitignore_ignores_xcpc: s.gitignore_ignores_xcpc,
            read_only: s.read_only,
            profile_nav_hidden: s.profile_nav_hidden,
        }
    }
}

/// Result of `workspace_profile_status` and `set_workspace_profile_enabled`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceProfileResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub status: Option<WorkspaceProfileStatusJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WorkspaceProfileResultJs {
    pub fn ok(status: WorkspaceProfileStatusJs) -> Self {
        Self {
            ok: true,
            status: Some(status),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            status: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One missing plugin repository declared in `.xcpc/profile.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceExtensionRepoJs {
    pub name: String,
    pub url: String,
}

impl From<WorkspaceExtensionRepo> for WorkspaceExtensionRepoJs {
    fn from(r: WorkspaceExtensionRepo) -> Self {
        Self {
            name: r.name,
            url: r.url,
        }
    }
}

/// One missing external plugin declared in `.xcpc/profile.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceExtensionPluginJs {
    pub id: String,
    pub enabled: bool,
}

impl From<WorkspaceExtensionPlugin> for WorkspaceExtensionPluginJs {
    fn from(p: WorkspaceExtensionPlugin) -> Self {
        Self {
            id: p.id,
            enabled: p.enabled,
        }
    }
}

/// Diff between `.xcpc/profile.toml` `[extensions]` and locally installed extensions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceMissingExtensionsJs {
    pub active: bool,
    pub missing_repos: Vec<WorkspaceExtensionRepoJs>,
    pub missing_plugins: Vec<WorkspaceExtensionPluginJs>,
}

impl From<WorkspaceMissingExtensions> for WorkspaceMissingExtensionsJs {
    fn from(diff: WorkspaceMissingExtensions) -> Self {
        Self {
            active: diff.active,
            missing_repos: diff
                .missing_repos
                .into_iter()
                .map(WorkspaceExtensionRepoJs::from)
                .collect(),
            missing_plugins: diff
                .missing_plugins
                .into_iter()
                .map(WorkspaceExtensionPluginJs::from)
                .collect(),
        }
    }
}

/// Result of `workspace_missing_extensions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceMissingExtensionsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<WorkspaceMissingExtensionsJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WorkspaceMissingExtensionsResultJs {
    pub fn ok(data: WorkspaceMissingExtensionsJs) -> Self {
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

// ---- Settings (Compile Defaults & Official Plugin Repo Mirror) -------------------------

/// Global C++ compile defaults persisted in `<dataDir>/prefs.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompileDefaultsJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub default_cpp_std: Option<String>,
    pub define_local: bool,
    pub extra_compile_flags: Vec<String>,
}

impl From<CompileDefaults> for CompileDefaultsJs {
    fn from(d: CompileDefaults) -> Self {
        Self {
            default_cpp_std: d.default_cpp_std,
            define_local: d.define_local,
            extra_compile_flags: d.extra_compile_flags,
        }
    }
}

/// Result of `set_compile_defaults`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompileDefaultsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub defaults: Option<CompileDefaultsJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl CompileDefaultsResultJs {
    pub fn ok(defaults: CompileDefaultsJs) -> Self {
        Self {
            ok: true,
            defaults: Some(defaults),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            defaults: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Official plugin repository mirror configuration and effective state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct OfficialRepoMirrorConfigJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub mirror_url: Option<String>,
    pub default_mirror_url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub effective_mirror_url: Option<String>,
    pub prefer_mirror: bool,
}

impl From<OfficialRepoMirrorConfig> for OfficialRepoMirrorConfigJs {
    fn from(cfg: OfficialRepoMirrorConfig) -> Self {
        Self {
            mirror_url: cfg.mirror_url,
            default_mirror_url: cfg.default_mirror_url,
            effective_mirror_url: cfg.effective_mirror_url,
            prefer_mirror: cfg.prefer_mirror,
        }
    }
}

/// Result of `get_official_plugin_repo_mirror` and `set_official_plugin_repo_mirror`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct OfficialRepoMirrorResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub config: Option<OfficialRepoMirrorConfigJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl OfficialRepoMirrorResultJs {
    pub fn ok(config: OfficialRepoMirrorConfigJs) -> Self {
        Self {
            ok: true,
            config: Some(config),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            config: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- Env (Doctor, PCH, Editor Setup) ---------------------------------------------------

fn env_check_status_str(s: EnvCheckStatus) -> String {
    match s {
        EnvCheckStatus::Ok => "ok",
        EnvCheckStatus::Warn => "warn",
        EnvCheckStatus::Missing => "missing",
    }
    .to_owned()
}

fn env_fix_action_str(a: EnvFixAction) -> String {
    match a {
        EnvFixAction::BuildPch => "build_pch",
        EnvFixAction::SetupEditor => "setup_editor",
        EnvFixAction::ConfigureCompiler => "configure_compiler",
    }
    .to_owned()
}

/// One diagnostic row in `EnvDoctorReportJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct EnvCheckItemJs {
    pub id: String,
    pub title: String,
    /// `"ok"`, `"warn"`, or `"missing"`.
    pub status: String,
    pub summary: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
    pub install_commands: Vec<InstallCommandJs>,
    /// `"build_pch"`, `"setup_editor"`, or `"configure_compiler"`.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub fix_action: Option<String>,
}

impl From<EnvCheckItem> for EnvCheckItemJs {
    fn from(item: EnvCheckItem) -> Self {
        Self {
            id: item.id,
            title: item.title,
            status: env_check_status_str(item.status),
            summary: item.summary,
            detail: item.detail,
            install_commands: item
                .install_commands
                .into_iter()
                .map(|c| InstallCommandJs {
                    label: c.label,
                    command: c.command,
                })
                .collect(),
            fix_action: item.fix_action.map(env_fix_action_str),
        }
    }
}

/// Complete structured report returned by `env_doctor`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct EnvDoctorReportJs {
    /// `"ok"`, `"warn"`, or `"missing"`.
    pub overall: String,
    pub ok_count: u32,
    pub warn_count: u32,
    pub missing_count: u32,
    pub checks: Vec<EnvCheckItemJs>,
}

impl From<EnvDoctorReport> for EnvDoctorReportJs {
    fn from(r: EnvDoctorReport) -> Self {
        Self {
            overall: env_check_status_str(r.overall),
            ok_count: u32_sat(r.ok_count),
            warn_count: u32_sat(r.warn_count),
            missing_count: u32_sat(r.missing_count),
            checks: r.checks.into_iter().map(EnvCheckItemJs::from).collect(),
        }
    }
}

/// Result of `env_doctor_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct EnvDoctorResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<EnvDoctorReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl EnvDoctorResultJs {
    pub fn ok(report: EnvDoctorReportJs) -> Self {
        Self {
            ok: true,
            report: Some(report),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Persisted PCH metadata returned inside `PchBuildResultJs`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PchMetaJs {
    pub fingerprint: String,
    pub compiler_name: String,
    pub compiler_path: String,
    pub compiler_version: String,
    /// `"gcc"` or `"clang"`.
    pub compiler_kind: String,
    pub std: String,
    pub define_local: bool,
    pub sanitize: bool,
    pub flags: Vec<String>,
    pub header_path: String,
    pub gch_path: String,
    pub size_bytes: f64,
    pub built_at_unix: f64,
}

impl From<PchMeta> for PchMetaJs {
    fn from(m: PchMeta) -> Self {
        Self {
            fingerprint: m.fingerprint,
            compiler_name: m.compiler_name,
            compiler_path: m.compiler_path,
            compiler_version: m.compiler_version,
            compiler_kind: match m.compiler_kind {
                CompilerKind::Gpp => "gpp".to_owned(),
                CompilerKind::Clangpp => "clangpp".to_owned(),
                CompilerKind::Other => "other".to_owned(),
            },
            std: m.std.as_str().to_owned(),
            define_local: m.define_local,
            sanitize: m.sanitize,
            flags: m.flags,
            header_path: m.header_path,
            gch_path: m.gch_path,
            size_bytes: m.size_bytes as f64,
            built_at_unix: m.built_at_unix as f64,
        }
    }
}

/// Payload of `env_pch_build_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PchBuildResultJs {
    pub fingerprint: String,
    pub include_dir: String,
    pub gch_path: String,
    pub rebuilt: bool,
    pub size_bytes: f64,
    pub duration_ms: f64,
    pub meta: PchMetaJs,
}

impl From<PchBuildResult> for PchBuildResultJs {
    fn from(r: PchBuildResult) -> Self {
        Self {
            fingerprint: r.fingerprint,
            include_dir: r.include_dir,
            gch_path: r.gch_path,
            rebuilt: r.rebuilt,
            size_bytes: r.size_bytes as f64,
            duration_ms: r.duration_ms as f64,
            meta: PchMetaJs::from(r.meta),
        }
    }
}

/// Result of `env_pch_build_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PchBuildActionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub result: Option<PchBuildResultJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PchBuildActionResultJs {
    pub fn ok(result: PchBuildResultJs) -> Self {
        Self {
            ok: true,
            result: Some(result),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Payload of `env_pch_clean_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PchCleanResultJs {
    pub removed_count: u32,
    pub freed_bytes: f64,
    pub removed_fingerprints: Vec<String>,
}

impl From<PchCleanResult> for PchCleanResultJs {
    fn from(r: PchCleanResult) -> Self {
        Self {
            removed_count: u32_sat(r.removed_count),
            freed_bytes: r.freed_bytes as f64,
            removed_fingerprints: r.removed_fingerprints,
        }
    }
}

/// Result of `env_pch_clean_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PchCleanActionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub result: Option<PchCleanResultJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PchCleanActionResultJs {
    pub fn ok(result: PchCleanResultJs) -> Self {
        Self {
            ok: true,
            result: Some(result),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One file written or checked by `env_setup_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct EditorFileReportJs {
    pub path: String,
    pub relative_path: String,
    /// `"created"`, `"updated"`, or `"unchanged"`.
    pub status: String,
}

impl From<EditorFileReport> for EditorFileReportJs {
    fn from(f: EditorFileReport) -> Self {
        Self {
            path: f.path,
            relative_path: f.relative_path,
            status: match f.status {
                EditorFileStatus::Created => "created",
                EditorFileStatus::Updated => "updated",
                EditorFileStatus::Unchanged => "unchanged",
            }
            .to_owned(),
        }
    }
}

/// Structured result payload of `env_setup_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct EditorSetupReportJs {
    pub target_dir: String,
    /// `"vscode"`, `"clangd"`, or `"all"`.
    pub target: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub compiler_path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub gdb_path: Option<String>,
    pub std: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub snippets_dir: Option<String>,
    pub files: Vec<EditorFileReportJs>,
}

impl From<EditorSetupReport> for EditorSetupReportJs {
    fn from(r: EditorSetupReport) -> Self {
        Self {
            target_dir: r.target_dir,
            target: match r.target {
                EditorTarget::VsCode => "vscode",
                EditorTarget::Clangd => "clangd",
                EditorTarget::All => "all",
            }
            .to_owned(),
            compiler_path: r.compiler_path,
            gdb_path: r.gdb_path,
            std: r.std.as_str().to_owned(),
            snippets_dir: r.snippets_dir,
            files: r.files.into_iter().map(EditorFileReportJs::from).collect(),
        }
    }
}

/// Result of `env_setup_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct EditorSetupResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<EditorSetupReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl EditorSetupResultJs {
    pub fn ok(report: EditorSetupReportJs) -> Self {
        Self {
            ok: true,
            report: Some(report),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- Readiness (Sanitizer, External Trial Run, Contest Audit) --------------------------

/// Structured compiler diagnostic parsed from compiler stderr.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompileDiagnosticJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub file: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub line: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub column: Option<u32>,
    pub severity: String,
    pub message: String,
}

impl From<CompileDiagnostic> for CompileDiagnosticJs {
    fn from(d: CompileDiagnostic) -> Self {
        Self {
            file: d.file,
            line: d.line,
            column: d.column,
            severity: d.severity,
            message: d.message,
        }
    }
}

/// Structured compile failure for one target (shared by sanitizer, practice run, and stress).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompileFailureJs {
    pub target: String,
    pub source_path: String,
    pub stderr: String,
    pub diagnostics: Vec<CompileDiagnosticJs>,
}

impl From<CompileFailure> for CompileFailureJs {
    fn from(f: CompileFailure) -> Self {
        Self {
            target: f.target,
            source_path: f.source_path,
            stderr: f.stderr,
            diagnostics: f
                .diagnostics
                .into_iter()
                .map(CompileDiagnosticJs::from)
                .collect(),
        }
    }
}

fn sanitizer_status_str(s: SanitizerStatus) -> String {
    match s {
        SanitizerStatus::Passed => "passed",
        SanitizerStatus::Failed => "failed",
        SanitizerStatus::Unsupported => "unsupported",
    }
    .to_owned()
}

fn sanitizer_target_kind_str(k: SanitizerTargetKind) -> String {
    match k {
        SanitizerTargetKind::Generator => "generator",
        SanitizerTargetKind::Validator => "validator",
        SanitizerTargetKind::Checker => "checker",
        SanitizerTargetKind::Interactor => "interactor",
        SanitizerTargetKind::Solution => "solution",
    }
    .to_owned()
}

/// One ASan/UBSan or runtime failure captured during sanitizer checking.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SanitizerFindingJs {
    pub target: String,
    /// `"generator"`, `"validator"`, `"checker"`, `"interactor"`, or `"solution"`.
    pub kind: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub test_index: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub test_name: Option<String>,
    pub summary: String,
    pub stack_summary: Vec<String>,
    pub raw_stderr: String,
}

impl From<SanitizerFinding> for SanitizerFindingJs {
    fn from(f: SanitizerFinding) -> Self {
        Self {
            target: f.target,
            kind: sanitizer_target_kind_str(f.kind),
            test_index: f.test_index.map(u32_sat),
            test_name: f.test_name,
            summary: f.summary,
            stack_summary: f.stack_summary,
            raw_stderr: f.raw_stderr,
        }
    }
}

/// Per-target summary inside `SanitizerReportJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SanitizerTargetResultJs {
    pub target: String,
    /// `"generator"`, `"validator"`, `"checker"`, `"interactor"`, or `"solution"`.
    pub kind: String,
    pub source_path: String,
    pub passed: bool,
    pub checked_runs: u32,
    pub findings_count: u32,
}

impl From<SanitizerTargetResult> for SanitizerTargetResultJs {
    fn from(t: SanitizerTargetResult) -> Self {
        Self {
            target: t.target,
            kind: sanitizer_target_kind_str(t.kind),
            source_path: t.source_path,
            passed: t.passed,
            checked_runs: u32_sat(t.checked_runs),
            findings_count: u32_sat(t.findings_count),
        }
    }
}

/// Structured sanitizer report returned by `load_sanitizer_report` / `sanitize_problem`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SanitizerReportJs {
    pub problem_id: String,
    pub package_hash: String,
    /// `"passed"`, `"failed"`, or `"unsupported"`.
    pub status: String,
    pub ok: bool,
    pub subset: bool,
    pub checked_at_epoch_secs: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub compiler: Option<DetectedCompilerJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub unsupported_reason: Option<String>,
    pub relaxed_time_limit_ms: f64,
    pub compile_failures: Vec<CompileFailureJs>,
    pub targets: Vec<SanitizerTargetResultJs>,
    pub findings: Vec<SanitizerFindingJs>,
    pub diagnostics: Vec<String>,
    pub next_steps: Vec<String>,
}

impl From<SanitizerReport> for SanitizerReportJs {
    fn from(r: SanitizerReport) -> Self {
        Self {
            problem_id: r.problem_id,
            package_hash: r.package_hash,
            status: sanitizer_status_str(r.status),
            ok: r.ok,
            subset: r.subset,
            checked_at_epoch_secs: r.checked_at_epoch_secs as f64,
            compiler: r.compiler.map(DetectedCompilerJs::from),
            unsupported_reason: r.unsupported_reason,
            relaxed_time_limit_ms: r.relaxed_time_limit_ms as f64,
            compile_failures: r
                .compile_failures
                .into_iter()
                .map(CompileFailureJs::from)
                .collect(),
            targets: r
                .targets
                .into_iter()
                .map(SanitizerTargetResultJs::from)
                .collect(),
            findings: r
                .findings
                .into_iter()
                .map(SanitizerFindingJs::from)
                .collect(),
            diagnostics: r.diagnostics,
            next_steps: r.next_steps,
        }
    }
}

/// Result of `load_sanitizer_report` and `sanitize_problem`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SanitizerReportResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<SanitizerReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl SanitizerReportResultJs {
    pub fn ok(report: Option<SanitizerReportJs>) -> Self {
        Self {
            ok: true,
            report,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Diagnosis of the first failing test case for an external submission.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExternalFirstFailureJs {
    pub test_index: u32,
    pub test_name: String,
    pub verdict: String,
    pub message: String,
}

impl From<ExternalFirstFailure> for ExternalFirstFailureJs {
    fn from(f: ExternalFirstFailure) -> Self {
        Self {
            test_index: u32_sat(f.test_index),
            test_name: f.test_name,
            verdict: f.verdict.as_str().to_owned(),
            message: f.message,
        }
    }
}

/// Evaluation result of a single external `.cpp` submission.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExternalSubmissionResultJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub tester: Option<String>,
    pub problem_id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_label: Option<String>,
    pub file_path: String,
    pub file_name: String,
    pub verdict: String,
    pub passed_tests: u32,
    pub total_tests: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub total_score: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub max_score: Option<u32>,
    pub max_time_ms: f64,
    pub max_memory_kib: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub std_max_time_ms: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ratio_vs_std: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub first_failure: Option<ExternalFirstFailureJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub compile_error: Option<String>,
}

impl From<ExternalSubmissionResult> for ExternalSubmissionResultJs {
    fn from(s: ExternalSubmissionResult) -> Self {
        Self {
            tester: s.tester,
            problem_id: s.problem_id,
            problem_label: s.problem_label,
            file_path: s.file_path,
            file_name: s.file_name,
            verdict: s.verdict.as_str().to_owned(),
            passed_tests: u32_sat(s.passed_tests),
            total_tests: u32_sat(s.total_tests),
            total_score: s.total_score,
            max_score: s.max_score,
            max_time_ms: s.max_time_ms as f64,
            max_memory_kib: s.max_memory_kib as f64,
            std_max_time_ms: s.std_max_time_ms.map(|v| v as f64),
            ratio_vs_std: s.ratio_vs_std,
            first_failure: s.first_failure.map(ExternalFirstFailureJs::from),
            compile_error: s.compile_error,
        }
    }
}

/// External file skipped because its filename did not match any problem in the contest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct UnmatchedExternalFileJs {
    pub file_path: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub tester: Option<String>,
    pub reason: String,
}

impl From<UnmatchedExternalFile> for UnmatchedExternalFileJs {
    fn from(u: UnmatchedExternalFile) -> Self {
        Self {
            file_path: u.file_path,
            tester: u.tester,
            reason: u.reason,
        }
    }
}

/// Report for running external `.cpp` files against a single problem.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExternalProblemReportJs {
    pub problem_id: String,
    pub submissions: Vec<ExternalSubmissionResultJs>,
}

impl From<ExternalProblemReport> for ExternalProblemReportJs {
    fn from(r: ExternalProblemReport) -> Self {
        Self {
            problem_id: r.problem_id,
            submissions: r
                .submissions
                .into_iter()
                .map(ExternalSubmissionResultJs::from)
                .collect(),
        }
    }
}

/// Result of `run_external_problem_solutions`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExternalProblemReportResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<ExternalProblemReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub markdown: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl ExternalProblemReportResultJs {
    pub fn ok(report: ExternalProblemReportJs, markdown: Option<String>) -> Self {
        Self {
            ok: true,
            report: Some(report),
            markdown,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            markdown: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Minimal contest problem metadata included in `ExternalContestReportJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestProblemRefJs {
    pub label: String,
    pub problem_id: String,
    pub title: String,
}

impl From<ContestProblemRef> for ContestProblemRefJs {
    fn from(p: ContestProblemRef) -> Self {
        Self {
            label: p.label,
            problem_id: p.problem_id,
            title: p.title,
        }
    }
}

/// Report for running an external directory against a contest.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExternalContestReportJs {
    pub contest_id: String,
    pub contest_title: String,
    /// `"single_directory"` or `"multi_tester"`.
    pub mode: String,
    pub problems: Vec<ContestProblemRefJs>,
    pub testers: Vec<String>,
    pub submissions: Vec<ExternalSubmissionResultJs>,
    pub unmatched: Vec<UnmatchedExternalFileJs>,
}

impl From<ExternalContestReport> for ExternalContestReportJs {
    fn from(r: ExternalContestReport) -> Self {
        Self {
            contest_id: r.contest_id,
            contest_title: r.contest_title,
            mode: match r.mode {
                ExternalContestMode::SingleDirectory => "single_directory",
                ExternalContestMode::MultiTester => "multi_tester",
            }
            .to_owned(),
            problems: r
                .problems
                .into_iter()
                .map(ContestProblemRefJs::from)
                .collect(),
            testers: r.testers,
            submissions: r
                .submissions
                .into_iter()
                .map(ExternalSubmissionResultJs::from)
                .collect(),
            unmatched: r
                .unmatched
                .into_iter()
                .map(UnmatchedExternalFileJs::from)
                .collect(),
        }
    }
}

/// Result of `run_external_contest_solutions`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExternalContestReportResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<ExternalContestReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub markdown: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl ExternalContestReportResultJs {
    pub fn ok(report: ExternalContestReportJs, markdown: Option<String>) -> Self {
        Self {
            ok: true,
            report: Some(report),
            markdown,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            markdown: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One actionable risk flag raised during `audit_contest`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AuditRiskFlagJs {
    /// `"error"` or `"warning"`.
    pub level: String,
    pub code: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_id: Option<String>,
    pub message: String,
}

impl From<AuditRiskFlag> for AuditRiskFlagJs {
    fn from(f: AuditRiskFlag) -> Self {
        Self {
            level: match f.level {
                AuditRiskLevel::Error => "error",
                AuditRiskLevel::Warning => "warning",
            }
            .to_owned(),
            code: f.code,
            problem_label: f.problem_label,
            problem_id: f.problem_id,
            message: f.message,
        }
    }
}

/// Structured outcome of evaluating `AuditPolicy` against a contest audit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AuditPolicyResultJs {
    /// `"none"`, `"error"`, or `"warning"`.
    pub fail_on: String,
    pub passed: bool,
    pub violations: Vec<String>,
}

impl From<AuditPolicyResult> for AuditPolicyResultJs {
    fn from(p: AuditPolicyResult) -> Self {
        Self {
            fail_on: match p.fail_on {
                AuditFailOn::None => "none",
                AuditFailOn::Error => "error",
                AuditFailOn::Warning => "warning",
            }
            .to_owned(),
            passed: p.passed,
            violations: p.violations,
        }
    }
}

/// Per-problem row in `ContestAuditReportJs`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemAuditRowJs {
    pub label: String,
    pub problem_id: String,
    pub title: String,
    /// `"fresh"`, `"stale"`, `"failed"`, `"unbuilt"`, or `"statement_only"`.
    pub verification_status: String,
    pub interactive: bool,
    pub has_subtasks: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub time_limit_ms: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub std_max_time_ms: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub std_time_ratio: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub slowest_ac_time_ms: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub fastest_tle_time_ms: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ac_tle_margin_ratio: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub cumulative_std_time_ms: Option<f64>,
    pub test_count: u32,
    pub max_test_file_bytes: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub max_test_file_name: Option<String>,
    pub total_test_data_bytes: f64,
    pub independent_ac_count: u32,
    pub wrong_solution_count: u32,
    /// `"passed"`, `"failed"`, `"missing"`, or `"not_applicable"`.
    pub validator_self_test: String,
    /// `"passed"`, `"failed"`, `"missing"`, or `"not_applicable"`.
    pub checker_self_test: String,
    /// `"passed_fresh"`, `"passed_stale"`, `"failed"`, `"unsupported"`, or `"not_run"`.
    pub sanitizer_status: String,
    pub sanitizer_findings_count: u32,
    pub lint_error_count: u32,
    pub lint_warning_count: u32,
    pub risk_flags: Vec<AuditRiskFlagJs>,
}

fn self_test_status_str(s: SelfTestAuditStatus) -> String {
    match s {
        SelfTestAuditStatus::Passed => "passed",
        SelfTestAuditStatus::Failed => "failed",
        SelfTestAuditStatus::Missing => "missing",
        SelfTestAuditStatus::NotApplicable => "not_applicable",
    }
    .to_owned()
}

impl From<ProblemAuditRow> for ProblemAuditRowJs {
    fn from(r: ProblemAuditRow) -> Self {
        Self {
            label: r.label,
            problem_id: r.problem_id,
            title: r.title,
            verification_status: match r.verification_status {
                VerificationStatus::Fresh => "fresh",
                VerificationStatus::Stale => "stale",
                VerificationStatus::Failed => "failed",
                VerificationStatus::Unbuilt => "unbuilt",
                VerificationStatus::StatementOnly => "statement_only",
            }
            .to_owned(),
            interactive: r.interactive,
            has_subtasks: r.has_subtasks,
            time_limit_ms: r.time_limit_ms.map(|v| v as f64),
            std_max_time_ms: r.std_max_time_ms.map(|v| v as f64),
            std_time_ratio: r.std_time_ratio,
            slowest_ac_time_ms: r.slowest_ac_time_ms.map(|v| v as f64),
            fastest_tle_time_ms: r.fastest_tle_time_ms.map(|v| v as f64),
            ac_tle_margin_ratio: r.ac_tle_margin_ratio,
            cumulative_std_time_ms: r.cumulative_std_time_ms.map(|v| v as f64),
            test_count: u32_sat(r.test_count),
            max_test_file_bytes: r.max_test_file_bytes as f64,
            max_test_file_name: r.max_test_file_name,
            total_test_data_bytes: r.total_test_data_bytes as f64,
            independent_ac_count: u32_sat(r.independent_ac_count),
            wrong_solution_count: u32_sat(r.wrong_solution_count),
            validator_self_test: self_test_status_str(r.validator_self_test),
            checker_self_test: self_test_status_str(r.checker_self_test),
            sanitizer_status: match r.sanitizer_status {
                SanitizerAuditStatus::PassedFresh => "passed_fresh",
                SanitizerAuditStatus::PassedStale => "passed_stale",
                SanitizerAuditStatus::Failed => "failed",
                SanitizerAuditStatus::Unsupported => "unsupported",
                SanitizerAuditStatus::NotRun => "not_run",
            }
            .to_owned(),
            sanitizer_findings_count: u32_sat(r.sanitizer_findings_count),
            lint_error_count: u32_sat(r.lint_error_count),
            lint_warning_count: u32_sat(r.lint_warning_count),
            risk_flags: r
                .risk_flags
                .into_iter()
                .map(AuditRiskFlagJs::from)
                .collect(),
        }
    }
}

/// Contest-level aggregated counts and freeze readiness indicator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestAuditSummaryJs {
    pub total_problems: u32,
    pub fresh_count: u32,
    pub stale_count: u32,
    pub failed_count: u32,
    pub unbuilt_count: u32,
    pub statement_only_count: u32,
    pub sanitizer_passed_count: u32,
    pub sanitizer_failed_count: u32,
    pub sanitizer_not_run_count: u32,
    pub error_risk_count: u32,
    pub warning_risk_count: u32,
    pub ready_for_freeze: bool,
}

impl From<ContestAuditSummary> for ContestAuditSummaryJs {
    fn from(s: ContestAuditSummary) -> Self {
        Self {
            total_problems: u32_sat(s.total_problems),
            fresh_count: u32_sat(s.fresh_count),
            stale_count: u32_sat(s.stale_count),
            failed_count: u32_sat(s.failed_count),
            unbuilt_count: u32_sat(s.unbuilt_count),
            statement_only_count: u32_sat(s.statement_only_count),
            sanitizer_passed_count: u32_sat(s.sanitizer_passed_count),
            sanitizer_failed_count: u32_sat(s.sanitizer_failed_count),
            sanitizer_not_run_count: u32_sat(s.sanitizer_not_run_count),
            error_risk_count: u32_sat(s.error_risk_count),
            warning_risk_count: u32_sat(s.warning_risk_count),
            ready_for_freeze: s.ready_for_freeze,
        }
    }
}

/// Complete read-only contest readiness audit report.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestAuditReportJs {
    pub contest_id: String,
    pub contest_title: String,
    pub frozen: bool,
    pub audited_at_epoch_secs: f64,
    pub summary: ContestAuditSummaryJs,
    pub policy_result: AuditPolicyResultJs,
    pub problems: Vec<ProblemAuditRowJs>,
    pub risk_flags: Vec<AuditRiskFlagJs>,
    pub next_steps: Vec<String>,
}

impl From<ContestAuditReport> for ContestAuditReportJs {
    fn from(r: ContestAuditReport) -> Self {
        Self {
            contest_id: r.contest_id,
            contest_title: r.contest_title,
            frozen: r.frozen,
            audited_at_epoch_secs: r.audited_at_epoch_secs as f64,
            summary: ContestAuditSummaryJs::from(r.summary),
            policy_result: AuditPolicyResultJs::from(r.policy_result),
            problems: r
                .problems
                .into_iter()
                .map(ProblemAuditRowJs::from)
                .collect(),
            risk_flags: r
                .risk_flags
                .into_iter()
                .map(AuditRiskFlagJs::from)
                .collect(),
            next_steps: r.next_steps,
        }
    }
}

/// Result of `audit_contest`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestAuditResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<ContestAuditReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub markdown: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl ContestAuditResultJs {
    pub fn ok(report: ContestAuditReportJs, markdown: Option<String>) -> Self {
        Self {
            ok: true,
            report: Some(report),
            markdown,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            markdown: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}
