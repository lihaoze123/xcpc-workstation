//! Problem assets, batch event streaming, contest freeze, template dialogs, and cold-start snapshot bridge.

use nsh_core::element::JsError;
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use xcpc_app::{
    ActionResult, BatchTaskEventJs, BatchTaskSnapshotJs, DialogLabelsJs, FreezeResultJs,
    ProblemAssetJs,
};

use crate::Preview;
use crate::bridge::{label_or, open_in_external_editor};

pub(crate) async fn next_batch_event(this: Instance<Preview>, task_id: u32) -> BatchTaskEventJs {
    if this.is_disposed() {
        return BatchTaskEventJs::closed(task_id, BatchTaskSnapshotJs::default());
    }
    let (rx_opt, fallback_snap) = this.with(|p| p.app.state.batch_event_receiver(task_id));
    let fallback_snap: BatchTaskSnapshotJs = fallback_snap;
    let Some(rx) = rx_opt else {
        return BatchTaskEventJs::closed(task_id, fallback_snap);
    };
    blocking(move || {
        let guard = match rx.lock() {
            Ok(g) => g,
            Err(_) => return BatchTaskEventJs::closed(task_id, fallback_snap),
        };
        match guard.recv() {
            Ok(ev) => ev,
            Err(_) => BatchTaskEventJs::closed(task_id, fallback_snap),
        }
    })
    .await
    .unwrap_or_else(|_| BatchTaskEventJs::closed(task_id, BatchTaskSnapshotJs::default()))
}

pub(crate) async fn pick_and_import_image(
    this: Instance<Preview>,
    target: String,
    id: String,
    label: Option<String>,
    labels: Option<DialogLabelsJs>,
) -> Result<Option<String>, JsError> {
    if this.is_disposed() {
        return Err(JsError::Error("preview disposed".into()));
    }
    // Fail fast before opening the dialog if the workspace is read-only or contest frozen.
    let check = this.with(|p| {
        p.app
            .state
            .validate_image_target(&target, &id, label.as_deref())
    });
    if let Err(err) = check {
        return Err(JsError::Error(err));
    }
    let title = label_or(labels.as_ref().and_then(|l| l.title.as_deref()), "插入图片");
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "插入",
    );
    let filter = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "图片文件",
    );
    let dialog = OpenDialog::files()
        .title(title)
        .button_label(button)
        .filter(FileFilter::new(
            filter,
            ["png", "jpg", "jpeg", "svg", "webp", "pdf"],
        ));
    let picked = pick_paths(dialog).await.map_err(JsError::Error)?;
    let Some(src_path) = picked.and_then(|paths| paths.into_iter().next()) else {
        return Ok(None);
    };
    if this.is_disposed() {
        return Err(JsError::Error("preview disposed".into()));
    }
    let state = this.with(|p| p.app.state.clone());
    let rel = blocking(move || state.import_image_file(&target, &id, label.as_deref(), &src_path))
        .await
        .map_err(|e| JsError::Error(format!("image import task failed: {e}")))?
        .map_err(JsError::Error)?;
    Ok(Some(rel))
}

pub(crate) async fn list_problem_assets(
    this: Instance<Preview>,
    target: String,
    id: String,
    label: Option<String>,
) -> Vec<ProblemAssetJs> {
    if this.is_disposed() {
        return Vec::new();
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.list_problem_assets(&target, &id, label.as_deref()))
        .await
        .unwrap_or_default()
}

pub(crate) async fn freeze_contest(this: Instance<Preview>, id: String) -> FreezeResultJs {
    if this.is_disposed() {
        return FreezeResultJs {
            ok: false,
            frozen: false,
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.freeze_contest(&id))
        .await
        .unwrap_or_else(|e| FreezeResultJs {
            ok: false,
            frozen: false,
            error: Some(format!("freeze task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn open_template_file(this: Instance<Preview>, name: String) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let resolved = this.with(|p| p.app.state.resolve_template_file(&name));
    let path = match resolved {
        Ok(p) => p,
        Err(err) => return err,
    };
    match open_in_external_editor(path).await {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::err("io", e),
    }
}

pub(crate) async fn open_contest_template_file(
    this: Instance<Preview>,
    contest_id: String,
) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let resolved = this.with(|p| p.app.state.resolve_contest_template_file(&contest_id));
    let path = match resolved {
        Ok(p) => p,
        Err(err) => return err,
    };
    match open_in_external_editor(path).await {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::err("io", e),
    }
}

pub(crate) async fn pick_and_import_template_image(
    this: Instance<Preview>,
    contest_id: Option<String>,
    labels: Option<DialogLabelsJs>,
) -> Result<Option<String>, JsError> {
    if this.is_disposed() {
        return Err(JsError::Error("preview disposed".into()));
    }
    let check = this.with(|p| {
        p.app
            .state
            .validate_template_image_target(contest_id.as_deref())
    });
    if let Err(err) = check {
        return Err(JsError::Error(err));
    }
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "选择模板图片",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "选择",
    );
    let filter = label_or(
        labels.as_ref().and_then(|l| l.filter_label.as_deref()),
        "图片文件",
    );
    let dialog = OpenDialog::files()
        .title(title)
        .button_label(button)
        .filter(FileFilter::new(
            filter,
            ["png", "jpg", "jpeg", "svg", "webp", "pdf"],
        ));
    let picked = pick_paths(dialog).await.map_err(JsError::Error)?;
    let Some(src_path) = picked.and_then(|paths| paths.into_iter().next()) else {
        return Ok(None);
    };
    if this.is_disposed() {
        return Err(JsError::Error("preview disposed".into()));
    }
    let state = this.with(|p| p.app.state.clone());
    let rel = blocking(move || state.import_template_image(contest_id.as_deref(), &src_path))
        .await
        .map_err(|e| JsError::Error(format!("template image import failed: {e}")))?
        .map_err(JsError::Error)?;
    Ok(Some(rel))
}

pub(crate) async fn open_preamble_file(this: Instance<Preview>) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let ensured = this.with(|p| p.app.state.ensure_preamble_file());
    let path = match ensured {
        Ok(p) => p,
        Err(err) => return err,
    };
    match open_in_external_editor(path).await {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::err("io", e),
    }
}

pub(crate) async fn save_cold_start_snapshot(
    this: Instance<Preview>,
    meta_json: String,
    pages: Vec<u32>,
    render_scale: Option<f64>,
) -> bool {
    if this.is_disposed() {
        return false;
    }
    let state = this.with(|p| p.app.state.clone());
    let scale = render_scale.unwrap_or(1.0) as f32;
    blocking(move || state.save_cold_start_snapshot(&meta_json, &pages, scale))
        .await
        .unwrap_or(false)
}
