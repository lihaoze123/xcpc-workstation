//! 复制代码 for a solution that starts with `#include "snippets.h"` (Phase 11C 第五轮批 4):
//! only the snippets it uses are expanded (by the names they declare, plus what they include),
//! and the single file is compiled once to make sure. When it does not compile, every snippet
//! is expanded instead and the caller says so. Shared by the practice window and
//! `xcpc run --bundle`.

use std::fs;
use std::path::{Path, PathBuf};

use xcpc_domain::{BundleOptions, BundleResult};
use xcpc_storage::Workspace;

use crate::env::{starts_with_snippets_header, sync_snippets_header_checked};
use crate::error::{Result, io_err};
use crate::practice::{PracticeCompileOptions, compile_practice_cpp};

/// A bundle of a `snippets.h` solution.
#[derive(Debug, Clone)]
pub struct SnippetsBundle {
    pub result: BundleResult,
    /// The used snippets could not be told apart: every snippet was expanded.
    pub all_snippets: bool,
}

/// `source` with its `#include "snippets.h"` line turned into the standard library plus the
/// `used` snippets' includes.
pub fn replace_snippets_include(source: &str, used: &[String]) -> String {
    let mut done = false;
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        let t = line.trim();
        let is_it = t.starts_with('#')
            && t[1..].trim_start().starts_with("include")
            && t.ends_with("\"snippets.h\"");
        if !done && is_it {
            done = true;
            out.push_str("#include <bits/stdc++.h>\n");
            for slug in used {
                out.push_str(&format!("#include \"{slug}/code.hpp\"\n"));
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Whether a self-contained `code` compiles with the practice flags.
fn compiles(code: &str, cxx_override: Option<PathBuf>) -> bool {
    let Ok(tmp) = tempfile::tempdir() else {
        return false;
    };
    let file = tmp.path().join("bundled.cpp");
    if fs::write(&file, code).is_err() {
        return false;
    }
    let opts = PracticeCompileOptions {
        cxx_override,
        ..PracticeCompileOptions::for_source(&file)
    };
    matches!(compile_practice_cpp(&opts), Ok(Ok(_)))
}

/// Bundles `main` when it starts with `#include "snippets.h"`; `None` otherwise (bundle it
/// as usual). Without a workspace `snippets.h` is only the standard library.
pub fn bundle_snippets_solution(
    ws: Option<&Workspace>,
    main: &Path,
    opts: &BundleOptions,
    cxx_override: Option<PathBuf>,
) -> Result<Option<SnippetsBundle>> {
    let source =
        fs::read_to_string(main).map_err(|e| io_err(format!("read {}", main.display()), e))?;
    if !starts_with_snippets_header(&source) {
        return Ok(None);
    }
    let Some(ws) = ws else {
        return Ok(Some(SnippetsBundle {
            result: BundleResult {
                code: replace_snippets_include(&source, &[]),
                system_includes: vec!["bits/stdc++.h".to_owned()],
                inlined_files: Vec::new(),
                inlined_snippets: Vec::new(),
                edges: Vec::new(),
            },
            all_snippets: false,
        }));
    };
    let _ = sync_snippets_header_checked(ws, cxx_override.as_deref(), None);
    let used = xcpc_storage::used_snippets(ws, &source).unwrap_or_default();
    let trimmed = replace_snippets_include(&source, &used);
    if let Ok(res) = ws.bundle_local_source(&trimmed, main.parent(), opts)
        && compiles(&res.code, cxx_override)
    {
        return Ok(Some(SnippetsBundle {
            result: res,
            all_snippets: false,
        }));
    }
    let res = ws.bundle_local_file(main, opts)?;
    Ok(Some(SnippetsBundle {
        result: res,
        all_snippets: true,
    }))
}
