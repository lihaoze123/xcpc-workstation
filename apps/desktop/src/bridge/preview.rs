//! Preview compilation, neighbor prewarming, PDF export, reveal, and theme bridge.

use std::sync::atomic::Ordering;

use nsh_core::prelude::*;
use xcpc_app::{
    ActionResult, CancelToken, ExportBookStatusJs, PreviewRequest, PreviewResult, PreviewView,
    WorkspaceFile,
};

use crate::Preview;

pub(crate) async fn compile(
    this: Instance<Preview>,
    request: PreviewRequest,
    scale: f64,
    view: Vec<PreviewView>,
) -> PreviewResult {
    if this.is_disposed() {
        return PreviewResult::default();
    }
    let (state, generation) = this.with(|p| (p.app.state.clone(), p.app.generation.clone()));
    let my_gen = generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    blocking(move || {
        let cancel = CancelToken {
            generation: my_gen,
            latest: &generation,
        };
        if cancel.is_cancelled() {
            return PreviewResult::default();
        }
        state.run(&request, scale as f32, &view, cancel)
    })
    .await
    .unwrap_or_else(|e| PreviewResult {
        error: Some(format!("preview task failed: {e}")),
        ..Default::default()
    })
}

pub(crate) async fn prewarm_neighbors(this: Instance<Preview>, scale: f64, pages: Vec<u32>) -> u32 {
    if this.is_disposed() || pages.is_empty() {
        return 0;
    }
    let (state, generation) = this.with(|p| (p.app.state.clone(), p.app.generation.clone()));
    let expected_gen = generation.load(Ordering::Acquire);
    blocking(move || {
        let cancel = CancelToken {
            generation: expected_gen,
            latest: &generation,
        };
        state.prewarm_neighbors(scale as f32, &pages, cancel)
    })
    .await
    .unwrap_or(0)
}

pub(crate) async fn export(this: Instance<Preview>, request: PreviewRequest) -> WorkspaceFile {
    if this.is_disposed() {
        return WorkspaceFile {
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.export(&request))
        .await
        .unwrap_or_else(|e| WorkspaceFile {
            error: Some(format!("export failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn export_status_async(
    this: Instance<Preview>,
    request: PreviewRequest,
) -> ExportBookStatusJs {
    if this.is_disposed() {
        return ExportBookStatusJs::default();
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.export_status(&request))
        .await
        .unwrap_or_default()
}

pub(crate) async fn reveal_in_folder(this: Instance<Preview>, path: String) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let resolved = this.with(|p| p.app.state.resolve_reveal_path(&path));
    let abs = match resolved {
        Ok(abs) => abs,
        Err(err) => return err,
    };
    match reveal_path(abs).await {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::err("io", e),
    }
}

pub(crate) fn set_theme_preset(app: &xcpc_app::AppController, preset: String) -> ActionResult {
    let is_valid = xcpc_app::theme_config::is_valid_theme_preset(&preset);
    match app.set_theme_preset(&preset) {
        Ok(_) => ActionResult::ok(),
        Err(e) => {
            let code = if !is_valid { "invalid_arg" } else { "io" };
            ActionResult::err(code, e)
        }
    }
}

pub(crate) async fn open_theme_file(this: Instance<Preview>) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let ensured = this.with(|p| xcpc_app::ensure_theme_file(p.app.state.data_dir.as_deref()));
    let path = match ensured {
        Ok(p) => p,
        Err(e) => return ActionResult::err("io", e),
    };
    match reveal_path(path).await {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::err("io", e),
    }
}
