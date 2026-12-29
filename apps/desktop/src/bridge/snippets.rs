//! Algorithm snippets and Living TRD async bridge handlers.

use nsh_core::prelude::*;
use xcpc_app::{JsonReportResultJs, WorkspaceFile};

use crate::Preview;

pub(crate) async fn export_trd_pdf(this: Instance<Preview>, id: String) -> WorkspaceFile {
    if this.is_disposed() {
        return WorkspaceFile {
            error: Some("preview disposed".into()),
            ..Default::default()
        };
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.export_trd_pdf(&id))
        .await
        .unwrap_or_else(|e| WorkspaceFile {
            error: Some(format!("export trd failed: {e}")),
            ..Default::default()
        })
}

pub(crate) async fn freeze_trd(
    this: Instance<Preview>,
    id: String,
    strict: bool,
) -> JsonReportResultJs {
    if this.is_disposed() {
        return JsonReportResultJs::err("disposed", "preview disposed");
    }
    let state = this.with(|p| p.app.state.clone());
    blocking(move || state.freeze_trd(&id, strict))
        .await
        .unwrap_or_else(|e| JsonReportResultJs::err("task", format!("freeze trd failed: {e}")))
}
