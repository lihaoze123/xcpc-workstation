//! Workspace lifecycle, native folder dialogs, CLI install, trace export, and file watcher bridge.

use std::sync::Arc;

use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use xcpc_app::{
    ActionResult, DialogLabelsJs, PickedFolder, TraceExportResultJs, WatchEventJs, WorkspaceInfo,
};

use crate::Preview;
use crate::bridge::label_or;
use crate::types::CliStatusJs;

pub(crate) async fn trace_export_dialog(
    js_events_json: String,
    js_clock_offset_us: f64,
    title: String,
    button: String,
) -> TraceExportResultJs {
    let js_events: Vec<xcpc_trace::JsTraceEvent> =
        serde_json::from_str(&js_events_json).unwrap_or_default();
    let dialog = SaveDialog::new()
        .title(title)
        .button_label(button)
        .file_name("xcpc-trace.json")
        .filter(FileFilter::new("Chrome Trace JSON", ["json"]));
    let picked = match pick_save_path(dialog).await {
        Ok(Some(path)) => path,
        Ok(None) => {
            return TraceExportResultJs {
                ok: false,
                cancelled: true,
                path: None,
                bytes: 0,
                error: None,
            };
        }
        Err(err) => {
            return TraceExportResultJs {
                ok: false,
                cancelled: false,
                path: None,
                bytes: 0,
                error: Some(err),
            };
        }
    };
    match xcpc_trace::export_to_file(&picked, &js_events, js_clock_offset_us) {
        Ok(bytes) => TraceExportResultJs {
            ok: true,
            cancelled: false,
            path: Some(picked.display().to_string()),
            bytes: bytes as u32,
            error: None,
        },
        Err(err) => TraceExportResultJs {
            ok: false,
            cancelled: false,
            path: None,
            bytes: 0,
            error: Some(err.to_string()),
        },
    }
}

pub(crate) async fn open_workspace(
    this: Instance<Preview>,
    path: String,
    read_only: bool,
) -> WorkspaceInfo {
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let (state, generation, token) = this.with(|p| {
        let token = p.app.state.begin_workspace_transition();
        (p.app.state.clone(), p.app.generation.clone(), token)
    });
    blocking(move || {
        xcpc_app::AppController::open_workspace_with_token(
            &state,
            &generation,
            path,
            read_only,
            token,
        )
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn init_workspace(
    this: Instance<Preview>,
    path: String,
    template: Option<String>,
) -> WorkspaceInfo {
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let (state, generation, token) = this.with(|p| {
        let token = p.app.state.begin_workspace_transition();
        (p.app.state.clone(), p.app.generation.clone(), token)
    });
    blocking(move || {
        xcpc_app::AppController::init_workspace_with_token(
            &state,
            &generation,
            path,
            template,
            token,
        )
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn init_training_workspace(
    this: Instance<Preview>,
    path: String,
    template: Option<String>,
) -> WorkspaceInfo {
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let (state, generation, token) = this.with(|p| {
        let token = p.app.state.begin_workspace_transition();
        (p.app.state.clone(), p.app.generation.clone(), token)
    });
    blocking(move || {
        xcpc_app::AppController::init_training_workspace_with_token(
            &state,
            &generation,
            path,
            template,
            token,
        )
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn quick_start_personal_workspace(this: Instance<Preview>) -> WorkspaceInfo {
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let (state, generation, token) = this.with(|p| {
        let token = p.app.state.begin_workspace_transition();
        (p.app.state.clone(), p.app.generation.clone(), token)
    });
    blocking(move || {
        xcpc_app::AppController::quick_start_personal_workspace_with_token(
            &state,
            &generation,
            token,
        )
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn init_example_workspace(
    this: Instance<Preview>,
    dir: String,
    template: Option<String>,
    language: Option<String>,
) -> WorkspaceInfo {
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let (state, generation, token) = this.with(|p| {
        let token = p.app.state.begin_workspace_transition();
        (p.app.state.clone(), p.app.generation.clone(), token)
    });
    blocking(move || {
        xcpc_app::AppController::init_example_workspace_with_token(
            &state,
            &generation,
            dir,
            template,
            language,
            token,
        )
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn pick_folder(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> PickedFolder {
    if this.is_disposed() {
        return PickedFolder {
            cancelled: true,
            ..Default::default()
        };
    }
    let start = this.with(|p| p.app.state.workspace_root());
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "选择工作区目录",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "选择",
    );
    let mut dialog = OpenDialog::folders().title(title).button_label(button);
    if let Some(dir) = start.as_ref().and_then(|r| r.parent()) {
        dialog = dialog.directory(dir);
    }
    match pick_paths(dialog).await {
        Ok(Some(paths)) => {
            let Some(dir) = paths.into_iter().next() else {
                return PickedFolder {
                    cancelled: true,
                    ..Default::default()
                };
            };
            xcpc_app::AppController::probe_workspace_folder(&dir)
        }
        Ok(None) => PickedFolder {
            cancelled: true,
            ..Default::default()
        },
        Err(e) => PickedFolder {
            cancelled: false,
            error: Some(e),
            ..Default::default()
        },
    }
}

pub(crate) async fn pick_workspace(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> WorkspaceInfo {
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let start = this.with(|p| p.app.state.workspace_root());
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "打开工作区",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "打开",
    );
    let mut dialog = OpenDialog::folders().title(title).button_label(button);
    if let Some(dir) = start.as_ref().and_then(|r| r.parent()) {
        dialog = dialog.directory(dir);
    }
    let picked = pick_paths(dialog).await;
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let dir = match picked {
        Ok(Some(paths)) => paths.into_iter().next(),
        Ok(None) => None,
        Err(e) => {
            return this.with(|p| WorkspaceInfo {
                error: Some(e),
                ..p.workspace()
            });
        }
    };
    let Some(dir) = dir else {
        return this.with(|p| p.workspace());
    };
    let (state, generation, token) = this.with(|p| {
        let token = p.app.state.begin_workspace_transition();
        (p.app.state.clone(), p.app.generation.clone(), token)
    });
    blocking(move || {
        xcpc_app::AppController::discover_and_switch_workspace_with_token(
            &state,
            &generation,
            &dir,
            token,
        )
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn close_workspace(this: Instance<Preview>) -> WorkspaceInfo {
    if this.is_disposed() {
        return WorkspaceInfo::default();
    }
    let (state, generation, token) = this.with(|p| {
        let token = p.app.state.begin_workspace_transition();
        (p.app.state.clone(), p.app.generation.clone(), token)
    });
    blocking(move || {
        xcpc_app::AppController::close_workspace_with_token(&state, &generation, token)
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn cli_status_async(this: Instance<Preview>) -> CliStatusJs {
    if this.is_disposed() {
        return CliStatusJs::default();
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || {
        let status = state.cli_status();
        CliStatusJs {
            path: status.path,
            needs_update: status.needs_update,
            snippet: status.snippet,
        }
    })
    .await
    .unwrap_or_default()
}

pub(crate) async fn install_cli_async(this: Instance<Preview>) -> ActionResult {
    if this.is_disposed() {
        return ActionResult::err("disposed", "preview disposed");
    }
    let data = this.with(|p| p.app.state.data_dir.clone());
    blocking(
        move || match xcpc_app::cli_install::install(data.as_deref()) {
            Ok(()) => ActionResult::ok(),
            Err(e) => ActionResult::err("cli_install", e.to_string()),
        },
    )
    .await
    .unwrap_or_else(|_| ActionResult::err("io", "CLI installation interrupted"))
}

pub(crate) async fn next_change(this: Instance<Preview>) -> WatchEventJs {
    if this.is_disposed() {
        return WatchEventJs {
            kind: "closed".into(),
            paths: Vec::new(),
        };
    }
    let (weak_state, session) = this.with(|p| {
        let session = p.app.state.watch_session();
        (Arc::downgrade(&p.app.state), session)
    });
    let Some(session) = session else {
        return WatchEventJs {
            kind: "closed".into(),
            paths: Vec::new(),
        };
    };
    let session_id = session.id;
    let rx = session.rx;
    blocking(move || {
        let event = {
            let guard = match rx.lock() {
                Ok(g) => g,
                Err(_) => {
                    return WatchEventJs {
                        kind: "closed".into(),
                        paths: Vec::new(),
                    };
                }
            };
            match guard.recv() {
                Ok(ev) => ev,
                Err(_) => {
                    return WatchEventJs {
                        kind: "closed".into(),
                        paths: Vec::new(),
                    };
                }
            }
        };
        let Some(state) = weak_state.upgrade() else {
            return WatchEventJs {
                kind: "closed".into(),
                paths: Vec::new(),
            };
        };
        state.apply_watch_event(session_id, event)
    })
    .await
    .unwrap_or_else(|_| WatchEventJs {
        kind: "closed".into(),
        paths: Vec::new(),
    })
}
