//! Desktop-specific JavaScript-facing data transfer objects.
//!
//! All core DTOs live in `crates/xcpc-app` behind its optional `nsh` feature and are
//! re-exported directly from `crate::lib`. Only desktop-only types remain here.

use nsh_core::prelude::*;

#[derive(Debug, Clone, Default, JsObject)]
pub struct CliStatusJs {
    pub path: String,
    pub needs_update: bool,
    pub snippet: String,
}

#[derive(Debug, Clone, Default, JsObject)]
pub struct WebviewSandboxStatusJs {
    pub available: bool,
    pub reason: String,
    pub detail: String,
}
