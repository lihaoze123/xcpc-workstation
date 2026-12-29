//! Focused domain bridge submodules delegated to by `#[class] impl Preview`.

pub mod ai;
pub mod info;
pub mod plugins;
pub mod polygon;
pub mod practice;
pub mod preview;
pub mod problems;
pub mod snippets;
pub mod training;
pub mod workspace;

use std::path::PathBuf;

use nsh_core::prelude::reveal_path;

pub(crate) async fn open_in_external_editor(path: PathBuf) -> Result<(), String> {
    let clean = xcpc_app::file_transfer::strip_verbatim_prefix(&path);
    if xcpc_app::open_path_in_default_app(&clean).is_ok() {
        return Ok(());
    }
    reveal_path(clean).await
}

pub(crate) fn label_or<'a>(opt: Option<&'a str>, fallback: &'a str) -> &'a str {
    opt.map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}
