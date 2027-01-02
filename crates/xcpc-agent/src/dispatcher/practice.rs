//! Shared `run_practice` and `stress_practice` tools over `xcpc_judge::practice` (Phase 12A).
//!
//! Exposed symmetrically to both `xcpc mcp` and the built-in AI Agent's `xcpc` gateway.
//! Supports atomic cancellation via `Option<Arc<AtomicBool>>`, workspace + configured practice root
//! path sandboxing, `<workspace>/snippets/` auto-include, and read-only enforcement for hack saving.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Map, Value, json};
use xcpc_judge::{
    CppStd, DEFAULT_PRACTICE_CHECKER, DEFAULT_PRACTICE_MEMORY_LIMIT_MB,
    DEFAULT_PRACTICE_TIME_LIMIT_MS, DEFAULT_STRESS_MAX_ITERATIONS, DEFAULT_STRESS_TIMEOUT_SECS,
    PracticeCounterexample, PracticeRunRequest, PracticeSampleCase, PracticeStressRequest,
    run_cpp_samples, run_cpp_stress,
};
use xcpc_storage::{
    DEFAULT_PRACTICE_SOURCE_FILE, Workspace, detect_practice_dir, expand_tilde, read_practice_meta,
    save_hack_to_samples,
};

use super::core::{ToolErr, fail, opt_bool, opt_str, opt_u32, reject_unknown_keys, structured};
use super::{ToolCallOutcome, ToolDispatcher};

const MAX_STRESS_ITERATIONS_CAP: u32 = 10_000;
const MAX_STRESS_TIMEOUT_SECS_CAP: u64 = 300;
const SUMMARY_SNIPPET_BYTES: usize = 2048;

fn normalize_sandbox_path(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return xcpc_storage::canonicalize_clean(path)
            .map_err(|e| format!("failed to resolve {}: {e}", path.display()));
    }
    let mut tail = Vec::new();
    let mut cur = path;
    loop {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        } else {
            return Err(format!("invalid path: {}", path.display()));
        }
        let Some(parent) = cur.parent() else {
            return Err(format!("invalid path: {}", path.display()));
        };
        if parent.as_os_str().is_empty() {
            let cwd =
                std::env::current_dir().map_err(|e| format!("failed to get current dir: {e}"))?;
            let mut out = xcpc_storage::canonicalize_clean(&cwd)
                .map_err(|e| format!("failed to canonicalize current dir: {e}"))?;
            for seg in tail.into_iter().rev() {
                out.push(seg);
            }
            return Ok(out);
        }
        if parent.exists() {
            let mut out = xcpc_storage::canonicalize_clean(parent)
                .map_err(|e| format!("failed to resolve {}: {e}", parent.display()))?;
            for seg in tail.into_iter().rev() {
                out.push(seg);
            }
            return Ok(out);
        }
        cur = parent;
    }
}

fn allowed_roots_for(ws_root: &Path, practice_root: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::with_capacity(2);
    let ws_canon = normalize_sandbox_path(ws_root)
        .unwrap_or_else(|_| xcpc_storage::strip_verbatim_prefix(ws_root));
    roots.push(ws_canon);

    let pr_canon = normalize_sandbox_path(practice_root)
        .unwrap_or_else(|_| xcpc_storage::strip_verbatim_prefix(practice_root));
    if !roots.contains(&pr_canon) {
        roots.push(pr_canon);
    }
    roots
}

fn allowed_roots(ws: &Workspace) -> Vec<PathBuf> {
    let data_dir = xcpc_sync::default_data_dir();
    let cfg = xcpc_app::prefs::load_practice_config(data_dir.as_deref());
    let practice_root = cfg.resolve_root_dir(Some(ws.root()));
    allowed_roots_for(ws.root(), &practice_root)
}

fn has_parent_dir_escape(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

/// Resolve a user-supplied path against workspace root or configured practice root,
/// enforcing strict containment within one of the allowed roots.
fn resolve_sandboxed_path(ws: &Workspace, raw: &str, must_exist: bool) -> Result<PathBuf, ToolErr> {
    let roots = allowed_roots(ws);
    resolve_sandboxed_path_with_roots(ws.root(), &roots, raw, must_exist)
}

fn resolve_sandboxed_path_with_roots(
    ws_root: &Path,
    roots: &[PathBuf],
    raw: &str,
    must_exist: bool,
) -> Result<PathBuf, ToolErr> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(fail("invalid_arguments", "path must not be empty"));
    }
    let expanded = expand_tilde(trimmed);

    let candidate = if expanded.is_absolute() {
        expanded
    } else {
        if has_parent_dir_escape(&expanded) {
            return Err(fail(
                "sandbox_violation",
                format!("path {raw:?} escapes allowed workspace/practice roots"),
            ));
        }
        let ws_cand = ws_root.join(&expanded);
        if ws_cand.exists() {
            ws_cand
        } else if let Some(pr_root) = roots.get(1) {
            let pr_cand = pr_root.join(&expanded);
            if pr_cand.exists() { pr_cand } else { ws_cand }
        } else {
            ws_cand
        }
    };

    if must_exist && !candidate.exists() {
        return Err(fail(
            "not_found",
            format!("path not found: {}", candidate.display()),
        ));
    }

    let resolved = normalize_sandbox_path(&candidate).map_err(|m| fail("invalid_path", m))?;
    if !roots.iter().any(|r| resolved.starts_with(r)) {
        return Err(fail(
            "sandbox_violation",
            format!(
                "path {} is outside the workspace and configured practice root",
                resolved.display()
            ),
        ));
    }
    Ok(resolved)
}

fn check_write_target_safe(ws: &Workspace, target: &Path) -> Result<(), ToolErr> {
    if target.components().any(
        |c| matches!(c, Component::Normal(s) if s.to_string_lossy().eq_ignore_ascii_case(".git")),
    ) {
        return Err(fail(
            "sandbox_violation",
            "refusing to write inside `.git` directory",
        ));
    }
    let ws_canon = normalize_sandbox_path(ws.root())
        .unwrap_or_else(|_| xcpc_storage::strip_verbatim_prefix(ws.root()));
    if let Ok(rel) = target.strip_prefix(&ws_canon) {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        ws.check_writable(&rel_str)
            .map_err(|e| fail(e.code(), e.to_string()))?;
    }
    Ok(())
}

fn parse_cpp_std(raw: Option<&str>) -> Result<CppStd, String> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("c++20") | Some("cpp20") | Some("20") => Ok(CppStd::Cpp20),
        Some("c++17") | Some("cpp17") | Some("17") => Ok(CppStd::Cpp17),
        Some("c++23") | Some("cpp23") | Some("23") => Ok(CppStd::Cpp23),
        Some(other) => Err(format!(
            "invalid `std` {other:?}: expected \"c++17\", \"c++20\", or \"c++23\""
        )),
    }
}

pub(super) fn read_prefs_cxx_override() -> Option<PathBuf> {
    let data_dir = xcpc_sync::default_data_dir()?;
    xcpc_app::prefs::load_cxx_override(Some(&data_dir))
}

fn resolve_cxx_override(explicit: Option<&str>) -> Option<PathBuf> {
    explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(read_prefs_cxx_override)
}

fn collect_workspace_include_dirs(ws: &Workspace) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let _ = xcpc_judge::sync_snippets_header_checked(ws, None, None);
    let snippets = ws.root().join("snippets");
    if snippets.is_dir() && seen.insert(snippets.clone()) {
        dirs.push(snippets);
    }
    dirs
}

fn opt_u64(args: &Map<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a non-negative integer")),
        Some(_) => Err(format!("`{key}` must be a non-negative integer")),
    }
}

fn parse_inline_cases(args: &Map<String, Value>) -> Result<Vec<PracticeSampleCase>, String> {
    let Some(val) = args.get("inline_cases") else {
        return Ok(Vec::new());
    };
    if val.is_null() {
        return Ok(Vec::new());
    }
    let arr = val
        .as_array()
        .ok_or_else(|| "`inline_cases` must be an array of objects".to_owned())?;
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("`inline_cases[{idx}]` must be an object"))?;
        reject_unknown_keys(obj, &["name", "input", "expected"], "inline_cases[]")?;
        let name = opt_str(obj, "name")?.unwrap_or_else(|| format!("inline_{}", idx + 1));
        let input = obj
            .get("input")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("`inline_cases[{idx}].input` is required and must be a string"))?
            .to_owned();
        let expected = opt_str(obj, "expected")?;
        out.push(PracticeSampleCase {
            name,
            input,
            expected,
        });
    }
    Ok(out)
}

fn parse_gen_args(args: &Map<String, Value>) -> Result<Vec<String>, String> {
    match args.get("gen_args") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(s.split_whitespace().map(str::to_owned).collect()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item
                    .as_str()
                    .ok_or_else(|| "`gen_args` array items must be strings".to_owned())?;
                out.push(s.to_owned());
            }
            Ok(out)
        }
        Some(_) => Err("`gen_args` must be a string or an array of strings".to_owned()),
    }
}

fn truncate_preview(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… (truncated, {} bytes total)", &s[..end], s.len())
}

fn summarize_counterexample(ce: &PracticeCounterexample) -> Value {
    json!({
        "seed": ce.seed,
        "verdict": ce.verdict.as_str(),
        "cpu_time_ms": ce.cpu_time_ms,
        "peak_memory_kib": ce.peak_memory_kib,
        "checker_message": ce.checker_message,
        "input": truncate_preview(&ce.input, SUMMARY_SNIPPET_BYTES),
        "solution_stdout": truncate_preview(&ce.solution_stdout, SUMMARY_SNIPPET_BYTES),
        "solution_stderr": truncate_preview(&ce.solution_stderr, SUMMARY_SNIPPET_BYTES),
        "brute_stdout": truncate_preview(&ce.brute_stdout, SUMMARY_SNIPPET_BYTES),
        "saved_input_path": ce.saved_input_path.as_ref().map(|p| p.display().to_string()),
        "saved_answer_path": ce.saved_answer_path.as_ref().map(|p| p.display().to_string()),
    })
}

impl ToolDispatcher {
    pub(crate) fn tool_run_practice(
        &mut self,
        args: &Map<String, Value>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &[
                "source_file",
                "practice_dir",
                "samples_dir",
                "problem",
                "inline_cases",
                "checker",
                "time_limit_ms",
                "memory_limit_mb",
                "std",
                "sanitize",
                "use_pch",
                "define_local",
                "compiler",
            ],
            "run_practice",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let invalid = |m| fail("invalid_arguments", m);
        let raw_source = opt_str(args, "source_file").map_err(invalid)?;
        let raw_pdir = opt_str(args, "practice_dir").map_err(invalid)?;
        let raw_samples = opt_str(args, "samples_dir").map_err(invalid)?;
        let problem_slug = opt_str(args, "problem").map_err(invalid)?;
        let inline_cases = parse_inline_cases(args).map_err(invalid)?;
        let checker_arg = opt_str(args, "checker").map_err(invalid)?;
        let tl_arg = opt_u64(args, "time_limit_ms").map_err(invalid)?;
        let ml_arg = opt_u64(args, "memory_limit_mb").map_err(invalid)?;
        let cpp_std =
            parse_cpp_std(opt_str(args, "std").map_err(invalid)?.as_deref()).map_err(invalid)?;
        let sanitize = opt_bool(args, "sanitize")
            .map_err(invalid)?
            .unwrap_or(false);
        let use_pch = opt_bool(args, "use_pch").map_err(invalid)?.unwrap_or(true);
        let define_local = opt_bool(args, "define_local")
            .map_err(invalid)?
            .unwrap_or(true);
        let compiler_arg = opt_str(args, "compiler").map_err(invalid)?;

        if raw_source.is_none() && raw_pdir.is_none() {
            return Err(fail(
                "invalid_arguments",
                "specify at least one of `source_file` or `practice_dir`",
            ));
        }
        if raw_samples.is_some() && problem_slug.is_some() {
            return Err(fail(
                "invalid_arguments",
                "specify only one of `samples_dir` or `problem`",
            ));
        }

        let explicit_pdir = match raw_pdir.as_deref() {
            Some(p) => {
                let dir = resolve_sandboxed_path(&self.ws, p, true)?;
                if !dir.is_dir() {
                    return Err(fail(
                        "invalid_arguments",
                        format!("`practice_dir` is not a directory: {}", dir.display()),
                    ));
                }
                Some(dir)
            }
            None => None,
        };

        let (source_file, practice_dir, meta) = match raw_source.as_deref() {
            Some(src) => {
                let path = resolve_sandboxed_path(&self.ws, src, true)?;
                let pdir = explicit_pdir.clone().or_else(|| detect_practice_dir(&path));
                let meta = pdir.as_deref().and_then(|d| read_practice_meta(d).ok());
                (path, pdir, meta)
            }
            None => {
                let pdir = explicit_pdir.expect("checked above");
                let meta = read_practice_meta(&pdir).ok();
                let file_name = meta
                    .as_ref()
                    .map(|m| m.effective_source_file())
                    .unwrap_or(DEFAULT_PRACTICE_SOURCE_FILE);
                let path = pdir.join(file_name);
                if !path.is_file() {
                    return Err(fail(
                        "not_found",
                        format!("source file not found: {}", path.display()),
                    ));
                }
                (path, Some(pdir), meta)
            }
        };

        let samples_dir = if let Some(slug) = problem_slug.as_deref() {
            xcpc_domain::check_id(slug).map_err(|e| fail("invalid_id", e.to_string()))?;
            let dir = self
                .ws
                .resolve(&format!("problems/{slug}/samples"))
                .map_err(|e| fail(e.code(), e.to_string()))?;
            if !dir.is_dir() {
                return Err(fail(
                    "not_found",
                    format!("samples directory not found for problem `{slug}`"),
                ));
            }
            Some(dir)
        } else if let Some(dir_raw) = raw_samples.as_deref() {
            let dir = resolve_sandboxed_path(&self.ws, dir_raw, true)?;
            if !dir.is_dir() {
                return Err(fail(
                    "not_found",
                    format!("samples directory not found: {}", dir.display()),
                ));
            }
            Some(dir)
        } else if let Some(pdir) = practice_dir
            .as_deref()
            .filter(|d| d.join("samples").is_dir())
        {
            Some(pdir.join("samples"))
        } else {
            source_file
                .parent()
                .map(|p| p.join("samples"))
                .filter(|p| p.is_dir())
        };

        let checker = checker_arg
            .or_else(|| {
                meta.as_ref()
                    .map(|m| m.checker.clone())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| DEFAULT_PRACTICE_CHECKER.to_owned());
        let time_limit_ms = tl_arg
            .or_else(|| {
                meta.as_ref()
                    .map(|m| u64::from(m.time_limit_ms))
                    .filter(|&v| v > 0)
            })
            .unwrap_or(DEFAULT_PRACTICE_TIME_LIMIT_MS);
        let memory_limit_mb = ml_arg
            .or_else(|| {
                meta.as_ref()
                    .map(|m| u64::from(m.memory_limit_mb))
                    .filter(|&v| v > 0)
            })
            .unwrap_or(DEFAULT_PRACTICE_MEMORY_LIMIT_MB);

        let include_dirs = collect_workspace_include_dirs(&self.ws);
        let cxx_override = resolve_cxx_override(compiler_arg.as_deref());

        let req = PracticeRunRequest {
            source_file,
            samples_dir,
            inline_cases,
            checker,
            time_limit_ms,
            memory_limit_mb,
            std: cpp_std,
            define_local,
            use_pch,
            sanitize,
            extra_flags: Vec::new(),
            include_dirs,
            cxx_override,
            cache_dir: None,
            pch_cache_root: None,
            jobs: None,
        };

        let report = run_cpp_samples(&req, cancel).map_err(|e| fail(e.code(), e.to_string()))?;

        Ok(structured(json!({
            "ok": true,
            "passed": report.ok,
            "verdict": report.verdict,
            "total_cases": report.total_cases,
            "passed_cases": report.passed_cases,
            "max_cpu_time_ms": report.max_cpu_time_ms,
            "max_memory_kib": report.max_memory_kib,
            "report": report,
        })))
    }

    pub(crate) fn tool_stress_practice(
        &mut self,
        args: &Map<String, Value>,
        read_only: bool,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &[
                "practice_dir",
                "solution",
                "brute",
                "generator",
                "gen_args",
                "checker",
                "max_iterations",
                "timeout_secs",
                "time_limit_ms",
                "memory_limit_mb",
                "std",
                "sanitize",
                "use_pch",
                "define_local",
                "save_hack",
                "save_to_samples",
                "compiler",
            ],
            "stress_practice",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let invalid = |m| fail("invalid_arguments", m);
        let raw_pdir = opt_str(args, "practice_dir").map_err(invalid)?;
        let raw_solution = opt_str(args, "solution").map_err(invalid)?;
        let raw_brute = opt_str(args, "brute").map_err(invalid)?;
        let raw_generator = opt_str(args, "generator").map_err(invalid)?;
        let gen_args = parse_gen_args(args).map_err(invalid)?;
        let checker_arg = opt_str(args, "checker").map_err(invalid)?;
        let max_iterations = opt_u32(args, "max_iterations")
            .map_err(invalid)?
            .unwrap_or(DEFAULT_STRESS_MAX_ITERATIONS)
            .clamp(1, MAX_STRESS_ITERATIONS_CAP);
        let timeout_secs = opt_u64(args, "timeout_secs")
            .map_err(invalid)?
            .unwrap_or(DEFAULT_STRESS_TIMEOUT_SECS)
            .clamp(1, MAX_STRESS_TIMEOUT_SECS_CAP);
        let tl_arg = opt_u64(args, "time_limit_ms").map_err(invalid)?;
        let ml_arg = opt_u64(args, "memory_limit_mb").map_err(invalid)?;
        let cpp_std =
            parse_cpp_std(opt_str(args, "std").map_err(invalid)?.as_deref()).map_err(invalid)?;
        let sanitize = opt_bool(args, "sanitize")
            .map_err(invalid)?
            .unwrap_or(false);
        let use_pch = opt_bool(args, "use_pch").map_err(invalid)?.unwrap_or(true);
        let define_local = opt_bool(args, "define_local")
            .map_err(invalid)?
            .unwrap_or(true);
        let raw_save_hack = opt_str(args, "save_hack").map_err(invalid)?;
        let save_to_samples = opt_bool(args, "save_to_samples")
            .map_err(invalid)?
            .unwrap_or(false);
        let compiler_arg = opt_str(args, "compiler").map_err(invalid)?;

        if read_only && (raw_save_hack.is_some() || save_to_samples) {
            return Err(fail(
                "read_only",
                "cannot save counterexample files when running in read-only mode",
            ));
        }

        let explicit_pdir = match raw_pdir.as_deref() {
            Some(p) => {
                let dir = resolve_sandboxed_path(&self.ws, p, true)?;
                if !dir.is_dir() {
                    return Err(fail(
                        "invalid_arguments",
                        format!("`practice_dir` is not a directory: {}", dir.display()),
                    ));
                }
                Some(dir)
            }
            None => None,
        };

        let solution = match raw_solution.as_deref() {
            Some(p) => resolve_sandboxed_path(&self.ws, p, true)?,
            None => {
                let Some(ref pdir) = explicit_pdir else {
                    return Err(fail(
                        "invalid_arguments",
                        "specify `solution` or `practice_dir`",
                    ));
                };
                let file_name = read_practice_meta(pdir)
                    .ok()
                    .map(|m| m.effective_source_file().to_owned())
                    .unwrap_or_else(|| DEFAULT_PRACTICE_SOURCE_FILE.to_owned());
                let path = pdir.join(file_name);
                if !path.is_file() {
                    return Err(fail(
                        "not_found",
                        format!("solution file not found: {}", path.display()),
                    ));
                }
                path
            }
        };

        let practice_dir = explicit_pdir.or_else(|| detect_practice_dir(&solution));
        let meta = practice_dir
            .as_deref()
            .and_then(|d| read_practice_meta(d).ok());

        if save_to_samples && practice_dir.is_none() {
            return Err(fail(
                "invalid_arguments",
                "`save_to_samples` requires a practice problem directory (`practice_dir` or `meta.toml`)",
            ));
        }

        let brute = match raw_brute.as_deref() {
            Some(p) => resolve_sandboxed_path(&self.ws, p, true)?,
            None => {
                let Some(ref pdir) = practice_dir else {
                    return Err(fail(
                        "invalid_arguments",
                        "specify `brute` or a `practice_dir` containing `stress/brute.cpp`",
                    ));
                };
                let path = pdir.join("stress/brute.cpp");
                if !path.is_file() {
                    return Err(fail(
                        "not_found",
                        format!("brute-force file not found: {}", path.display()),
                    ));
                }
                path
            }
        };

        let generator = match raw_generator.as_deref() {
            Some(p) => resolve_sandboxed_path(&self.ws, p, true)?,
            None => {
                let Some(ref pdir) = practice_dir else {
                    return Err(fail(
                        "invalid_arguments",
                        "specify `generator` or a `practice_dir` containing `stress/gen.cpp`",
                    ));
                };
                let path = pdir.join("stress/gen.cpp");
                if !path.is_file() {
                    return Err(fail(
                        "not_found",
                        format!("generator file not found: {}", path.display()),
                    ));
                }
                path
            }
        };

        let save_hack = match raw_save_hack.as_deref() {
            Some(p) => {
                let target = resolve_sandboxed_path(&self.ws, p, false)?;
                check_write_target_safe(&self.ws, &target)?;
                Some(target)
            }
            None => None,
        };

        let checker = checker_arg
            .or_else(|| {
                meta.as_ref()
                    .map(|m| m.checker.clone())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| DEFAULT_PRACTICE_CHECKER.to_owned());
        let time_limit_ms = tl_arg
            .or_else(|| {
                meta.as_ref()
                    .map(|m| u64::from(m.time_limit_ms))
                    .filter(|&v| v > 0)
            })
            .unwrap_or(DEFAULT_PRACTICE_TIME_LIMIT_MS);
        let memory_limit_mb = ml_arg
            .or_else(|| {
                meta.as_ref()
                    .map(|m| u64::from(m.memory_limit_mb))
                    .filter(|&v| v > 0)
            })
            .unwrap_or(DEFAULT_PRACTICE_MEMORY_LIMIT_MB);

        let include_dirs = collect_workspace_include_dirs(&self.ws);
        let cxx_override = resolve_cxx_override(compiler_arg.as_deref());

        let req = PracticeStressRequest {
            solution,
            brute,
            generator,
            gen_args,
            checker,
            max_iterations,
            timeout_secs,
            time_limit_ms,
            memory_limit_mb,
            std: cpp_std,
            define_local,
            use_pch,
            sanitize,
            extra_flags: Vec::new(),
            include_dirs,
            cxx_override,
            cache_dir: None,
            pch_cache_root: None,
            save_hack,
        };

        let mut report = run_cpp_stress(&req, cancel).map_err(|e| fail(e.code(), e.to_string()))?;

        if save_to_samples
            && let (Some(pdir), Some(ce)) =
                (practice_dir.as_deref(), report.counterexample.as_mut())
        {
            check_write_target_safe(&self.ws, &pdir.join("samples"))?;
            let (in_path, ans_path) = save_hack_to_samples(pdir, &ce.input, &ce.brute_stdout)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            ce.saved_input_path = Some(in_path);
            ce.saved_answer_path = Some(ans_path);
        }

        let counterexample_summary = report.counterexample.as_ref().map(summarize_counterexample);

        Ok(structured(json!({
            "ok": true,
            "found_counterexample": report.found_counterexample,
            "timed_out": report.timed_out,
            "iterations_run": report.iterations_run,
            "max_iterations": report.max_iterations,
            "elapsed_ms": report.elapsed_ms,
            "counterexample_summary": counterexample_summary,
            "report": report,
        })))
    }
}

pub(crate) fn practice_tools() -> Value {
    json!([
        {
            "name": "run_practice",
            "title": "Run practice solution on samples",
            "description": "Compile a standalone C++ practice solution (with JudgeCache, optional PCH, and workspace snippets/ include) \
                and run it against practice directory samples, workspace problem samples, or inline cases. \
                Returns per-case verdict, CPU/wall time, peak memory, separated stderr, line diff, and compile diagnostics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source_file": { "type": "string", "description": "Path to C++ source file (relative to workspace/practice root, or absolute within allowed roots). Defaults to `<practice_dir>/main.cpp`." },
                    "practice_dir": { "type": "string", "description": "Practice problem directory containing `meta.toml` and/or `samples/`." },
                    "samples_dir": { "type": "string", "description": "Explicit directory containing `*.in`/`*.ans` sample pairs (overrides auto-detection)." },
                    "problem": { "type": "string", "description": "Workspace problem slug whose `problems/<slug>/samples/` directory should be used." },
                    "inline_cases": {
                        "type": "array",
                        "description": "Optional in-memory sample cases to run in addition to (or instead of) disk samples.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "input": { "type": "string" },
                                "expected": { "type": "string" },
                            },
                            "required": ["input"],
                            "additionalProperties": false,
                        },
                    },
                    "checker": { "type": "string", "description": "Standard checker name (`wcmp`, `ncmp`, `fcmp`, `lcmp`, `rcmp4`, `rcmp6`, `rcmp9`, `yesno`, `nyesno`; default `meta.toml` or `wcmp`)." },
                    "time_limit_ms": { "type": "integer", "minimum": 1, "description": "Time limit in milliseconds (default `meta.toml` or 2000)." },
                    "memory_limit_mb": { "type": "integer", "minimum": 1, "description": "Memory limit in MiB (default `meta.toml` or 256)." },
                    "std": { "type": "string", "enum": ["c++17", "c++20", "c++23"], "description": "C++ standard (default \"c++20\")." },
                    "sanitize": { "type": "boolean", "description": "Compile with AddressSanitizer + UndefinedBehaviorSanitizer (default false)." },
                    "use_pch": { "type": "boolean", "description": "Use precompiled header if available (default true)." },
                    "define_local": { "type": "boolean", "description": "Define `-DLOCAL` during compilation (default true)." },
                    "compiler": { "type": "string", "description": "Optional explicit C++ compiler path override." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "stress_practice",
            "title": "Stress-test practice solution against brute force",
            "description": "Bounded 3-file C++ stress testing (`solution` vs `brute` using `generator` across seeds `1..=max_iterations`). \
                Stops on the first counterexample, supports atomic cancellation, and returns a concise counterexample summary with separated stderr \
                plus full report. Saving counterexamples (`save_hack` / `save_to_samples`) is blocked in read-only mode.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "practice_dir": { "type": "string", "description": "Practice problem directory; defaults `solution` to `main.cpp`, `brute` to `stress/brute.cpp`, and `generator` to `stress/gen.cpp`." },
                    "solution": { "type": "string", "description": "Solution C++ source file." },
                    "brute": { "type": "string", "description": "Brute-force reference C++ source file." },
                    "generator": { "type": "string", "description": "Random input generator C++ source file (receives `gen_args` followed by seed)." },
                    "gen_args": {
                        "description": "Optional arguments passed to the generator before the seed (whitespace-separated string or array of strings).",
                    },
                    "checker": { "type": "string", "description": "Standard checker name (default `meta.toml` or `wcmp`)." },
                    "max_iterations": { "type": "integer", "minimum": 1, "maximum": 10000, "description": "Maximum number of seeds to test (default 100, max 10000)." },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 300, "description": "Wall-clock timeout in seconds (default 30, max 300)." },
                    "time_limit_ms": { "type": "integer", "minimum": 1, "description": "Per-run time limit in milliseconds (default `meta.toml` or 2000)." },
                    "memory_limit_mb": { "type": "integer", "minimum": 1, "description": "Per-run memory limit in MiB (default `meta.toml` or 256)." },
                    "std": { "type": "string", "enum": ["c++17", "c++20", "c++23"], "description": "C++ standard (default \"c++20\")." },
                    "sanitize": { "type": "boolean", "description": "Compile solution with ASan + UBSan (default false)." },
                    "use_pch": { "type": "boolean", "description": "Use precompiled header if available (default true)." },
                    "define_local": { "type": "boolean", "description": "Define `-DLOCAL` during compilation (default true)." },
                    "save_hack": { "type": "string", "description": "Optional file or directory path (within allowed roots) to save the captured counterexample. Blocked in read-only mode." },
                    "save_to_samples": { "type": "boolean", "description": "Append captured counterexample as next numbered sample in `<practice_dir>/samples/`. Blocked in read-only mode." },
                    "compiler": { "type": "string", "description": "Optional explicit C++ compiler path override." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_roots_and_sandbox_accept_nonexistent_practice_root() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ws_root = tmp.path().join("ws");
        std::fs::create_dir_all(&ws_root).expect("create ws");
        let real_base = tmp.path().join("real_base");
        std::fs::create_dir_all(&real_base).expect("create real_base");

        // On Unix, exercise a symlinked parent so uncanonicalized practice_root differs from
        // canonicalized parent, mirroring Windows verbatim-prefix / 8.3 path mismatches.
        #[cfg(unix)]
        let practice_parent = {
            let link = tmp.path().join("link_base");
            std::os::unix::fs::symlink(&real_base, &link).expect("symlink");
            link
        };
        #[cfg(not(unix))]
        let practice_parent = real_base.clone();

        let custom_practice_root = practice_parent.join("new_practice_root");
        assert!(!custom_practice_root.exists());

        let roots = allowed_roots_for(&ws_root, &custom_practice_root);
        assert_eq!(roots.len(), 2);
        let expected_pr = xcpc_storage::canonicalize_clean(&real_base)
            .expect("canonicalize real_base")
            .join("new_practice_root");
        assert_eq!(roots[1], expected_pr);

        let target_in_new_root = custom_practice_root.join("cf1000A").join("main.cpp");
        let resolved = resolve_sandboxed_path_with_roots(
            &ws_root,
            &roots,
            &target_in_new_root.to_string_lossy(),
            false,
        )
        .expect("path inside non-existent custom practice root should be allowed");
        assert_eq!(resolved, expected_pr.join("cf1000A").join("main.cpp"));

        let outside = tmp.path().join("outside").join("secret.cpp");
        let err =
            resolve_sandboxed_path_with_roots(&ws_root, &roots, &outside.to_string_lossy(), false)
                .expect_err("path outside allowed roots must be rejected");
        assert_eq!(
            err.as_ref().map(|(c, _)| c.as_str()),
            Some("sandbox_violation")
        );
    }

    #[test]
    fn verbatim_prefix_stripping_handles_drive_unc_and_plain_paths() {
        assert_eq!(
            xcpc_storage::strip_verbatim_prefix(Path::new(r"\\?\C:\Users\alice\practice")),
            PathBuf::from(r"C:\Users\alice\practice")
        );
        assert_eq!(
            xcpc_storage::strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\main.cpp")),
            PathBuf::from(r"\\server\share\main.cpp")
        );
        assert_eq!(
            xcpc_storage::strip_verbatim_prefix(Path::new(r"C:\Users\alice\a&b.cpp")),
            PathBuf::from(r"C:\Users\alice\a&b.cpp")
        );
    }

    #[test]
    fn check_write_target_safe_blocks_mixed_case_git_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(tmp.path()).unwrap();

        for rel in [".git/config", ".GIT/config", ".Git/hooks/pre-commit"] {
            let err = check_write_target_safe(&ws, &ws.root().join(rel))
                .expect_err("expected mixed-case .git write to be rejected");
            assert_eq!(
                err.as_ref().map(|(c, _)| c.as_str()),
                Some("sandbox_violation"),
                "expected sandbox_violation for {rel}"
            );
        }
    }
}
