//! The aggregate snippet header (`.xcpc/cache/snippets-header/snippets.h`) as one precompiled
//! header (Phase 11C 第五轮批 4).
//!
//! `snippets.h` includes `<bits/stdc++.h>` and then every snippet, so a source whose first
//! `#include` is `"snippets.h"` can take all of it from one `snippets.h.gch`. GCC looks for
//! `<name>.gch` in each include directory before `<name>`, so the precompiled header lives in
//! its own cache directory put first on the include path:
//! `<cache_root>/pch-snippets/<fingerprint>/snippets.h.gch`. The fingerprint covers the
//! compiler and flags (as for `bits/stdc++.h.gch`) and the text of `snippets.h` and every
//! `<slug>/code.hpp`, so editing a snippet builds a fresh one. If the PCH build fails, this
//! call returns `None` without writing a persistent `failed` marker: the source compiles
//! `snippets.h` as usual and subsequent calls can recover cleanly.
//!
//! Without a workspace there is no `snippets/`; a stand-in directory whose `snippets.h` only
//! includes the standard library keeps `#include "snippets.h"` working.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cache::{default_cache_root, write_atomic};
use crate::env::pch::{PchSpec, pch_compile_flags, pch_fingerprint, resolve_pch_include_dir};
use crate::toolchain::{CompilerKind, DetectedCompiler, resolve_active_compiler};

static SNIPPETS_PCH_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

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

/// The fingerprint of `snippets.h` in `header_dir` (and `<slug>/code.hpp` across `include_dirs`)
/// for `(compiler, spec)`.
fn fingerprint(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    header_dir: &Path,
    include_dirs: &[PathBuf],
) -> Option<String> {
    let header = fs::read(header_dir.join(SNIPPETS_HEADER)).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-snippets-pch-v1\0");
    hasher.update(pch_fingerprint(compiler, spec).as_bytes());
    hasher.update(b"\0");
    hasher.update(&header);
    let mut codes = BTreeSet::new();
    for dir in std::iter::once(header_dir).chain(include_dirs.iter().map(PathBuf::as_path)) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let code = entry.path().join("code.hpp");
                if code.is_file() {
                    codes.insert(code);
                }
            }
        }
    }
    for code in codes {
        hasher.update(b"\0");
        hasher.update(code.to_string_lossy().as_bytes());
        hasher.update(b"\0");
        hasher.update(fs::read(&code).unwrap_or_default());
    }
    Some(format!("{:x}", hasher.finalize())[..16].to_owned())
}

/// The directory holding `snippets.h.gch` for the header in `header_dir`, building it the
/// first time under an exclusive OS advisory lock. `None` when the compiler is not GCC, there
/// is no header, or it did not compile.
pub fn ensure_snippets_pch(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    header_dir: &Path,
    include_dirs: &[PathBuf],
    cache_root: Option<&Path>,
) -> Option<PathBuf> {
    if compiler.kind != CompilerKind::Gpp {
        return None;
    }
    let fp = fingerprint(compiler, spec, header_dir, include_dirs)?;
    let dir = cache_dir(cache_root).join("pch-snippets").join(fp);
    let gch = dir.join(format!("{SNIPPETS_HEADER}.gch"));
    if gch.is_file() {
        return Some(dir);
    }
    fs::create_dir_all(&dir).ok()?;
    let lock_file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".build.lock"))
        .ok()?;
    lock_file.lock().ok()?;
    if gch.is_file() {
        return Some(dir);
    }
    let seq = SNIPPETS_PCH_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(
        ".{SNIPPETS_HEADER}.{}.{seq}.tmp.gch",
        std::process::id()
    ));
    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    cmd.arg("-x").arg("c++-header");
    for f in pch_compile_flags(spec) {
        cmd.arg(f);
    }
    let mut seen_includes = HashSet::new();
    for inc in std::iter::once(header_dir).chain(include_dirs.iter().map(PathBuf::as_path)) {
        if seen_includes.insert(inc.to_path_buf()) {
            cmd.arg("-I").arg(xcpc_storage::strip_verbatim_prefix(inc));
        }
    }
    cmd.arg(xcpc_storage::strip_verbatim_prefix(
        &header_dir.join(SNIPPETS_HEADER),
    ))
    .arg("-o")
    .arg(xcpc_storage::strip_verbatim_prefix(&tmp));
    let ok = cmd.output().is_ok_and(|o| o.status.success());
    if !ok || fs::rename(&tmp, &gch).is_err() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    Some(dir)
}

/// Result of syncing `snippets/snippets.h` with compiler-checked filtering.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSnippetsHeaderResult {
    pub included: Vec<String>,
    pub skipped: Vec<(String, String)>,
    pub written: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedFilterResult {
    included: Vec<String>,
    skipped: Vec<(String, String)>,
}

const REASON_UNCOMPILABLE: &str = "无法单独作为头文件编译";
const REASON_CONFLICT: &str = "与其他模板存在命名冲突";

/// Checks whether a header including `<bits/stdc++.h>` followed by `slugs` passes `-fsyntax-only`.
fn header_syntax_ok(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    snippets_dir: &Path,
    bits_pch_dir: Option<&Path>,
    slugs: &[String],
) -> bool {
    let mut text = String::from("#include <bits/stdc++.h>\n");
    for slug in slugs {
        text.push_str(&format!("#include \"{slug}/code.hpp\"\n"));
    }
    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    cmd.arg("-x").arg("c++").arg("-fsyntax-only");
    for f in pch_compile_flags(spec) {
        cmd.arg(f);
    }
    if let Some(pch_dir) = bits_pch_dir {
        cmd.arg("-I")
            .arg(xcpc_storage::strip_verbatim_prefix(pch_dir));
    }
    cmd.arg("-I")
        .arg(xcpc_storage::strip_verbatim_prefix(snippets_dir))
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    child.wait().is_ok_and(|s| s.success())
}

/// Orders `slugs` so dependencies appear before dependents (stable alphabetical within ties).
fn order_snippets_topologically(
    slugs: &[String],
    sources: &BTreeMap<String, String>,
) -> Vec<String> {
    let present: HashSet<&str> = slugs.iter().map(String::as_str).collect();
    let mut deps_map: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for slug in slugs {
        let deps = sources
            .get(slug)
            .map(|src| {
                xcpc_storage::parse_snippet_deps_from_code(src)
                    .into_iter()
                    .filter(|d| d != slug && present.contains(d.as_str()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        deps_map.insert(
            slug.as_str(),
            deps.into_iter()
                .filter_map(|d| slugs.iter().find(|s| *s == &d).map(String::as_str))
                .collect(),
        );
    }

    let mut visited = HashSet::new();
    let mut visiting = HashSet::new();
    let mut ordered = Vec::with_capacity(slugs.len());

    fn visit<'a>(
        node: &'a str,
        deps_map: &BTreeMap<&'a str, Vec<&'a str>>,
        visited: &mut HashSet<&'a str>,
        visiting: &mut HashSet<&'a str>,
        ordered: &mut Vec<String>,
    ) {
        if visited.contains(node) || visiting.contains(node) {
            return;
        }
        visiting.insert(node);
        if let Some(deps) = deps_map.get(node) {
            for &dep in deps {
                visit(dep, deps_map, visited, visiting, ordered);
            }
        }
        visiting.remove(node);
        visited.insert(node);
        ordered.push(node.to_owned());
    }

    for slug in slugs {
        visit(
            slug.as_str(),
            &deps_map,
            &mut visited,
            &mut visiting,
            &mut ordered,
        );
    }
    ordered
}

fn filter_all_fingerprint(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    slugs: &[String],
    sources: &BTreeMap<String, String>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-snippets-filter-v1\0");
    hasher.update(pch_fingerprint(compiler, spec).as_bytes());
    for slug in slugs {
        hasher.update(b"\0");
        hasher.update(slug.as_bytes());
        hasher.update(b"\0");
        if let Some(code) = sources.get(slug) {
            hasher.update(code.as_bytes());
        }
    }
    format!("{:x}", hasher.finalize())[..16].to_owned()
}

fn filter_one_fingerprint(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    slug: &str,
    sources: &BTreeMap<String, String>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-snippets-filter-one-v1\0");
    hasher.update(pch_fingerprint(compiler, spec).as_bytes());
    hasher.update(b"\0");
    hasher.update(slug.as_bytes());

    // Hash the snippet itself and its transitive `#include "<dep>/code.hpp"` targets.
    let mut stack = vec![slug.to_owned()];
    let mut seen = HashSet::new();
    while let Some(cur) = stack.pop() {
        if !seen.insert(cur.clone()) {
            continue;
        }
        hasher.update(b"\0");
        hasher.update(cur.as_bytes());
        hasher.update(b"\0");
        if let Some(code) = sources.get(&cur) {
            hasher.update(code.as_bytes());
            for dep in xcpc_storage::parse_snippet_deps_from_code(code) {
                if !seen.contains(&dep) {
                    stack.push(dep);
                }
            }
        } else {
            hasher.update(b"<missing>");
        }
    }
    format!("{:x}", hasher.finalize())[..16].to_owned()
}

fn check_single_snippet_cached(
    compiler: &DetectedCompiler,
    spec: &PchSpec,
    snippets_dir: &Path,
    bits_pch_dir: Option<&Path>,
    filter_cache_dir: &Path,
    slug: &str,
    sources: &BTreeMap<String, String>,
) -> bool {
    let fp = filter_one_fingerprint(compiler, spec, slug, sources);
    let cache_file = filter_cache_dir.join(format!("one-{fp}"));
    if let Ok(raw) = fs::read_to_string(&cache_file) {
        if raw == "1" {
            return true;
        }
        if raw == "0" {
            return false;
        }
    }
    let ok = header_syntax_ok(
        compiler,
        spec,
        snippets_dir,
        bits_pch_dir,
        &[slug.to_owned()],
    );
    let _ = fs::create_dir_all(filter_cache_dir);
    let _ = write_atomic(&cache_file, if ok { b"1" } else { b"0" });
    ok
}

/// Syncs `snippets/snippets.h` so it only includes snippets that can compile cleanly as part
/// of the aggregate header.
///
/// Raw code fragments (e.g. a bare `while` loop without a surrounding function) and snippets
/// whose symbols conflict with an earlier snippet are skipped and recorded in trailing
/// comments instead of breaking every solution that starts with `#include "snippets.h"`.
///
/// Results are cached by `(compiler, flags, all snippet contents)` under
/// `<cache_root>/snippets-filter/` so repeated calls without snippet edits take <1ms and
/// spawn no compiler processes.
pub fn sync_snippets_header_checked(
    ws: &xcpc_storage::Workspace,
    cxx_override: Option<&Path>,
    cache_root: Option<&Path>,
) -> xcpc_storage::Result<SyncSnippetsHeaderResult> {
    if ws.is_read_only() {
        return Ok(SyncSnippetsHeaderResult::default());
    }
    let mut raw_slugs = Vec::new();
    let mut sources = BTreeMap::new();
    for slug in ws.list_snippets()? {
        let rel = format!("snippets/{slug}/code.hpp");
        match ws.read_text(&rel) {
            Ok(code) => {
                raw_slugs.push(slug.clone());
                sources.insert(slug, code);
            }
            Err(xcpc_storage::Error::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    if raw_slugs.is_empty() {
        let written = ws.write_snippets_header_filtered(&[], &[])?;
        return Ok(SyncSnippetsHeaderResult {
            included: Vec::new(),
            skipped: Vec::new(),
            written,
        });
    }

    let slugs = order_snippets_topologically(&raw_slugs, &sources);
    let Ok(compiler) = resolve_active_compiler(cxx_override) else {
        let written = ws.write_snippets_header_filtered(&slugs, &[])?;
        return Ok(SyncSnippetsHeaderResult {
            included: slugs,
            skipped: Vec::new(),
            written,
        });
    };

    let spec = PchSpec::default();
    let filter_cache_dir = cache_dir(cache_root).join("snippets-filter");
    let all_fp = filter_all_fingerprint(&compiler, &spec, &slugs, &sources);
    let all_cache_file = filter_cache_dir.join(format!("all-{all_fp}.json"));
    if let Ok(raw) = fs::read_to_string(&all_cache_file)
        && let Ok(cached) = serde_json::from_str::<CachedFilterResult>(&raw)
    {
        let written = ws.write_snippets_header_filtered(&cached.included, &cached.skipped)?;
        return Ok(SyncSnippetsHeaderResult {
            included: cached.included,
            skipped: cached.skipped,
            written,
        });
    }

    let snippets_dir = ws.root().join("snippets");
    let bits_pch_dir = resolve_pch_include_dir(&compiler, &spec, cache_root);

    let (included, skipped) = if header_syntax_ok(
        &compiler,
        &spec,
        &snippets_dir,
        bits_pch_dir.as_deref(),
        &slugs,
    ) {
        (slugs, Vec::new())
    } else {
        let mut candidates = Vec::new();
        let mut skipped = Vec::new();
        for slug in &slugs {
            if check_single_snippet_cached(
                &compiler,
                &spec,
                &snippets_dir,
                bits_pch_dir.as_deref(),
                &filter_cache_dir,
                slug,
                &sources,
            ) {
                candidates.push(slug.clone());
            } else {
                skipped.push((slug.clone(), REASON_UNCOMPILABLE.to_owned()));
            }
        }

        let included = if candidates.len() <= 1
            || header_syntax_ok(
                &compiler,
                &spec,
                &snippets_dir,
                bits_pch_dir.as_deref(),
                &candidates,
            ) {
            candidates
        } else {
            let mut acc = Vec::new();
            for slug in candidates {
                let mut trial = acc.clone();
                trial.push(slug.clone());
                if header_syntax_ok(
                    &compiler,
                    &spec,
                    &snippets_dir,
                    bits_pch_dir.as_deref(),
                    &trial,
                ) {
                    acc.push(slug);
                } else {
                    skipped.push((slug, REASON_CONFLICT.to_owned()));
                }
            }
            acc
        };
        (included, skipped)
    };

    let cached = CachedFilterResult {
        included: included.clone(),
        skipped: skipped.clone(),
    };
    if let Ok(json) = serde_json::to_vec(&cached) {
        let _ = fs::create_dir_all(&filter_cache_dir);
        let _ = write_atomic(&all_cache_file, &json);
    }

    let written = ws.write_snippets_header_filtered(&included, &skipped)?;
    Ok(SyncSnippetsHeaderResult {
        included,
        skipped,
        written,
    })
}
