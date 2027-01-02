//! Headless problem-package judging, import, and export workflows shared across CLI
//! and desktop shells.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use xcpc_judge::{
    AdoptSolutionOptions, AdoptSolutionResult, BatchBuildReport, BuildMode, BuildOptions,
    BuildReport, ExternalProblemReport, ExternalRunOptions, InitPackageOptions, InitPackageResult,
    JudgeError, PackageInspection, SanitizeOptions, SanitizerReport, StressOptions, StressResult,
    TestCasePreview,
};
use xcpc_storage::Workspace;

pub use xcpc_packages::{
    BatchExportItemStatus, BatchExportOjResult, BatchExportXcpcResult, ExportOjOptions,
    ExportOjResult, ExportTarget, ExportXcpcOptions, ExportXcpcResult, ImportXcpcOptions,
    ImportXcpcResult, OjFormat, PackageError, PackageWarning, PolygonImportKind,
    PolygonImportOptions, PolygonImportResult, XcpcPackageKind, default_batch_export_dir,
    default_batch_xcpc_export_dir, default_xcpc_export_path,
};

// ── Problem package judging ─────────────────────────────────────────────────

pub fn inspect_package(ws: &Workspace, id: &str) -> Result<PackageInspection, JudgeError> {
    xcpc_judge::inspect_package(ws, id)
}

pub fn inspect_test_case(
    ws: &Workspace,
    id: &str,
    selector: &str,
    head_lines: usize,
    tail_lines: usize,
) -> Result<TestCasePreview, JudgeError> {
    xcpc_judge::inspect_test_case(ws, id, selector, head_lines, tail_lines)
}

pub fn init_package(
    ws: &Workspace,
    id: &str,
    opts: &InitPackageOptions,
) -> Result<InitPackageResult, JudgeError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_judge::init_package_with_options(ws, id, opts)
}

pub fn sanitize_package(
    ws: &Workspace,
    id: &str,
    opts: &SanitizeOptions,
) -> Result<SanitizerReport, JudgeError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_judge::sanitize_package(ws, id, opts, None, None)
}

pub fn sanitize_packages_batch(
    ws: &Workspace,
    ids: &[String],
    opts: &SanitizeOptions,
) -> Result<BatchBuildReport, JudgeError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_judge::sanitize_packages_batch(ws, ids, opts, None, None)
}

pub fn build_package(
    ws: &Workspace,
    id: &str,
    opts: &BuildOptions,
) -> Result<BuildReport, JudgeError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    if opts.mode == BuildMode::Verify && (!opts.tests.is_empty() || !opts.solutions.is_empty()) {
        return Err(JudgeError::InvalidConfig(
            "verify mode requires full tests and full solutions (remove --tests / --solutions)"
                .to_owned(),
        ));
    }
    xcpc_judge::build_package(ws, id, opts, None, None)
}

pub fn build_packages_batch(
    ws: &Workspace,
    ids: &[String],
    opts: &BuildOptions,
) -> Result<BatchBuildReport, JudgeError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    if opts.mode == BuildMode::Verify && (!opts.tests.is_empty() || !opts.solutions.is_empty()) {
        return Err(JudgeError::InvalidConfig(
            "verify mode requires full tests and full solutions (remove --tests / --solutions)"
                .to_owned(),
        ));
    }
    xcpc_judge::build_packages_batch(ws, ids, opts, None, None)
}

pub fn stress_package(
    ws: &Workspace,
    id: &str,
    opts: &StressOptions,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<StressResult, JudgeError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_judge::stress_package(ws, id, opts, cancel)
}

pub fn verify_external_problem(
    ws: &Workspace,
    id: &str,
    files: &[PathBuf],
    opts: &ExternalRunOptions,
) -> Result<ExternalProblemReport, JudgeError> {
    if opts.auto_build && ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_judge::run_external_solutions_for_problem(ws, id, files, opts, None)
}

pub fn render_external_problem_markdown(report: &ExternalProblemReport) -> String {
    xcpc_judge::render_external_problem_markdown(report)
}

pub fn adopt_external_solution(
    ws: &Workspace,
    id: &str,
    file: &Path,
    opts: &AdoptSolutionOptions,
) -> Result<AdoptSolutionResult, JudgeError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_judge::adopt_external_solution(ws, id, file, opts)
}

// ── Package import / export ─────────────────────────────────────────────────

pub fn import_xcpc_package(
    ws: &Workspace,
    archive: &Path,
    opts: &ImportXcpcOptions,
) -> Result<ImportXcpcResult, PackageError> {
    xcpc_packages::import_xcpc_package(ws, archive, opts)
}

pub fn import_polygon(
    ws: &Workspace,
    archive: &Path,
    opts: &PolygonImportOptions,
) -> Result<PolygonImportResult, PackageError> {
    xcpc_packages::import_polygon(ws, archive, opts)
}

pub fn export_xcpc_package(
    ws: &Workspace,
    target: &ExportTarget,
    out: Option<&Path>,
) -> Result<ExportXcpcResult, PackageError> {
    let output_path = match out {
        Some(path) => path.to_path_buf(),
        None => ws
            .root()
            .join(xcpc_packages::default_xcpc_export_path(target)),
    };
    let opts = ExportXcpcOptions { output_path };
    xcpc_packages::export_xcpc_package(ws, target, &opts)
}

pub fn export_xcpc_packages_batch(
    ws: &Workspace,
    ids: &[String],
    out: Option<&Path>,
) -> Result<BatchExportXcpcResult, PackageError> {
    let output_dir = match out {
        Some(path) => path.to_path_buf(),
        None => ws
            .root()
            .join(xcpc_packages::default_batch_xcpc_export_dir()),
    };
    xcpc_packages::export_xcpc_packages_batch(ws, ids, &output_dir, None, None)
}

pub fn export_oj_package(
    ws: &Workspace,
    data_dir: Option<&Path>,
    target: &ExportTarget,
    format: OjFormat,
    out: Option<&Path>,
    force: bool,
    font_options: Option<xcpc_engine::FontOptions>,
) -> Result<ExportOjResult, PackageError> {
    let output_path = match out {
        Some(path) => path.to_path_buf(),
        None => match target {
            ExportTarget::Problem(id) => ws
                .root()
                .join(format!("build/{id}-{}.zip", format.as_str())),
            ExportTarget::Contest(id) => ws.root().join(format!("build/{id}-{}", format.as_str())),
        },
    };
    let plugin_mounts = data_dir
        .map(crate::plugins::list_plugin_template_mounts)
        .unwrap_or_default();
    let opts = ExportOjOptions {
        format,
        output_path,
        force,
        language: None,
        plugin_mounts,
        font_options,
    };
    xcpc_packages::export_oj_package(ws, target, &opts)
}

pub fn export_oj_packages_batch(
    ws: &Workspace,
    data_dir: Option<&Path>,
    ids: &[String],
    format: OjFormat,
    out: Option<&Path>,
    force: bool,
    font_options: Option<xcpc_engine::FontOptions>,
) -> Result<BatchExportOjResult, PackageError> {
    let output_path = out.map(Path::to_path_buf).unwrap_or_default();
    let plugin_mounts = data_dir
        .map(crate::plugins::list_plugin_template_mounts)
        .unwrap_or_default();
    let opts = ExportOjOptions {
        format,
        output_path,
        force,
        language: None,
        plugin_mounts,
        font_options,
    };
    xcpc_packages::export_oj_packages_batch(ws, ids, &opts, None, None)
}

pub fn export_oj_package_with_mounts(
    ws: &Workspace,
    target: &ExportTarget,
    format: OjFormat,
    output_path: PathBuf,
    force: bool,
    plugin_mounts: Vec<xcpc_engine::PluginMount>,
    font_options: Option<xcpc_engine::FontOptions>,
) -> Result<ExportOjResult, PackageError> {
    let opts = ExportOjOptions {
        format,
        output_path,
        force,
        language: None,
        plugin_mounts,
        font_options,
    };
    xcpc_packages::export_oj_package(ws, target, &opts)
}

pub fn export_oj_packages_batch_with_mounts(
    ws: &Workspace,
    ids: &[String],
    format: OjFormat,
    output_path: PathBuf,
    force: bool,
    plugin_mounts: Vec<xcpc_engine::PluginMount>,
    font_options: Option<xcpc_engine::FontOptions>,
) -> Result<BatchExportOjResult, PackageError> {
    let opts = ExportOjOptions {
        format,
        output_path,
        force,
        language: None,
        plugin_mounts,
        font_options,
    };
    xcpc_packages::export_oj_packages_batch(ws, ids, &opts, None, None)
}
