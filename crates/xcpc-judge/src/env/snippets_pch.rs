//! The aggregate snippet header (`snippets/snippets.h`) as one precompiled header (Phase 11C
//! 第五轮批 4).
//!
//! `snippets.h` includes `<bits/stdc++.h>` and then every snippet, so a source whose first
//! `#include` is `"snippets.h"` can take all of it from one `snippets.h.gch`. GCC looks for
//! `<name>.gch` in each include directory before `<name>`, so the precompiled header lives in
//! its own cache directory put first on the include path:
//! `<cache_root>/pch-snippets/<fingerprint>/snippets.h.gch`. The fingerprint covers the
//! compiler and flags (as for `bits/stdc++.h.gch`) and the text of `snippets.h` and every
//! `<slug>/code.hpp`, so editing a snippet builds a fresh one. A header that does not compile
//! (two snippets defining one name …) leaves a `failed` marker: the source then compiles
//! `snippets.h` as usual and the compile error says why.
//!
//! Without a workspace there is no `snippets/`; a stand-in directory whose `snippets.h` only
//! includes the standard library keeps `#include "snippets.h"` working.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::cache::{default_cache_root, write_atomic};
use crate::env::pch::{PchSpec, pch_compile_flags, pch_fingerprint};
use crate::toolchain::{CompilerKind, DetectedCompiler};

/// The aggregate header's file name.
pub const SNIPPETS_HEADER: &str = "snippets.h";

/// Whether the first `#include` in `source` (comments skipped) is `"snippets.h"`.
pub fn starts_with_snippets_header(source: &str) -> bool {
    let stripped = xcpc_storage::code_hash::strip_cpp_comments(source);
    stripped
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with('#') && l[1..].trim_start().starts_with("include"))
        .is_some_and(|l| {
            let rest = l[1..].trim_start()["include".len()..].trim();
            rest == format!("\"{SNIPPETS_HEADER}\"")
        })
}

fn cache_dir(cache_root: Option<&Path>) -> PathBuf {
    cache_root
        .map(Path::to_path_buf)
        .unwrap_or_else(default_cache_root)
}

/// A directory holding a `snippets.h` that only includes the standard library.
pub fn fallback_snippets_dir(cache_root: Option<&Path>) -> Option<PathBuf> {
    let dir = cache_dir(cache_root).join("snippets-none");
    let header = dir.join(SNIPPETS_HEADER);
    let text = xcpc_storage::snippets_header_text(&[]);
    if fs::read_to_string(&header).ok().as_deref() != Some(text.as_str()) {
        fs::create_dir_all(&dir).ok()?;
        write_atomic(&header, text.as_bytes()).ok()?;
    }
    Some(dir)
}

/// The fingerprint of `snippets.h` in `snippets_dir` for `(compiler, spec)`.
fn fingerprint(compiler: &DetectedCompiler, spec: &PchSpec, snippets_dir: &Path) -> Option<String> {
    let header = fs::read(snippets_dir.join(SNIPPETS_HEADER)).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-snippets-pch-v1\0");
    hasher.update(pch_fingerprint(compiler, spec).as_bytes());
    hasher.update(b"\0");
    hasher.update(&header);
    let mut codes: Vec<PathBuf> = fs::read_dir(snippets_dir)
        .ok()?
        .flatten()
        .map(|e| e.path().join("code.hpp"))
        .filter(|p| p.is_file())
        .collect();
    codes.sort();
    for code in codes {
        hasher.update(b"\0");
        hasher.update(code.to_string_lossy().as_bytes());
        hasher.update(b"\0");
        hasher.update(fs::read(&code).unwrap_or_default());
    }
    Some(format!("{:x}", hasher.finalize())[..16].to_owned())
}

/// The directory holding `snippets.h.gch` for the header in `snippets_dir`, building it the
/// first time. `None` when the compiler is not GCC, there is no header, or it did not compile.
pub fn ensure_snippets_pch(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    snippets_dir: &Path,
    cache_root: Option<&Path>,
) -> Option<PathBuf> {
    if compiler.kind != CompilerKind::Gpp {
        return None;
    }
    let fp = fingerprint(compiler, spec, snippets_dir)?;
    let dir = cache_dir(cache_root).join("pch-snippets").join(fp);
    let gch = dir.join(format!("{SNIPPETS_HEADER}.gch"));
    if gch.is_file() {
        return Some(dir);
    }
    let failed = dir.join("failed");
    if failed.is_file() {
        return None;
    }
    fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(format!(".{SNIPPETS_HEADER}.{}.tmp.gch", std::process::id()));
    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    cmd.arg("-x").arg("c++-header");
    for f in pch_compile_flags(spec) {
        cmd.arg(f);
    }
    cmd.arg("-I")
        .arg(xcpc_storage::strip_verbatim_prefix(snippets_dir))
        .arg(xcpc_storage::strip_verbatim_prefix(
            &snippets_dir.join(SNIPPETS_HEADER),
        ))
        .arg("-o")
        .arg(xcpc_storage::strip_verbatim_prefix(&tmp));
    let ok = cmd.output().is_ok_and(|o| o.status.success());
    if !ok || fs::rename(&tmp, &gch).is_err() {
        let _ = fs::remove_file(&tmp);
        let _ = write_atomic(&failed, b"");
        return None;
    }
    Some(dir)
}
