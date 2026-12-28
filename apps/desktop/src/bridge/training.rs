//! Training dashboard, URL resolution, OJ sync, notes asset picker, and WebView proxy fetch bridge.

use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;
use xcpc_app::{
    DialogLabelsJs, JsonReportResultJs, ResolvedProblemUrlJs, SyncReportJs, WebFetchRequestJs,
};

use crate::Preview;
use crate::bridge::label_or;

pub(crate) async fn resolve_problem_url(
    this: Instance<Preview>,
    url: String,
) -> ResolvedProblemUrlJs {
    if this.is_disposed() {
        return ResolvedProblemUrlJs {
            ok: false,
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.resolve_problem_url(&url))
        .await
        .unwrap_or_else(|e| ResolvedProblemUrlJs {
            ok: false,
            error: Some(format!("resolve problem URL failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn next_web_fetch_request(this: Instance<Preview>) -> Option<WebFetchRequestJs> {
    if this.is_disposed() {
        return None;
    }
    blocking(|| xcpc_app::DesktopWebSessionBridge::global().wait_next_request(1500))
        .await
        .ok()
        .flatten()
}

pub(crate) async fn sync_oj(
    this: Instance<Preview>,
    platform: Option<String>,
    full: bool,
) -> SyncReportJs {
    if this.is_disposed() {
        return SyncReportJs {
            ok: false,
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.sync_oj(platform, full))
        .await
        .unwrap_or_else(|e| SyncReportJs {
            ok: false,
            error: Some(format!("sync task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn startup_sync_if_enabled(this: Instance<Preview>) -> bool {
    if this.is_disposed() {
        return false;
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.startup_sync_if_enabled())
        .await
        .unwrap_or(false)
}

pub(crate) async fn training_dashboard_async(
    this: Instance<Preview>,
    window: Option<String>,
    heatmap_year: Option<i32>,
    tag_min_difficulty: Option<u32>,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs {
            ok: false,
            error: Some("Preview disposed".to_owned()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.training_dashboard(window, heatmap_year, tag_min_difficulty))
        .await
        .unwrap_or_else(|e| JsonReportResultJs {
            ok: false,
            error: Some(format!("training_dashboard_async task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn training_progression_async(
    this: Instance<Preview>,
    preset: Option<String>,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs {
            ok: false,
            error: Some("Preview disposed".to_owned()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.training_progression(preset))
        .await
        .unwrap_or_else(|e| JsonReportResultJs {
            ok: false,
            error: Some(format!("training_progression_async task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn notes_list_async(
    this: Instance<Preview>,
    req_json: String,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs {
            ok: false,
            error: Some("Preview disposed".to_owned()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.notes_list(&req_json))
        .await
        .unwrap_or_else(|e| JsonReportResultJs {
            ok: false,
            error: Some(format!("notes_list_async task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn notes_link_candidates_async(
    this: Instance<Preview>,
    query: String,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs {
            ok: false,
            error: Some("Preview disposed".to_owned()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.notes_link_candidates(&query))
        .await
        .unwrap_or_else(|e| JsonReportResultJs {
            ok: false,
            error: Some(format!("notes_link_candidates_async task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn pick_and_import_note_asset(
    this: Instance<Preview>,
    labels: Option<DialogLabelsJs>,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs {
            ok: false,
            report_json: None,
            markdown: None,
            error: Some("disposed".into()),
            code: Some("disposed".into()),
        };
    }
    let start = this.with(|p| p.app.state.workspace_root());
    let title = label_or(
        labels.as_ref().and_then(|l| l.title.as_deref()),
        "选择图片或附件",
    );
    let button = label_or(
        labels.as_ref().and_then(|l| l.button_label.as_deref()),
        "插入",
    );
    let mut dialog = OpenDialog::files().title(title).button_label(button);
    if let Some(dir) = start {
        dialog = dialog.directory(dir);
    }
    match pick_paths(dialog).await {
        Ok(Some(paths)) => {
            let Some(path) = paths.into_iter().next() else {
                return JsonReportResultJs {
                    ok: true,
                    report_json: Some(r#"{"cancelled":true}"#.into()),
                    markdown: None,
                    error: None,
                    code: None,
                };
            };
            let src = path.to_string_lossy().into_owned();
            if this.is_disposed() {
                return JsonReportResultJs {
                    ok: false,
                    report_json: None,
                    markdown: None,
                    error: Some("disposed".into()),
                    code: Some("disposed".into()),
                };
            }
            this.with(|p| p.app.notes_import_asset_file(src))
        }
        Ok(None) => JsonReportResultJs {
            ok: true,
            report_json: Some(r#"{"cancelled":true}"#.into()),
            markdown: None,
            error: None,
            code: None,
        },
        Err(e) => JsonReportResultJs {
            ok: false,
            report_json: None,
            markdown: None,
            error: Some(e),
            code: Some("dialog".into()),
        },
    }
}

pub(crate) async fn training_practice_async(this: Instance<Preview>) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs {
            ok: false,
            error: Some("Preview disposed".to_owned()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.training_practice())
        .await
        .unwrap_or_else(|e| JsonReportResultJs {
            ok: false,
            error: Some(format!("training_practice_async task failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn training_contest_binding_async(
    this: Instance<Preview>,
    contest_id: String,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs {
            ok: false,
            error: Some("Preview disposed".to_owned()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.training_contest_binding(&contest_id))
        .await
        .unwrap_or_else(|e| JsonReportResultJs {
            ok: false,
            error: Some(format!("training_contest_binding_async task failed: {e}")),
            ..Default::default()
        })
}
