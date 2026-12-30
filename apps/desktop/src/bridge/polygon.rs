//! Local Polygon toolchain, C++ environment doctor, package import/export, sanitizer, and audit bridge.

use std::path::PathBuf;

use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use xcpc_app::{
    ActionResult, ContestAuditResultJs, DialogLabelsJs, EditorSetupResultJs, EnvDoctorResultJs,
    ExportOjResultJs, ExternalContestReportResultJs, ExternalProblemReportResultJs,
    PackageInspectionResultJs, PchBuildActionResultJs, PchCleanActionResultJs, PickedFolder,
    PickedPathsJs, PolygonImportResultJs, SanitizerReportResultJs, SaveReportResultJs,
    ToolchainStatusJs,
};

use crate::Preview;
use crate::bridge::{label_or, open_in_external_editor};

pub(crate) async fn toolchain_status_async(this: Instance<Preview>) -> ToolchainStatusJs {
    if this.is_disposed() {
        return ToolchainStatusJs::default();
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.toolchain_status())
        .await
        .unwrap_or_default()
}

pub(crate) async fn env_doctor_async(
    this: Instance<Preview>,
    target_dir: Option<String>,
    companion_port: Option<u32>,
) -> EnvDoctorResultJs {
    if this.is_disposed() {
        return EnvDoctorResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    let port = companion_port.and_then(|p| u16::try_from(p).ok());
    blocking(move || state.env_doctor(target_dir, port))
        .await
        .unwrap_or_else(|e| EnvDoctorResultJs::err("io", format!("env doctor task failed: {e}")))
}

pub(crate) async fn env_pch_build_async(
    this: Instance<Preview>,
    force: bool,
) -> PchBuildActionResultJs {
    if this.is_disposed() {
        return PchBuildActionResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.env_pch_build(force))
        .await
        .unwrap_or_else(|e| {
            PchBuildActionResultJs::err("io", format!("env pch build task failed: {e}"))
        })
}

pub(crate) async fn env_pch_clean_async(
    this: Instance<Preview>,
    fingerprint: Option<String>,
) -> PchCleanActionResultJs {
    if this.is_disposed() {
        return PchCleanActionResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.env_pch_clean(fingerprint))
        .await
        .unwrap_or_else(|e| {
            PchCleanActionResultJs::err("io", format!("env pch clean task failed: {e}"))
        })
}

pub(crate) async fn env_setup_async(
    this: Instance<Preview>,
    target_dir: Option<String>,
    editor: Option<String>,
) -> EditorSetupResultJs {
    if this.is_disposed() {
        return EditorSetupResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.env_setup(target_dir, editor))
        .await
        .unwrap_or_else(|e| EditorSetupResultJs::err("io", format!("env setup task failed: {e}")))
}

pub(crate) async fn inspect_package_async(
    this: Instance<Preview>,
    slug: String,
    contest_id: Option<String>,
) -> PackageInspectionResultJs {
    if this.is_disposed() {
        return PackageInspectionResultJs {
            ok: false,
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.inspect_package_in(&slug, contest_id.as_deref()))
        .await
        .unwrap_or_else(|e| PackageInspectionResultJs {
            ok: false,
            error: Some(format!("inspect_package task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn open_package_file(
    this: Instance<Preview>,
    slug: String,
    rel_path: String,
) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let resolved = this.with(|p| p.app.state.resolve_package_file(&slug, &rel_path));
    let path = match resolved {
        Ok(p) => p,
        Err(err) => return err,
    };
    let res = if path.is_dir() {
        reveal_path(path).await
    } else {
        open_in_external_editor(path).await
    };
    match res {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::err("io", e),
    }
}

pub(crate) async fn pick_package_attachment_dialog(
    this: Instance<Preview>,
    slug: String,
    title: Option<String>,
) -> ActionResult {
    if this.is_disposed() {
        return ActionResult {
            ok: false,
            code: Some("cancelled".into()),
            error: None,
            referencing_contests: Vec::new(),
        };
    }
    let dialog = OpenDialog::files().title(title.as_deref().unwrap_or("选择选手附件"));
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(err) => {
            return ActionResult {
                ok: false,
                code: Some("dialog_error".into()),
                error: Some(err),
                referencing_contests: Vec::new(),
            };
        }
    };
    let Some(path) = picked else {
        return ActionResult {
            ok: false,
            code: Some("cancelled".into()),
            error: None,
            referencing_contests: Vec::new(),
        };
    };
    if this.is_disposed() {
        return ActionResult {
            ok: false,
            code: Some("cancelled".into()),
            error: None,
            referencing_contests: Vec::new(),
        };
    }
    let src_path = path.to_string_lossy().into_owned();
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.import_package_attachment(&slug, &src_path, None))
        .await
        .unwrap_or_else(|e| ActionResult {
            ok: false,
            code: Some("internal".into()),
            error: Some(e.to_string()),
            referencing_contests: Vec::new(),
        })
}

pub(crate) async fn pick_and_import_polygon(
    this: Instance<Preview>,
    target_id: Option<String>,
    labels: Option<DialogLabelsJs>,
) -> PolygonImportResultJs {
    if this.is_disposed() {
        return PolygonImportResultJs {
            ok: false,
            cancelled: true,
            ..Default::default()
        };
    }
    let precheck = this.with(|p| p.app.state.validate_polygon_import_writable());
    if let Err((code, error, detail)) = precheck {
        return PolygonImportResultJs {
            ok: false,
            cancelled: false,
            code: Some(code),
            error: Some(error),
            detail: Some(detail),
            ..Default::default()
        };
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "导入题包（XCPC / Polygon）",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "导入",
    );
    let filter = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "题目或比赛压缩包",
    );
    let dialog = OpenDialog::files()
        .title(title)
        .button_label(button)
        .filter(FileFilter::new(filter, ["zip"]));
    let picked = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(e) => {
            return PolygonImportResultJs {
                ok: false,
                cancelled: false,
                code: Some("io".into()),
                error: Some(e.clone()),
                detail: Some(e),
                ..Default::default()
            };
        }
    };
    let Some(zip_path) = picked else {
        return PolygonImportResultJs {
            ok: false,
            cancelled: true,
            ..Default::default()
        };
    };
    if this.is_disposed() {
        return PolygonImportResultJs {
            ok: false,
            cancelled: true,
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.import_polygon(&zip_path, target_id))
        .await
        .unwrap_or_else(|e| PolygonImportResultJs {
            ok: false,
            cancelled: false,
            code: Some("io".into()),
            error: Some(format!("导入任务执行失败：{e}")),
            detail: Some(format!("polygon import task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn import_polygon(
    this: Instance<Preview>,
    zip_path: String,
    target_id: Option<String>,
) -> PolygonImportResultJs {
    if this.is_disposed() {
        return PolygonImportResultJs {
            ok: false,
            cancelled: true,
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    let path = PathBuf::from(zip_path);
    blocking(move || state.import_polygon(&path, target_id))
        .await
        .unwrap_or_else(|e| PolygonImportResultJs {
            ok: false,
            cancelled: false,
            code: Some("io".into()),
            error: Some(format!("导入任务执行失败：{e}")),
            detail: Some(format!("polygon import task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn export_oj_package(
    this: Instance<Preview>,
    format: String,
    target: String,
    id: String,
) -> ExportOjResultJs {
    if this.is_disposed() {
        return ExportOjResultJs {
            ok: false,
            format,
            code: Some("disposed".into()),
            error: Some("窗口已关闭".into()),
            detail: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    let fmt_fallback = format.clone();
    blocking(move || state.export_oj_package(&format, &target, &id))
        .await
        .unwrap_or_else(|e| ExportOjResultJs {
            ok: false,
            format: fmt_fallback,
            code: Some("io".into()),
            error: Some(format!("导出任务执行失败：{e}")),
            detail: Some(format!("oj package export task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn sanitize_problem(
    this: Instance<Preview>,
    slug: String,
    tests: Option<Vec<String>>,
    solutions: Option<Vec<String>>,
) -> SanitizerReportResultJs {
    if this.is_disposed() {
        return SanitizerReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.sanitize_problem(&slug, tests, solutions))
        .await
        .unwrap_or_else(|e| {
            SanitizerReportResultJs::err("io", format!("sanitizer task failed: {e}"))
        })
}

pub(crate) async fn pick_cpp_files(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> PickedPathsJs {
    if this.is_disposed() {
        return PickedPathsJs {
            cancelled: true,
            paths: Vec::new(),
            error: None,
        };
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "选择外部解法文件",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "选择",
    );
    let filter = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "C++ 源码",
    );
    let dialog = OpenDialog::files()
        .multiple(true)
        .title(title)
        .button_label(button)
        .filter(FileFilter::new(filter, ["cpp", "cc", "cxx"]));
    match pick_paths(dialog).await {
        Ok(Some(paths)) if !paths.is_empty() => PickedPathsJs {
            cancelled: false,
            paths: paths
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            error: None,
        },
        Ok(_) => PickedPathsJs {
            cancelled: true,
            paths: Vec::new(),
            error: None,
        },
        Err(e) => PickedPathsJs {
            cancelled: false,
            paths: Vec::new(),
            error: Some(e),
        },
    }
}

pub(crate) async fn pick_external_folder(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> PickedFolder {
    if this.is_disposed() {
        return PickedFolder::default();
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "选择验题人解法目录",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "选择",
    );
    let dialog = OpenDialog::folders().title(title).button_label(button);
    match pick_paths(dialog).await {
        Ok(Some(mut paths)) if !paths.is_empty() => PickedFolder {
            cancelled: false,
            path: paths.remove(0).to_string_lossy().into_owned(),
            error: None,
            ..Default::default()
        },
        Ok(_) => PickedFolder {
            cancelled: true,
            ..Default::default()
        },
        Err(e) => PickedFolder {
            cancelled: false,
            path: String::new(),
            error: Some(e),
            ..Default::default()
        },
    }
}

pub(crate) async fn run_external_problem_solutions(
    this: Instance<Preview>,
    slug: String,
    files: Vec<String>,
    auto_build: bool,
) -> ExternalProblemReportResultJs {
    if this.is_disposed() {
        return ExternalProblemReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    let file_paths: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
    blocking(move || state.run_external_problem_solutions(&slug, &file_paths, auto_build))
        .await
        .unwrap_or_else(|e| {
            ExternalProblemReportResultJs::err("io", format!("external run task failed: {e}"))
        })
}

pub(crate) async fn run_external_contest_solutions(
    this: Instance<Preview>,
    contest_id: String,
    dir: String,
    auto_build: bool,
) -> ExternalContestReportResultJs {
    if this.is_disposed() {
        return ExternalContestReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    let dir_path = PathBuf::from(dir);
    blocking(move || state.run_external_contest_solutions(&contest_id, &dir_path, auto_build))
        .await
        .unwrap_or_else(|e| {
            ExternalContestReportResultJs::err(
                "io",
                format!("external contest run task failed: {e}"),
            )
        })
}

pub(crate) async fn audit_contest(
    this: Instance<Preview>,
    contest_id: String,
) -> ContestAuditResultJs {
    if this.is_disposed() {
        return ContestAuditResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.audit_contest(&contest_id))
        .await
        .unwrap_or_else(|e| {
            ContestAuditResultJs::err("io", format!("contest audit task failed: {e}"))
        })
}

pub(crate) async fn save_markdown_report(
    this: Instance<Preview>,
    suggested_name: String,
    content: String,
    labels: Option<DialogLabelsJs>,
) -> SaveReportResultJs {
    if this.is_disposed() {
        return SaveReportResultJs {
            ok: false,
            cancelled: true,
            path: None,
            error: None,
        };
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "导出 Markdown 报告",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "导出",
    );
    let filter = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "Markdown 文件",
    );
    let dialog = SaveDialog::new()
        .title(title)
        .button_label(button)
        .file_name(suggested_name)
        .filter(FileFilter::new(filter, ["md"]));
    let picked = match pick_save_path(dialog).await {
        Ok(Some(path)) => path,
        Ok(None) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: true,
                path: None,
                error: None,
            };
        }
        Err(e) => {
            return SaveReportResultJs {
                ok: false,
                cancelled: false,
                path: None,
                error: Some(e),
            };
        }
    };
    let path_str = picked.to_string_lossy().into_owned();
    let write_res =
        blocking(move || xcpc_app::file_transfer::write_atomic_file(&picked, content.as_bytes()))
            .await;
    match write_res {
        Ok(Ok(())) => SaveReportResultJs {
            ok: true,
            cancelled: false,
            path: Some(path_str),
            error: None,
        },
        Ok(Err(e)) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(e),
        },
        Err(e) => SaveReportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            error: Some(format!("save markdown task failed: {e}")),
        },
    }
}
