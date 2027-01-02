//! Public request, result, and warning types for `xcpc-packages`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use xcpc_domain::Language;
use xcpc_engine::{FontOptions, PluginMount};

/// Structured non-fatal warning emitted during import or export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageWarning {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl PackageWarning {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            path: None,
        }
    }

    pub fn with_path(
        code: impl Into<String>,
        message: impl Into<String>,
        path: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            path: Some(path.into()),
        }
    }
}

/// Whether a Polygon ZIP was detected as a single problem or a contest archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolygonImportKind {
    Problem,
    Contest,
}

/// Options controlling [`crate::import_polygon`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolygonImportOptions {
    /// Explicit target slug (for single problem) or contest ID (for contest).
    /// When `None`, derived from the archive's short name / XML metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    /// Optional persistent group name to assign to imported problem(s).
    /// Takes precedence over automatic contest-name grouping when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// When `true`, disables automatic grouping by contest name for Polygon contest imports.
    #[serde(default)]
    pub no_auto_group: bool,
    /// Maximum total uncompressed bytes allowed from the ZIP (default: 512 MiB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_uncompressed_bytes: Option<u64>,
    /// Maximum number of entries allowed in the ZIP (default: 8192).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entry_count: Option<usize>,
}

/// Summary of one imported problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedProblemSummary {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    pub samples_count: usize,
    pub tests_count: usize,
    pub generators_count: usize,
    pub solutions_count: usize,
    pub has_validator: bool,
    #[serde(default)]
    pub has_interactor: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs: Option<u32>,
    #[serde(default)]
    pub subtasks_count: usize,
    pub checker: String,
    pub assets_count: usize,
}

/// Result returned by [`crate::import_polygon`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolygonImportResult {
    pub kind: PolygonImportKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub problems: Vec<ImportedProblemSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PackageWarning>,
}

/// Supported OJ export package formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OjFormat {
    Domjudge,
    Hydro,
}

impl OjFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            OjFormat::Domjudge => "domjudge",
            OjFormat::Hydro => "hydro",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "domjudge" | "dj" => Some(OjFormat::Domjudge),
            "hydro" | "hydrooj" => Some(OjFormat::Hydro),
            _ => None,
        }
    }
}

/// Target of [`crate::export_oj_package`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "lowercase")]
pub enum ExportTarget {
    Problem(String),
    Contest(String),
}

/// Options controlling [`crate::export_oj_package`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportOjOptions {
    pub format: OjFormat,
    /// For a single problem: target `.zip` file path (or an existing directory where `<slug>.zip` is created).
    /// For a contest: target directory where `A-<slug>.zip`, `B-<slug>.zip`, ... are created.
    pub output_path: PathBuf,
    /// Bypass only the `verified == true` gate; built testdata in `build/problems/<slug>/` is still required.
    #[serde(default)]
    pub force: bool,
    /// Optional statement language override (used for DOMjudge `problem.pdf` and Hydro primary title).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    /// Optional mounted template plugins (`/plugins/<plugin_id>/...`) supplied by callers
    /// so `xcpc-packages` can resolve `plugin:<plugin_id>/<template_id>` templates without
    /// depending on `xcpc-plugin`.
    #[serde(skip)]
    pub plugin_mounts: Vec<PluginMount>,
    /// Optional font discovery options supplied by callers (e.g. CLI `--system-fonts`,
    /// MCP/agent engine, or desktop app). Falls back to `FontOptions::from_env()` when `None`.
    #[serde(skip)]
    pub font_options: Option<FontOptions>,
}

/// One exported ZIP artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedArtifact {
    pub problem_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub zip_path: String,
    pub sample_count: usize,
    pub secret_count: usize,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    pub exporter_version: String,
    pub verified: bool,
    pub forced: bool,
}

/// Result returned by [`crate::export_oj_package`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportOjResult {
    pub format: OjFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    pub exporter_version: String,
    pub artifacts: Vec<ExportedArtifact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PackageWarning>,
}

/// Per-problem outcome status for [`crate::export_oj_packages_batch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchExportItemStatus {
    Exported,
    Skipped,
    Failed,
    Cancelled,
}

/// Per-problem result entry in [`BatchExportOjResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchExportItemResult {
    pub problem_id: String,
    pub status: BatchExportItemStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zip_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exporter_version: Option<String>,
    #[serde(default)]
    pub sample_count: usize,
    #[serde(default)]
    pub secret_count: usize,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub forced: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Streaming progress event emitted by [`crate::export_oj_packages_batch`].
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BatchExportEvent {
    ProblemStarted {
        problem_id: String,
        index: usize,
        total: usize,
    },
    ProblemFinished {
        item: BatchExportItemResult,
        index: usize,
        total: usize,
    },
    Cancelled {
        completed: usize,
        total: usize,
    },
    AllFinished {
        exported: usize,
        skipped: usize,
        failed: usize,
        cancelled: usize,
        total: usize,
        output_dir: String,
    },
}

/// Aggregated result returned by [`crate::export_oj_packages_batch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchExportOjResult {
    pub ok: bool,
    pub format: OjFormat,
    pub output_dir: String,
    pub cancelled: bool,
    pub total: usize,
    pub exported: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled_count: usize,
    pub items: Vec<BatchExportItemResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PackageWarning>,
}

/// Detected archive format when inspecting a `.zip` file's central directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DetectedArchiveKind {
    Xcpc,
    Polygon,
    Unknown,
}

/// Whether an XCPC native package archive contains a single problem or an entire contest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum XcpcPackageKind {
    Problem,
    Contest,
}

/// Top-level `xcpc-package.toml` manifest embedded in every XCPC native package archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XcpcPackageManifest {
    pub format_version: u32,
    pub kind: XcpcPackageKind,
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_at: Option<String>,
    pub exporter_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

/// Options controlling [`crate::export_xcpc_package`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportXcpcOptions {
    /// Target `.zip` file path (or an existing directory where `<id>.xcpc.zip` is created).
    pub output_path: PathBuf,
}

/// One exported XCPC native ZIP artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportXcpcArtifact {
    pub kind: XcpcPackageKind,
    pub id: String,
    pub title: String,
    pub zip_path: String,
    pub files_count: usize,
    pub problems_count: usize,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_commit: Option<String>,
    pub exporter_version: String,
}

/// Result returned by [`crate::export_xcpc_package`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportXcpcResult {
    pub exporter_version: String,
    pub artifacts: Vec<ExportXcpcArtifact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PackageWarning>,
}

/// Aggregated result returned by [`crate::export_xcpc_packages_batch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchExportXcpcResult {
    pub ok: bool,
    pub output_dir: String,
    pub cancelled: bool,
    pub total: usize,
    pub exported: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled_count: usize,
    pub items: Vec<BatchExportItemResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PackageWarning>,
}

/// Options controlling [`crate::import_xcpc_package`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportXcpcOptions {
    /// Explicit target slug (for single problem) or contest ID (for contest).
    /// When `None`, uses `id` from `xcpc-package.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    /// Optional persistent group name to assign to imported problem(s).
    /// Takes precedence over automatic contest-name grouping when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// When `true`, disables automatic grouping by contest name for contest imports.
    #[serde(default)]
    pub no_auto_group: bool,
    /// Maximum total uncompressed bytes allowed from the ZIP (default: 512 MiB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_uncompressed_bytes: Option<u64>,
    /// Maximum number of entries allowed in the ZIP (default: 8192).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entry_count: Option<usize>,
}

/// Result returned by [`crate::import_xcpc_package`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportXcpcResult {
    pub kind: XcpcPackageKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub problems: Vec<ImportedProblemSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PackageWarning>,
}
