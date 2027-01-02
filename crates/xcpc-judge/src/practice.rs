//! Standalone pure-C++ execution, sample testing, and 3-file stress testing core (Phase 11B).
//!
//! Operates independently of `problem.toml` or any `Workspace`, while sharing `xcpc-judge`'s
//! toolchain detection, 3-level content-hash cache (`JudgeCache`), precompiled header cache
//! (`bits/stdc++.h.gch`), process resource monitor (`runner`), and bundled `testlib.h` checkers.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::assets::{ResolvedTestlib, TESTLIB_H, standard_checker_source};
use crate::cache::{JudgeCache, write_atomic};
use crate::env::{
    PchSpec, SNIPPETS_HEADER, ensure_snippets_pch, fallback_snippets_dir, pch_compile_flags,
    resolve_pch_include_dir, starts_with_snippets_header,
};
use crate::error::{JudgeError, Result, io_err};
use crate::runner::{RunLimits, Verdict, run_checker_with_score, run_process};
use crate::sanitize::extract_sanitizer_diagnostic;
use crate::toolchain::{
    CompileFailure, CppStd, DetectedCompiler, SourceLanguage, compile_cached,
    parse_compiler_diagnostics, resolve_active_compiler,
};

/// Default time limit for standalone practice runs (2000 ms).
pub const DEFAULT_PRACTICE_TIME_LIMIT_MS: u64 = 2000;
/// Default memory limit for standalone practice runs (256 MiB).
pub const DEFAULT_PRACTICE_MEMORY_LIMIT_MB: u64 = 256;
/// Default standard checker name for standalone practice runs.
pub const DEFAULT_PRACTICE_CHECKER: &str = "wcmp";
/// Default maximum iterations for 3-file stress testing.
pub const DEFAULT_STRESS_MAX_ITERATIONS: u32 = 100;
/// Default wall-clock timeout in seconds for 3-file stress testing.
pub const DEFAULT_STRESS_TIMEOUT_SECS: u64 = 30;
/// Windows linker flag requesting a 256 MiB stack size (avoids DFS stack overflow on MinGW).
pub const WINDOWS_LARGE_STACK_FLAG: &str = "-Wl,--stack,268435456";

/// Maximum bytes read into in-memory report fields (`input`, `expected`, `stdout`, `stderr`).
const MAX_CAPTURE_BYTES: usize = 256 * 1024;
/// Maximum number of diff lines emitted per failed case.
const MAX_DIFF_LINES: usize = 200;
/// Maximum DP matrix dimension for exact LCS diff before falling back to index-aligned diff.
const MAX_LCS_LINES: usize = 512;

/// Options for compiling a single standalone C++ source file with cache + PCH support.
#[derive(Debug, Clone)]
pub struct PracticeCompileOptions {
    pub source_file: PathBuf,
    pub target_label: String,
    pub std: CppStd,
    pub define_local: bool,
    pub use_pch: bool,
    pub sanitize: bool,
    pub extra_flags: Vec<String>,
    pub include_dirs: Vec<PathBuf>,
    pub cxx_override: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub pch_cache_root: Option<PathBuf>,
}

impl PracticeCompileOptions {
    pub fn for_source(source_file: impl Into<PathBuf>) -> Self {
        let source_file = source_file.into();
        let target_label = source_file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("solution")
            .to_owned();
        Self {
            source_file,
            target_label,
            std: CppStd::Cpp20,
            define_local: true,
            use_pch: true,
            sanitize: false,
            extra_flags: Vec::new(),
            include_dirs: Vec::new(),
            cxx_override: None,
            cache_dir: None,
            pch_cache_root: None,
        }
    }
}

/// Result of compiling a standalone C++ source file via [`compile_practice_cpp`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeCompileResult {
    pub binary_path: PathBuf,
    pub binary_hash: String,
    pub cache_hit: bool,
    pub pch_hit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pch_include_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stderr: String,
    pub compile_time_ms: u64,
    pub compiler: DetectedCompiler,
}

/// One in-memory sample test case passed to [`run_cpp_samples`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeSampleCase {
    pub name: String,
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
}

/// Request parameters for standalone sample testing ([`run_cpp_samples`]).
#[derive(Debug, Clone)]
pub struct PracticeRunRequest {
    pub source_file: PathBuf,
    pub samples_dir: Option<PathBuf>,
    pub inline_cases: Vec<PracticeSampleCase>,
    pub checker: String,
    pub time_limit_ms: u64,
    pub memory_limit_mb: u64,
    pub std: CppStd,
    pub define_local: bool,
    pub use_pch: bool,
    pub sanitize: bool,
    pub extra_flags: Vec<String>,
    pub include_dirs: Vec<PathBuf>,
    pub cxx_override: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub pch_cache_root: Option<PathBuf>,
    pub jobs: Option<usize>,
}

impl Default for PracticeRunRequest {
    fn default() -> Self {
        Self {
            source_file: PathBuf::new(),
            samples_dir: None,
            inline_cases: Vec::new(),
            checker: DEFAULT_PRACTICE_CHECKER.to_owned(),
            time_limit_ms: DEFAULT_PRACTICE_TIME_LIMIT_MS,
            memory_limit_mb: DEFAULT_PRACTICE_MEMORY_LIMIT_MB,
            std: CppStd::Cpp20,
            define_local: true,
            use_pch: true,
            sanitize: false,
            extra_flags: Vec::new(),
            include_dirs: Vec::new(),
            cxx_override: None,
            cache_dir: None,
            pch_cache_root: None,
            jobs: None,
        }
    }
}

/// Verdict for a single practice sample case or overall run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum PracticeCaseVerdict {
    AC,
    WA,
    PE,
    TLE,
    MLE,
    RE,
    CE,
    JE,
    #[serde(rename = "NO_EXPECTED")]
    NoExpected,
}

impl PracticeCaseVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            PracticeCaseVerdict::AC => "AC",
            PracticeCaseVerdict::WA => "WA",
            PracticeCaseVerdict::PE => "PE",
            PracticeCaseVerdict::TLE => "TLE",
            PracticeCaseVerdict::MLE => "MLE",
            PracticeCaseVerdict::RE => "RE",
            PracticeCaseVerdict::CE => "CE",
            PracticeCaseVerdict::JE => "JE",
            PracticeCaseVerdict::NoExpected => "NO_EXPECTED",
        }
    }

    pub fn is_ok(self) -> bool {
        matches!(
            self,
            PracticeCaseVerdict::AC | PracticeCaseVerdict::NoExpected
        )
    }
}

impl std::fmt::Display for PracticeCaseVerdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<Verdict> for PracticeCaseVerdict {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::AC => PracticeCaseVerdict::AC,
            Verdict::WA => PracticeCaseVerdict::WA,
            Verdict::PE => PracticeCaseVerdict::PE,
            Verdict::TLE => PracticeCaseVerdict::TLE,
            Verdict::MLE => PracticeCaseVerdict::MLE,
            Verdict::ILE => PracticeCaseVerdict::TLE,
            Verdict::RE => PracticeCaseVerdict::RE,
            Verdict::CE => PracticeCaseVerdict::CE,
            Verdict::JE => PracticeCaseVerdict::JE,
        }
    }
}

/// Kind of change represented by one line in a line-level Diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Equal,
    Added,
    Removed,
    Changed,
}

/// One row of a line-level Diff between expected output and actual stdout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
}

/// Execution result of a single sample case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeCaseResult {
    pub index: usize,
    pub name: String,
    pub verdict: PracticeCaseVerdict,
    pub cpu_time_ms: u64,
    pub wall_time_ms: u64,
    pub peak_memory_kib: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
    #[serde(default)]
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stderr: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub checker_message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diff: Vec<DiffLine>,
}

/// Structured report returned by [`run_cpp_samples`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeRunReport {
    pub source_file: String,
    pub compiler: DetectedCompiler,
    pub std: CppStd,
    pub define_local: bool,
    pub sanitize: bool,
    pub checker: String,
    pub ok: bool,
    pub verdict: PracticeCaseVerdict,
    pub compile_cache_hit: bool,
    pub pch_hit: bool,
    pub compile_time_ms: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub compile_stderr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compile_error: Option<CompileFailure>,
    pub total_cases: usize,
    pub passed_cases: usize,
    pub max_cpu_time_ms: u64,
    pub max_memory_kib: u64,
    #[serde(default)]
    pub cases: Vec<PracticeCaseResult>,
}

/// Request parameters for standalone 3-file stress testing ([`run_cpp_stress`]).
#[derive(Debug, Clone)]
pub struct PracticeStressRequest {
    pub solution: PathBuf,
    pub brute: PathBuf,
    pub generator: PathBuf,
    pub gen_args: Vec<String>,
    pub checker: String,
    pub max_iterations: u32,
    pub timeout_secs: u64,
    pub time_limit_ms: u64,
    pub memory_limit_mb: u64,
    pub std: CppStd,
    pub define_local: bool,
    pub use_pch: bool,
    pub sanitize: bool,
    pub extra_flags: Vec<String>,
    pub include_dirs: Vec<PathBuf>,
    pub cxx_override: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub pch_cache_root: Option<PathBuf>,
    pub save_hack: Option<PathBuf>,
}

impl Default for PracticeStressRequest {
    fn default() -> Self {
        Self {
            solution: PathBuf::new(),
            brute: PathBuf::new(),
            generator: PathBuf::new(),
            gen_args: Vec::new(),
            checker: DEFAULT_PRACTICE_CHECKER.to_owned(),
            max_iterations: DEFAULT_STRESS_MAX_ITERATIONS,
            timeout_secs: DEFAULT_STRESS_TIMEOUT_SECS,
            time_limit_ms: DEFAULT_PRACTICE_TIME_LIMIT_MS,
            memory_limit_mb: DEFAULT_PRACTICE_MEMORY_LIMIT_MB,
            std: CppStd::Cpp20,
            define_local: true,
            use_pch: true,
            sanitize: false,
            extra_flags: Vec::new(),
            include_dirs: Vec::new(),
            cxx_override: None,
            cache_dir: None,
            pch_cache_root: None,
            save_hack: None,
        }
    }
}

/// Counterexample captured by [`run_cpp_stress`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeCounterexample {
    pub seed: u32,
    pub verdict: Verdict,
    pub cpu_time_ms: u64,
    pub peak_memory_kib: u64,
    pub input: String,
    pub solution_stdout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub solution_stderr: String,
    pub brute_stdout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub checker_message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diff: Vec<DiffLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_input_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_answer_path: Option<PathBuf>,
}

/// Structured report returned by [`run_cpp_stress`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeStressReport {
    pub solution: String,
    pub brute: String,
    pub generator: String,
    pub checker: String,
    pub compiler: DetectedCompiler,
    pub found_counterexample: bool,
    pub timed_out: bool,
    pub iterations_run: u32,
    pub max_iterations: u32,
    pub elapsed_ms: u64,
    pub solution_pch_hit: bool,
    pub solution_cache_hit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compile_error: Option<CompileFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterexample: Option<PracticeCounterexample>,
}

/// Builds the compiler/linker flag vector for standalone practice C++ compilation.
///
/// Matches [`pch_compile_flags`] exactly so GCC can reuse cached `bits/stdc++.h.gch`,
/// plus Windows large-stack linker flag (`-Wl,--stack,268435456`) when targeting Windows.
pub fn practice_compile_flags_for_target(spec: &PchSpec, is_windows: bool) -> Vec<String> {
    let mut flags = pch_compile_flags(spec);
    if is_windows {
        flags.push(WINDOWS_LARGE_STACK_FLAG.to_owned());
    }
    flags
}

/// Compiles a standalone C++ source file using `JudgeCache`, optional PCH (`bits/stdc++.h.gch`),
/// `-DLOCAL`, ASan/UBSan, extra `-I` include directories, and Windows large stack flags.
///
/// Returns `Ok(Ok(result))` on success, `Ok(Err(compile_failure))` on compilation error (CE),
/// or `Err(JudgeError)` on I/O or toolchain resolution failure.
pub fn compile_practice_cpp(
    opts: &PracticeCompileOptions,
) -> Result<std::result::Result<PracticeCompileResult, CompileFailure>> {
    let compiler = resolve_active_compiler(opts.cxx_override.as_deref())?;
    let cache = open_cache(opts.cache_dir.as_deref())?;
    compile_practice_cpp_with(&cache, &compiler, opts)
}

fn compile_practice_cpp_with(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    opts: &PracticeCompileOptions,
) -> Result<std::result::Result<PracticeCompileResult, CompileFailure>> {
    let start = Instant::now();
    if !opts.source_file.is_file() {
        return Err(JudgeError::InvalidConfig(format!(
            "source file not found: {}",
            opts.source_file.display()
        )));
    }
    let source_bytes = fs::read(&opts.source_file)
        .map_err(|e| io_err(format!("read {}", opts.source_file.display()), e))?;
    let display_path = opts.source_file.to_string_lossy().into_owned();

    let extra_flags = crate::toolchain::validate_extra_flags(&opts.extra_flags)?;
    let pch_spec = PchSpec {
        std: opts.std,
        define_local: opts.define_local,
        sanitize: opts.sanitize,
        extra_flags,
    };
    // `#include "snippets.h"` first: the aggregate snippet header, precompiled as a whole; a
    // stand-in that only includes the standard library when there is no `snippets/`.
    let snippets_first = starts_with_snippets_header(&String::from_utf8_lossy(&source_bytes));
    let mut include_dirs = opts.include_dirs.clone();
    if snippets_first
        && !include_dirs
            .iter()
            .any(|d| d.join(SNIPPETS_HEADER).is_file())
    {
        if let Some(cached_dir) = include_dirs.iter().find_map(|d| {
            (d.file_name().and_then(|n| n.to_str()) == Some("snippets"))
                .then(|| d.parent())
                .flatten()
                .map(|ws_root| ws_root.join(xcpc_storage::SNIPPETS_HEADER_DIR_REL_PATH))
                .filter(|dir| dir.join(SNIPPETS_HEADER).is_file())
        }) {
            include_dirs.insert(0, cached_dir);
        } else if let Some(dir) = fallback_snippets_dir(opts.pch_cache_root.as_deref()) {
            include_dirs.push(dir);
        }
    }
    let pch_include_dir = if !opts.use_pch {
        None
    } else if snippets_first {
        include_dirs
            .iter()
            .find(|d| d.join(SNIPPETS_HEADER).is_file())
            .and_then(|d| {
                ensure_snippets_pch(
                    compiler,
                    &pch_spec,
                    d,
                    &include_dirs,
                    opts.pch_cache_root.as_deref(),
                )
            })
    } else {
        resolve_pch_include_dir(compiler, &pch_spec, opts.pch_cache_root.as_deref())
    };
    let pch_hit = pch_include_dir.is_some();

    let flags = practice_compile_flags_for_target(&pch_spec, cfg!(windows));
    let testlib_hash = xcpc_storage::content_hash(TESTLIB_H.as_bytes());
    let local_headers_salt =
        collect_local_header_salt(&opts.source_file, &source_bytes, &include_dirs);

    let namespace: &[u8] = if opts.sanitize {
        b"xcpc-practice-sanitize-v1\0"
    } else {
        b"xcpc-practice-compile-v1\0"
    };

    let mut hasher = Sha256::new();
    hasher.update(namespace);
    hasher.update(compiler.path.as_bytes());
    hasher.update(b"\0");
    hasher.update(compiler.version.as_bytes());
    hasher.update(b"\0");
    for f in &flags {
        hasher.update(f.as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(testlib_hash.as_bytes());
    hasher.update(b"\0");
    if !local_headers_salt.is_empty() {
        hasher.update(&local_headers_salt);
        hasher.update(b"\0");
    }
    hasher.update(&source_bytes);
    let key = format!("{:x}", hasher.finalize());

    let bin_path = if opts.sanitize {
        cache.sanitizer_binary_path(&key)
    } else {
        cache.binary_path(&key)
    };
    if bin_path.is_file() {
        let stderr = cache.get_binary_stderr(&key, opts.sanitize);
        return Ok(Ok(PracticeCompileResult {
            binary_path: bin_path,
            binary_hash: key,
            cache_hit: true,
            pch_hit,
            pch_include_dir,
            stderr,
            compile_time_ms: start.elapsed().as_millis() as u64,
            compiler: compiler.clone(),
        }));
    }

    let testlib_inc_dir = cache.ensure_bundled_testlib_dir()?;
    let src_arg = xcpc_storage::strip_verbatim_prefix(&opts.source_file);
    let tmp_ext = if cfg!(windows) {
        format!("{}.tmp.exe", std::process::id())
    } else {
        format!("{}.tmp", std::process::id())
    };
    let tmp_out = xcpc_storage::strip_verbatim_prefix(&bin_path.with_extension(tmp_ext));

    let mut cmd = Command::new(&compiler.path);
    crate::runner::configure_no_window(&mut cmd);
    for f in &flags {
        cmd.arg(f);
    }
    // Inject PCH include directory FIRST so GCC resolves `#include <bits/stdc++.h>` via `.gch`.
    if let Some(ref pch_dir) = pch_include_dir {
        cmd.arg("-I")
            .arg(xcpc_storage::strip_verbatim_prefix(pch_dir));
    }
    for dir in &include_dirs {
        cmd.arg("-I").arg(xcpc_storage::strip_verbatim_prefix(dir));
    }
    if let Some(parent) = src_arg.parent() {
        cmd.arg("-I").arg(parent);
    }
    cmd.arg("-I")
        .arg(xcpc_storage::strip_verbatim_prefix(&testlib_inc_dir));
    cmd.arg(&src_arg).arg("-o").arg(&tmp_out);

    let output = cmd
        .output()
        .map_err(|e| io_err(format!("spawn compiler {}", compiler.path), e))?;

    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let _ = fs::remove_file(&tmp_out);
        let diagnostics = parse_compiler_diagnostics(&stderr);
        return Ok(Err(CompileFailure {
            target: opts.target_label.clone(),
            source_path: display_path,
            stderr,
            diagnostics,
        }));
    }

    if let Err(e) = fs::rename(&tmp_out, &bin_path) {
        if !bin_path.is_file() {
            let _ = fs::remove_file(&tmp_out);
            return Err(io_err(
                format!("rename compiled binary into {}", bin_path.display()),
                e,
            ));
        }
        let _ = fs::remove_file(&tmp_out);
    }

    let _ = cache.put_binary_stderr(&key, opts.sanitize, &stderr);

    Ok(Ok(PracticeCompileResult {
        binary_path: bin_path,
        binary_hash: key,
        cache_hit: false,
        pch_hit,
        pch_include_dir,
        stderr,
        compile_time_ms: start.elapsed().as_millis() as u64,
        compiler: compiler.clone(),
    }))
}

/// Scans `samples_dir` for `*.in` files paired with `*.ans` (or `*.out` fallback),
/// sorted in natural order (`1.in`, `2.in`, `10.in`).
pub fn discover_sample_cases(samples_dir: &Path) -> Result<Vec<PracticeSampleCase>> {
    if !samples_dir.is_dir() {
        return Err(JudgeError::InvalidConfig(format!(
            "samples directory not found: {}",
            samples_dir.display()
        )));
    }
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    let rd = fs::read_dir(samples_dir)
        .map_err(|e| io_err(format!("read samples dir {}", samples_dir.display()), e))?;
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("in") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        entries.push((stem.to_owned(), path));
    }
    entries.sort_by(|a, b| natural_cmp(&a.0, &b.0));

    let mut cases = Vec::with_capacity(entries.len());
    for (stem, in_path) in entries {
        let input = fs::read_to_string(&in_path)
            .map_err(|e| io_err(format!("read sample input {}", in_path.display()), e))?;
        let ans_path = samples_dir.join(format!("{stem}.ans"));
        let out_path = samples_dir.join(format!("{stem}.out"));
        let expected = if ans_path.is_file() {
            Some(
                fs::read_to_string(&ans_path)
                    .map_err(|e| io_err(format!("read sample answer {}", ans_path.display()), e))?,
            )
        } else if out_path.is_file() {
            Some(
                fs::read_to_string(&out_path)
                    .map_err(|e| io_err(format!("read sample answer {}", out_path.display()), e))?,
            )
        } else {
            None
        };
        cases.push(PracticeSampleCase {
            name: stem,
            input,
            expected,
        });
    }
    Ok(cases)
}

/// Runs a standalone C++ source file against sample cases from `samples_dir` and/or `inline_cases`.
///
/// - Compilation failures are returned cleanly inside [`PracticeRunReport`] (`verdict: CE`,
///   `compile_error: Some(...)`) rather than as `Err`.
/// - `stderr` is always captured independently and never mixed into `stdout` checking or Diff.
/// - `WA` / `PE` cases include a structured line-level [`DiffLine`] list.
pub fn run_cpp_samples(
    req: &PracticeRunRequest,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<PracticeRunReport> {
    run_cpp_samples_observed(req, cancel, None)
}

/// [`run_cpp_samples`], counting finished cases into `done` as they complete (for a progress
/// indicator; the total is the number of sample cases).
pub fn run_cpp_samples_observed(
    req: &PracticeRunRequest,
    cancel: Option<Arc<AtomicBool>>,
    done: Option<Arc<AtomicUsize>>,
) -> Result<PracticeRunReport> {
    check_cancelled(cancel.as_ref())?;

    let compiler = resolve_active_compiler(req.cxx_override.as_deref())?;
    let cache = open_cache(req.cache_dir.as_deref())?;
    let checker_name = if req.checker.trim().is_empty() {
        DEFAULT_PRACTICE_CHECKER.to_owned()
    } else {
        req.checker.trim().to_owned()
    };

    // Collect cases from disk + inline.
    let mut cases: Vec<PracticeSampleCase> = Vec::new();
    if let Some(ref dir) = req.samples_dir {
        cases.extend(discover_sample_cases(dir)?);
    }
    cases.extend(req.inline_cases.iter().cloned());

    // Compile solution.
    let compile_opts = PracticeCompileOptions {
        source_file: req.source_file.clone(),
        target_label: req
            .source_file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("solution")
            .to_owned(),
        std: req.std,
        define_local: req.define_local,
        use_pch: req.use_pch,
        sanitize: req.sanitize,
        extra_flags: req.extra_flags.clone(),
        include_dirs: req.include_dirs.clone(),
        cxx_override: req.cxx_override.clone(),
        cache_dir: req.cache_dir.clone(),
        pch_cache_root: req.pch_cache_root.clone(),
    };
    let compiled = match compile_practice_cpp_with(&cache, &compiler, &compile_opts)? {
        Ok(cr) => cr,
        Err(failure) => {
            return Ok(PracticeRunReport {
                source_file: req.source_file.to_string_lossy().into_owned(),
                compiler,
                std: req.std,
                define_local: req.define_local,
                sanitize: req.sanitize,
                checker: checker_name,
                ok: false,
                verdict: PracticeCaseVerdict::CE,
                compile_cache_hit: false,
                pch_hit: false,
                compile_time_ms: 0,
                compile_stderr: failure.stderr.clone(),
                compile_error: Some(failure),
                total_cases: cases.len(),
                passed_cases: 0,
                max_cpu_time_ms: 0,
                max_memory_kib: 0,
                cases: Vec::new(),
            });
        }
    };

    check_cancelled(cancel.as_ref())?;

    if cases.is_empty() {
        return Ok(PracticeRunReport {
            source_file: req.source_file.to_string_lossy().into_owned(),
            compiler: compiled.compiler,
            std: req.std,
            define_local: req.define_local,
            sanitize: req.sanitize,
            checker: checker_name,
            ok: true,
            verdict: PracticeCaseVerdict::NoExpected,
            compile_cache_hit: compiled.cache_hit,
            pch_hit: compiled.pch_hit,
            compile_time_ms: compiled.compile_time_ms,
            compile_stderr: compiled.stderr,
            compile_error: None,
            total_cases: 0,
            passed_cases: 0,
            max_cpu_time_ms: 0,
            max_memory_kib: 0,
            cases: Vec::new(),
        });
    }

    // Only compile the checker if at least one case has expected output.
    let needs_checker = cases.iter().any(|c| c.expected.is_some());
    let checker_bin: Option<PathBuf> = if needs_checker {
        Some(compile_practice_checker(&cache, &compiler, &checker_name)?)
    } else {
        None
    };

    let base_limits = build_practice_limits(req.time_limit_ms, req.memory_limit_mb);
    let run_limits = if req.sanitize {
        RunLimits::for_sanitizer(base_limits)
    } else {
        base_limits
    };

    let tmp_dir = tempfile::tempdir().map_err(|e| io_err("create practice temp dir", e))?;
    let parallel_jobs = req.jobs.filter(|&n| n > 0).unwrap_or_else(|| {
        std::thread::available_parallelism()
            .map(|n| n.get().min(4))
            .unwrap_or(2)
    });
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(parallel_jobs.min(cases.len().max(1)))
        .build()
        .map_err(|e| JudgeError::Internal(format!("create thread pool: {e}")))?;

    let sol_bin = compiled.binary_path.clone();
    let sanitize = req.sanitize;
    let case_results: Result<Vec<PracticeCaseResult>> = pool.install(|| {
        cases
            .par_iter()
            .enumerate()
            .map(|(i, case)| {
                check_cancelled(cancel.as_ref())?;
                let idx = i + 1;
                let in_path = tmp_dir.path().join(format!("case_{idx:03}.in"));
                let out_path = tmp_dir.path().join(format!("case_{idx:03}.out"));
                fs::write(&in_path, case.input.as_bytes())
                    .map_err(|e| io_err(format!("write case {idx} input"), e))?;

                let outcome = run_process(
                    &sol_bin,
                    &[],
                    Some(&in_path),
                    Some(&out_path),
                    run_limits,
                    cancel.as_ref(),
                )?;

                let actual_stdout = read_bounded_string(&out_path);
                let stderr = truncate_string(&outcome.stderr, MAX_CAPTURE_BYTES);

                let (verdict, checker_message, diff) = if sanitize
                    && let Some((summary, _)) = extract_sanitizer_diagnostic(&outcome.stderr)
                {
                    (PracticeCaseVerdict::RE, summary, Vec::new())
                } else if outcome.verdict != Verdict::AC {
                    (
                        PracticeCaseVerdict::from(outcome.verdict),
                        String::new(),
                        Vec::new(),
                    )
                } else if let Some(ref expected) = case.expected {
                    let ans_path = tmp_dir.path().join(format!("case_{idx:03}.ans"));
                    fs::write(&ans_path, expected.as_bytes())
                        .map_err(|e| io_err(format!("write case {idx} expected"), e))?;
                    let chk_bin = checker_bin
                        .as_ref()
                        .ok_or_else(|| JudgeError::Internal("checker binary missing".to_owned()))?;
                    let chk = run_checker_with_score(
                        chk_bin,
                        &in_path,
                        &out_path,
                        &ans_path,
                        cancel.as_ref(),
                    )?;
                    let diff = if matches!(chk.verdict, Verdict::WA | Verdict::PE) {
                        compute_line_diff(expected, &actual_stdout)
                    } else {
                        Vec::new()
                    };
                    (PracticeCaseVerdict::from(chk.verdict), chk.message, diff)
                } else {
                    (PracticeCaseVerdict::NoExpected, String::new(), Vec::new())
                };

                if let Some(done) = &done {
                    done.fetch_add(1, AtomicOrdering::Relaxed);
                }
                Ok(PracticeCaseResult {
                    index: idx,
                    name: case.name.clone(),
                    verdict,
                    cpu_time_ms: outcome.cpu_time_ms,
                    wall_time_ms: outcome.wall_time_ms,
                    peak_memory_kib: outcome.peak_memory_kib,
                    exit_code: outcome.exit_code,
                    signal: outcome.signal,
                    input: truncate_string(&case.input, MAX_CAPTURE_BYTES),
                    expected: case
                        .expected
                        .as_ref()
                        .map(|s| truncate_string(s, MAX_CAPTURE_BYTES)),
                    stdout: actual_stdout,
                    stderr,
                    checker_message,
                    diff,
                })
            })
            .collect()
    });

    let results = case_results?;
    let total_cases = results.len();
    let passed_cases = results.iter().filter(|r| r.verdict.is_ok()).count();
    let max_cpu_time_ms = results.iter().map(|r| r.cpu_time_ms).max().unwrap_or(0);
    let max_memory_kib = results.iter().map(|r| r.peak_memory_kib).max().unwrap_or(0);

    let first_failure = results.iter().find(|r| !r.verdict.is_ok());
    let (ok, overall_verdict) = if let Some(fail) = first_failure {
        (false, fail.verdict)
    } else if results.iter().any(|r| r.verdict == PracticeCaseVerdict::AC) {
        (true, PracticeCaseVerdict::AC)
    } else {
        (true, PracticeCaseVerdict::NoExpected)
    };

    Ok(PracticeRunReport {
        source_file: req.source_file.to_string_lossy().into_owned(),
        compiler: compiled.compiler,
        std: req.std,
        define_local: req.define_local,
        sanitize: req.sanitize,
        checker: checker_name,
        ok,
        verdict: overall_verdict,
        compile_cache_hit: compiled.cache_hit,
        pch_hit: compiled.pch_hit,
        compile_time_ms: compiled.compile_time_ms,
        compile_stderr: compiled.stderr,
        compile_error: None,
        total_cases,
        passed_cases,
        max_cpu_time_ms,
        max_memory_kib,
        cases: results,
    })
}

/// Runs standalone 3-file stress testing (`solution` vs `brute` driven by `generator`).
///
/// - Compiles `solution`, `brute`, `generator`, and the selected standard/custom checker.
/// - Runs seeds `1..=max_iterations` (appending `seed` as the last CLI arg after `gen_args`).
/// - Stops immediately on the first counterexample (`WA` / `PE` / `RE` / `TLE` / `MLE`),
///   returning full input/output/stderr/diff and optionally saving the hack atomically.
pub fn run_cpp_stress(
    req: &PracticeStressRequest,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<PracticeStressReport> {
    run_cpp_stress_observed(req, cancel, None)
}

/// [`run_cpp_stress`], storing the current seed iteration into `progress` as each seed runs.
pub fn run_cpp_stress_observed(
    req: &PracticeStressRequest,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Arc<AtomicUsize>>,
) -> Result<PracticeStressReport> {
    check_cancelled(cancel.as_ref())?;

    let compiler = resolve_active_compiler(req.cxx_override.as_deref())?;
    let cache = open_cache(req.cache_dir.as_deref())?;
    let checker_name = if req.checker.trim().is_empty() {
        DEFAULT_PRACTICE_CHECKER.to_owned()
    } else {
        req.checker.trim().to_owned()
    };
    let max_iterations = req.max_iterations.max(1);
    let start = Instant::now();

    let make_ce_report =
        |failure: CompileFailure, pch_hit: bool, cache_hit: bool| PracticeStressReport {
            solution: req.solution.to_string_lossy().into_owned(),
            brute: req.brute.to_string_lossy().into_owned(),
            generator: req.generator.to_string_lossy().into_owned(),
            checker: checker_name.clone(),
            compiler: compiler.clone(),
            found_counterexample: false,
            timed_out: false,
            iterations_run: 0,
            max_iterations,
            elapsed_ms: start.elapsed().as_millis() as u64,
            solution_pch_hit: pch_hit,
            solution_cache_hit: cache_hit,
            compile_error: Some(failure),
            counterexample: None,
        };

    // Compile solution (with requested sanitize/define_local/use_pch/extra_flags).
    let sol_opts = PracticeCompileOptions {
        source_file: req.solution.clone(),
        target_label: "solution".to_owned(),
        std: req.std,
        define_local: req.define_local,
        use_pch: req.use_pch,
        sanitize: req.sanitize,
        extra_flags: req.extra_flags.clone(),
        include_dirs: req.include_dirs.clone(),
        cxx_override: req.cxx_override.clone(),
        cache_dir: req.cache_dir.clone(),
        pch_cache_root: req.pch_cache_root.clone(),
    };
    let sol_cr = match compile_practice_cpp_with(&cache, &compiler, &sol_opts)? {
        Ok(cr) => cr,
        Err(f) => return Ok(make_ce_report(f, false, false)),
    };

    // Keep brute and generator non-sanitized while sharing std, define_local, and safe extra_flags.
    let helper_extra_flags: Vec<String> = req
        .extra_flags
        .iter()
        .filter(|f| !f.trim().starts_with("-fsanitize"))
        .cloned()
        .collect();

    // Compile brute (always non-sanitized for speed).
    let brute_opts = PracticeCompileOptions {
        source_file: req.brute.clone(),
        target_label: "brute".to_owned(),
        std: req.std,
        define_local: req.define_local,
        use_pch: req.use_pch,
        sanitize: false,
        extra_flags: helper_extra_flags.clone(),
        include_dirs: req.include_dirs.clone(),
        cxx_override: req.cxx_override.clone(),
        cache_dir: req.cache_dir.clone(),
        pch_cache_root: req.pch_cache_root.clone(),
    };
    let brute_cr = match compile_practice_cpp_with(&cache, &compiler, &brute_opts)? {
        Ok(cr) => cr,
        Err(f) => return Ok(make_ce_report(f, sol_cr.pch_hit, sol_cr.cache_hit)),
    };

    // Compile generator (always non-sanitized for speed).
    let gen_opts = PracticeCompileOptions {
        source_file: req.generator.clone(),
        target_label: "generator".to_owned(),
        std: req.std,
        define_local: req.define_local,
        use_pch: req.use_pch,
        sanitize: false,
        extra_flags: helper_extra_flags,
        include_dirs: req.include_dirs.clone(),
        cxx_override: req.cxx_override.clone(),
        cache_dir: req.cache_dir.clone(),
        pch_cache_root: req.pch_cache_root.clone(),
    };
    let gen_cr = match compile_practice_cpp_with(&cache, &compiler, &gen_opts)? {
        Ok(cr) => cr,
        Err(f) => return Ok(make_ce_report(f, sol_cr.pch_hit, sol_cr.cache_hit)),
    };

    let checker_bin = compile_practice_checker(&cache, &compiler, &checker_name)?;

    let base_limits = build_practice_limits(req.time_limit_ms, req.memory_limit_mb);
    let sol_limits = if req.sanitize {
        RunLimits::for_sanitizer(base_limits)
    } else {
        base_limits
    };
    let brute_limits = RunLimits {
        time_limit_ms: base_limits.time_limit_ms.saturating_mul(5).max(10_000),
        memory_limit_kib: base_limits.memory_limit_kib.max(512 * 1024),
        fsize_limit_bytes: base_limits.fsize_limit_bytes,
        wall_limit_ms: base_limits.wall_limit_ms.saturating_mul(5).max(20_000),
        disable_as_limit: false,
    };

    let tmp_dir = tempfile::tempdir().map_err(|e| io_err("create stress temp dir", e))?;
    let in_path = tmp_dir.path().join("stress.in");
    let ans_path = tmp_dir.path().join("stress.ans");
    let out_path = tmp_dir.path().join("stress.out");

    let loop_start = Instant::now();
    let deadline = loop_start + Duration::from_secs(req.timeout_secs.max(1));
    let mut iterations_run = 0u32;
    let mut timed_out = false;

    for seed in 1..=max_iterations {
        check_cancelled(cancel.as_ref())?;
        if Instant::now() >= deadline {
            timed_out = true;
            break;
        }
        iterations_run = seed;
        if let Some(ref p) = progress {
            p.store(seed as usize, std::sync::atomic::Ordering::Relaxed);
        }

        // 1. Run generator with `gen_args` + `seed`.
        let mut args = Vec::with_capacity(req.gen_args.len() + 1);
        args.extend(req.gen_args.iter().cloned());
        args.push(seed.to_string());

        let gen_out = run_process(
            &gen_cr.binary_path,
            &args,
            None,
            Some(&in_path),
            RunLimits::tool_defaults(),
            cancel.as_ref(),
        )?;
        if gen_out.verdict != Verdict::AC {
            return Err(JudgeError::Internal(format!(
                "generator failed on seed {seed} ({}): {}",
                gen_out.verdict,
                gen_out.stderr.trim()
            )));
        }

        // 2. Run brute on generated input and verify it exits cleanly.
        let brute_out = run_process(
            &brute_cr.binary_path,
            &[],
            Some(&in_path),
            Some(&ans_path),
            brute_limits,
            cancel.as_ref(),
        )?;
        if brute_out.verdict != Verdict::AC {
            return Err(JudgeError::Internal(format!(
                "brute failed on seed {seed} ({}): {}",
                brute_out.verdict,
                brute_out.stderr.trim()
            )));
        }

        // 3. Run solution on generated input.
        let sol_out = run_process(
            &sol_cr.binary_path,
            &[],
            Some(&in_path),
            Some(&out_path),
            sol_limits,
            cancel.as_ref(),
        )?;

        let failure: Option<(Verdict, String)> = if req.sanitize
            && let Some((summary, _)) = extract_sanitizer_diagnostic(&sol_out.stderr)
        {
            Some((Verdict::RE, summary))
        } else if sol_out.verdict != Verdict::AC {
            Some((sol_out.verdict, String::new()))
        } else {
            let chk = run_checker_with_score(
                &checker_bin,
                &in_path,
                &out_path,
                &ans_path,
                cancel.as_ref(),
            )?;
            if chk.verdict != Verdict::AC {
                Some((chk.verdict, chk.message))
            } else {
                None
            }
        };

        if let Some((verdict, checker_message)) = failure {
            let (saved_input_path, saved_answer_path) = if let Some(ref target) = req.save_hack {
                let (in_dest, ans_dest) = resolve_hack_paths(target);
                let raw_in =
                    fs::read(&in_path).map_err(|e| io_err("read counterexample input", e))?;
                let raw_ans =
                    fs::read(&ans_path).map_err(|e| io_err("read counterexample answer", e))?;
                write_atomic(&in_dest, &raw_in)?;
                write_atomic(&ans_dest, &raw_ans)?;
                (Some(in_dest), Some(ans_dest))
            } else {
                (None, None)
            };

            let input = read_bounded_string(&in_path);
            let brute_stdout = read_bounded_string(&ans_path);
            let solution_stdout = read_bounded_string(&out_path);
            let solution_stderr = truncate_string(&sol_out.stderr, MAX_CAPTURE_BYTES);
            let diff = if matches!(verdict, Verdict::WA | Verdict::PE) {
                compute_line_diff(&brute_stdout, &solution_stdout)
            } else {
                Vec::new()
            };

            return Ok(PracticeStressReport {
                solution: req.solution.to_string_lossy().into_owned(),
                brute: req.brute.to_string_lossy().into_owned(),
                generator: req.generator.to_string_lossy().into_owned(),
                checker: checker_name,
                compiler,
                found_counterexample: true,
                timed_out: false,
                iterations_run,
                max_iterations,
                elapsed_ms: start.elapsed().as_millis() as u64,
                solution_pch_hit: sol_cr.pch_hit,
                solution_cache_hit: sol_cr.cache_hit,
                compile_error: None,
                counterexample: Some(PracticeCounterexample {
                    seed,
                    verdict,
                    cpu_time_ms: sol_out.cpu_time_ms,
                    peak_memory_kib: sol_out.peak_memory_kib,
                    input,
                    solution_stdout,
                    solution_stderr,
                    brute_stdout,
                    checker_message,
                    diff,
                    saved_input_path,
                    saved_answer_path,
                }),
            });
        }
    }

    Ok(PracticeStressReport {
        solution: req.solution.to_string_lossy().into_owned(),
        brute: req.brute.to_string_lossy().into_owned(),
        generator: req.generator.to_string_lossy().into_owned(),
        checker: checker_name,
        compiler,
        found_counterexample: false,
        timed_out,
        iterations_run,
        max_iterations,
        elapsed_ms: start.elapsed().as_millis() as u64,
        solution_pch_hit: sol_cr.pch_hit,
        solution_cache_hit: sol_cr.cache_hit,
        compile_error: None,
        counterexample: None,
    })
}

/// Computes a structured line-level Diff between `expected` and `actual` outputs.
///
/// Adjacent `Removed` + `Added` hunks are paired into `Changed` rows for side-by-side display.
pub fn compute_line_diff(expected: &str, actual: &str) -> Vec<DiffLine> {
    let exp_lines: Vec<&str> = expected.lines().map(|l| l.trim_end_matches('\r')).collect();
    let act_lines: Vec<&str> = actual.lines().map(|l| l.trim_end_matches('\r')).collect();

    if exp_lines.is_empty() && act_lines.is_empty() {
        return Vec::new();
    }

    // For very large outputs, use linear index-aligned diff to avoid quadratic DP memory.
    if exp_lines.len() > MAX_LCS_LINES || act_lines.len() > MAX_LCS_LINES {
        let max_len = exp_lines.len().max(act_lines.len()).min(MAX_DIFF_LINES);
        let mut out = Vec::with_capacity(max_len);
        for i in 0..max_len {
            match (exp_lines.get(i), act_lines.get(i)) {
                (Some(&e), Some(&a)) if e == a => out.push(DiffLine {
                    kind: DiffKind::Equal,
                    expected_line: Some(i + 1),
                    actual_line: Some(i + 1),
                    expected: Some(e.to_owned()),
                    actual: Some(a.to_owned()),
                }),
                (Some(&e), Some(&a)) => out.push(DiffLine {
                    kind: DiffKind::Changed,
                    expected_line: Some(i + 1),
                    actual_line: Some(i + 1),
                    expected: Some(e.to_owned()),
                    actual: Some(a.to_owned()),
                }),
                (Some(&e), None) => out.push(DiffLine {
                    kind: DiffKind::Removed,
                    expected_line: Some(i + 1),
                    actual_line: None,
                    expected: Some(e.to_owned()),
                    actual: None,
                }),
                (None, Some(&a)) => out.push(DiffLine {
                    kind: DiffKind::Added,
                    expected_line: None,
                    actual_line: Some(i + 1),
                    expected: None,
                    actual: Some(a.to_owned()),
                }),
                (None, None) => break,
            }
        }
        return out;
    }

    // Standard LCS dynamic programming table.
    let n = exp_lines.len();
    let m = act_lines.len();
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if exp_lines[i] == act_lines[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    enum RawOp {
        Equal(usize, usize),
        Removed(usize),
        Added(usize),
    }

    let mut ops = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if exp_lines[i] == act_lines[j] {
            ops.push(RawOp::Equal(i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(RawOp::Removed(i));
            i += 1;
        } else {
            ops.push(RawOp::Added(j));
            j += 1;
        }
    }
    while i < n {
        ops.push(RawOp::Removed(i));
        i += 1;
    }
    while j < m {
        ops.push(RawOp::Added(j));
        j += 1;
    }

    // Pair consecutive Removed + Added hunks into Changed rows.
    let mut out = Vec::new();
    let mut k = 0;
    while k < ops.len() && out.len() < MAX_DIFF_LINES {
        match ops[k] {
            RawOp::Equal(ei, aj) => {
                out.push(DiffLine {
                    kind: DiffKind::Equal,
                    expected_line: Some(ei + 1),
                    actual_line: Some(aj + 1),
                    expected: Some(exp_lines[ei].to_owned()),
                    actual: Some(act_lines[aj].to_owned()),
                });
                k += 1;
            }
            RawOp::Removed(_) | RawOp::Added(_) => {
                let mut removed = Vec::new();
                let mut added = Vec::new();
                while k < ops.len() {
                    match ops[k] {
                        RawOp::Removed(ei) => {
                            removed.push(ei);
                            k += 1;
                        }
                        RawOp::Added(aj) => {
                            added.push(aj);
                            k += 1;
                        }
                        RawOp::Equal(_, _) => break,
                    }
                }
                let paired = removed.len().min(added.len());
                for idx in 0..paired {
                    if out.len() >= MAX_DIFF_LINES {
                        break;
                    }
                    let ei = removed[idx];
                    let aj = added[idx];
                    out.push(DiffLine {
                        kind: DiffKind::Changed,
                        expected_line: Some(ei + 1),
                        actual_line: Some(aj + 1),
                        expected: Some(exp_lines[ei].to_owned()),
                        actual: Some(act_lines[aj].to_owned()),
                    });
                }
                for &ei in &removed[paired..] {
                    if out.len() >= MAX_DIFF_LINES {
                        break;
                    }
                    out.push(DiffLine {
                        kind: DiffKind::Removed,
                        expected_line: Some(ei + 1),
                        actual_line: None,
                        expected: Some(exp_lines[ei].to_owned()),
                        actual: None,
                    });
                }
                for &aj in &added[paired..] {
                    if out.len() >= MAX_DIFF_LINES {
                        break;
                    }
                    out.push(DiffLine {
                        kind: DiffKind::Added,
                        expected_line: None,
                        actual_line: Some(aj + 1),
                        expected: None,
                        actual: Some(act_lines[aj].to_owned()),
                    });
                }
            }
        }
    }
    out
}

/// Resolves `(input_path, answer_path)` for `save_hack`:
/// - Existing directory (or trailing separator) -> `<dir>/hack.in` + `<dir>/hack.ans`
/// - `*.in` -> `<path>` + `<stem>.ans`
/// - `*.ans` / `*.out` -> `<stem>.in` + `<path>`
/// - Anything else -> `<path>.in` + `<path>.ans` (via `with_extension` if no extension, or appending).
pub fn resolve_hack_paths(target: &Path) -> (PathBuf, PathBuf) {
    let raw = target.to_string_lossy();
    if target.is_dir() || raw.ends_with('/') || raw.ends_with('\\') {
        return (target.join("hack.in"), target.join("hack.ans"));
    }
    if let Some(ext) = target.extension().and_then(|e| e.to_str()) {
        if ext.eq_ignore_ascii_case("in") {
            return (target.to_path_buf(), target.with_extension("ans"));
        }
        if ext.eq_ignore_ascii_case("ans") || ext.eq_ignore_ascii_case("out") {
            return (target.with_extension("in"), target.to_path_buf());
        }
    }
    let in_path = PathBuf::from(format!("{raw}.in"));
    let ans_path = PathBuf::from(format!("{raw}.ans"));
    (in_path, ans_path)
}

/// Natural ordering comparison: runs of ASCII digits compare numerically (`2` < `10`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0usize, 0usize);
    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let i_start = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let j_start = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let a_num = &a[i_start..i];
            let b_num = &b[j_start..j];
            let a_trim = a_num.trim_start_matches('0');
            let b_trim = b_num.trim_start_matches('0');
            let ord = a_trim
                .len()
                .cmp(&b_trim.len())
                .then_with(|| a_trim.cmp(b_trim))
                .then_with(|| a_num.len().cmp(&b_num.len()));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ord = ab[i].cmp(&bb[j]);
            if ord != Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

fn open_cache(cache_dir: Option<&Path>) -> Result<JudgeCache> {
    match cache_dir {
        Some(dir) => JudgeCache::open(dir),
        None => JudgeCache::open_default(),
    }
}

fn check_cancelled(cancel: Option<&Arc<AtomicBool>>) -> Result<()> {
    if let Some(flag) = cancel
        && flag.load(AtomicOrdering::Relaxed)
    {
        return Err(JudgeError::Cancelled);
    }
    Ok(())
}

fn build_practice_limits(time_limit_ms: u64, memory_limit_mb: u64) -> RunLimits {
    let tl = time_limit_ms.max(100);
    let mem_kib = memory_limit_mb.saturating_mul(1024);
    let wall_limit_ms = if cfg!(any(windows, target_os = "macos")) {
        tl.saturating_mul(2).saturating_add(4000).max(6000)
    } else {
        tl.saturating_mul(2).saturating_add(2000).max(3000)
    };
    RunLimits {
        time_limit_ms: tl,
        memory_limit_kib: mem_kib,
        fsize_limit_bytes: 256 * 1024 * 1024,
        wall_limit_ms,
        disable_as_limit: false,
    }
}

fn compile_practice_checker(
    cache: &JudgeCache,
    compiler: &DetectedCompiler,
    checker: &str,
) -> Result<PathBuf> {
    let testlib = ResolvedTestlib::Bundled {
        content_hash: xcpc_storage::content_hash(TESTLIB_H.as_bytes()),
    };
    if let Some(src) = standard_checker_source(checker) {
        let cr = compile_cached(
            cache,
            compiler,
            SourceLanguage::Cpp { std: CppStd::Cpp20 },
            &format!("checker:{checker}"),
            &format!("<builtin:{checker}>"),
            src.as_bytes(),
            None,
            &testlib,
        )
        .map_err(|f| {
            JudgeError::Internal(format!(
                "builtin checker `{checker}` compile failed: {}",
                f.stderr
            ))
        })?;
        return Ok(cr.binary_path);
    }

    let custom_path = Path::new(checker);
    if custom_path.is_file() {
        let lang = SourceLanguage::from_path(custom_path)
            .unwrap_or(SourceLanguage::Cpp { std: CppStd::Cpp20 });
        let bytes = fs::read(custom_path)
            .map_err(|e| io_err(format!("read custom checker {}", custom_path.display()), e))?;
        let cr = compile_cached(
            cache,
            compiler,
            lang,
            "checker:custom",
            checker,
            &bytes,
            Some(custom_path),
            &testlib,
        )
        .map_err(|f| JudgeError::InvalidConfig(format!("checker compile failed:\n{}", f.stderr)))?;
        return Ok(cr.binary_path);
    }

    Err(JudgeError::UnknownChecker(checker.to_owned()))
}

/// Scans transitive local `#include "..."` dependencies (bounded to 8 levels / 64 files)
/// so edits to local or `snippets/` headers automatically invalidate the compiled binary cache.
fn collect_local_header_salt(
    source_file: &Path,
    source_bytes: &[u8],
    include_dirs: &[PathBuf],
) -> Vec<u8> {
    const MAX_DEPTH: usize = 8;
    const MAX_HEADERS: usize = 64;

    let mut search_roots: Vec<PathBuf> = Vec::new();
    if let Some(parent) = source_file.parent() {
        search_roots.push(parent.to_path_buf());
    }
    search_roots.extend(include_dirs.iter().cloned());
    if search_roots.is_empty() {
        return Vec::new();
    }

    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut collected: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut queue: Vec<(PathBuf, Vec<u8>, usize)> = vec![(
        source_file
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
        source_bytes.to_vec(),
        0,
    )];

    while let Some((cur_dir, content, depth)) = queue.pop() {
        if depth >= MAX_DEPTH || collected.len() >= MAX_HEADERS {
            continue;
        }
        let text = String::from_utf8_lossy(&content);
        for line in text.lines() {
            let trimmed = line.trim_start();
            let Some(rest) = trimmed.strip_prefix("#include") else {
                continue;
            };
            let rest = rest.trim_start();
            let Some(after_quote) = rest.strip_prefix('"') else {
                continue;
            };
            let Some((inc_rel, _)) = after_quote.split_once('"') else {
                continue;
            };
            if inc_rel.is_empty() {
                continue;
            }

            let mut resolved: Option<PathBuf> = None;
            let local_candidate = cur_dir.join(inc_rel);
            if local_candidate.is_file() {
                resolved = Some(local_candidate);
            } else {
                for root in &search_roots {
                    let cand = root.join(inc_rel);
                    if cand.is_file() {
                        resolved = Some(cand);
                        break;
                    }
                }
            }
            let Some(hdr_path) = resolved else {
                continue;
            };
            let canonical = fs::canonicalize(&hdr_path).unwrap_or(hdr_path);
            if !visited.insert(canonical.clone()) {
                continue;
            }
            if let Ok(bytes) = fs::read(&canonical) {
                let key = canonical.to_string_lossy().into_owned();
                collected.insert(key, bytes.clone());
                if collected.len() >= MAX_HEADERS {
                    break;
                }
                let next_dir = canonical
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .to_path_buf();
                queue.push((next_dir, bytes, depth + 1));
            }
        }
    }

    let mut salt = Vec::new();
    for (path_key, bytes) in collected {
        salt.extend_from_slice(path_key.as_bytes());
        salt.push(0);
        salt.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        salt.extend_from_slice(&bytes);
        salt.push(0);
    }
    salt
}

fn read_bounded_string(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    if bytes.len() <= MAX_CAPTURE_BYTES {
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        let mut s = String::from_utf8_lossy(&bytes[..MAX_CAPTURE_BYTES]).into_owned();
        s.push_str("\n...[truncated]");
        s
    }
}

fn truncate_string(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = s[..end].to_owned();
    out.push_str("\n...[truncated]");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::{PchOptions, build_pch};

    fn write_file(dir: &Path, name: &str, content: &str) -> PathBuf {
        let p = dir.join(name);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&p, content).unwrap();
        p
    }

    #[test]
    fn natural_sort_orders_numeric_stems_properly() {
        let mut names = vec!["10", "2", "1", "sample10", "sample2", "sample1", "02", "01"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec!["1", "01", "2", "02", "10", "sample1", "sample2", "sample10"]
        );
    }

    #[test]
    fn windows_target_injects_large_stack_flag() {
        let spec = PchSpec::default();
        let linux_flags = practice_compile_flags_for_target(&spec, false);
        assert!(linux_flags.contains(&"-DLOCAL".to_owned()));
        assert!(!linux_flags.contains(&WINDOWS_LARGE_STACK_FLAG.to_owned()));

        let win_flags = practice_compile_flags_for_target(&spec, true);
        assert!(win_flags.contains(&"-DLOCAL".to_owned()));
        assert!(win_flags.contains(&WINDOWS_LARGE_STACK_FLAG.to_owned()));
    }

    #[test]
    fn line_diff_marks_equal_changed_added_removed() {
        let expected = "line1\nold2\nline3\nonly_exp\n";
        let actual = "line1\nnew2\nline3\nonly_act1\nonly_act2\n";
        let diff = compute_line_diff(expected, actual);

        assert_eq!(diff.len(), 5);
        assert_eq!(diff[0].kind, DiffKind::Equal);
        assert_eq!(diff[0].expected_line, Some(1));
        assert_eq!(diff[0].actual_line, Some(1));

        assert_eq!(diff[1].kind, DiffKind::Changed);
        assert_eq!(diff[1].expected.as_deref(), Some("old2"));
        assert_eq!(diff[1].actual.as_deref(), Some("new2"));

        assert_eq!(diff[2].kind, DiffKind::Equal);

        assert_eq!(diff[3].kind, DiffKind::Changed);
        assert_eq!(diff[3].expected.as_deref(), Some("only_exp"));
        assert_eq!(diff[3].actual.as_deref(), Some("only_act1"));

        assert_eq!(diff[4].kind, DiffKind::Added);
        assert_eq!(diff[4].actual.as_deref(), Some("only_act2"));
    }

    fn shared_test_cache_dir() -> PathBuf {
        let dir = std::env::var_os("XCPC_CACHE_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn run_samples_ac_wa_diff_re_ce_and_no_expected() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = shared_test_cache_dir();
        let samples_dir = tmp.path().join("samples");
        fs::create_dir_all(&samples_dir).unwrap();

        write_file(&samples_dir, "1.in", "2 3\n");
        write_file(&samples_dir, "1.ans", "5\n");
        write_file(&samples_dir, "2.in", "10 20\n");
        write_file(&samples_dir, "2.out", "30\n");
        write_file(&samples_dir, "10.in", "7 8\n");
        // No 10.ans -> NoExpected

        // 1. AC + NoExpected
        let ac_src = write_file(
            tmp.path(),
            "ac.cpp",
            r#"
#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) {
        std::cout << (a + b) << "\n";
    }
    return 0;
}
"#,
        );
        let done = Arc::new(AtomicUsize::new(0));
        let report = run_cpp_samples_observed(
            &PracticeRunRequest {
                source_file: ac_src,
                samples_dir: Some(samples_dir.clone()),
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir.clone()),
                use_pch: false,
                ..Default::default()
            },
            None,
            Some(done.clone()),
        )
        .unwrap();
        assert_eq!(
            done.load(AtomicOrdering::Relaxed),
            3,
            "every finished case is counted"
        );
        assert!(report.ok);
        assert_eq!(report.verdict, PracticeCaseVerdict::AC);
        assert_eq!(report.total_cases, 3);
        assert_eq!(report.passed_cases, 3);
        assert_eq!(report.cases[0].name, "1");
        assert_eq!(report.cases[0].verdict, PracticeCaseVerdict::AC);
        assert_eq!(report.cases[1].name, "2");
        assert_eq!(report.cases[1].verdict, PracticeCaseVerdict::AC);
        assert_eq!(report.cases[2].name, "10");
        assert_eq!(report.cases[2].verdict, PracticeCaseVerdict::NoExpected);
        assert_eq!(report.cases[2].stdout.trim(), "15");

        // 2. WA with line-level Diff
        let wa_src = write_file(
            tmp.path(),
            "wa.cpp",
            r#"
#include <iostream>
int main() {
    long long a, b;
    std::cin >> a >> b;
    std::cout << (a + b + 1) << "\n";
    return 0;
}
"#,
        );
        let wa_report = run_cpp_samples(
            &PracticeRunRequest {
                source_file: wa_src,
                inline_cases: vec![PracticeSampleCase {
                    name: "inline1".to_owned(),
                    input: "2 3\n".to_owned(),
                    expected: Some("5\n".to_owned()),
                }],
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir.clone()),
                use_pch: false,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(!wa_report.ok);
        assert_eq!(wa_report.verdict, PracticeCaseVerdict::WA);
        assert_eq!(wa_report.cases.len(), 1);
        assert_eq!(wa_report.cases[0].verdict, PracticeCaseVerdict::WA);
        assert!(!wa_report.cases[0].diff.is_empty());
        assert_eq!(wa_report.cases[0].diff[0].kind, DiffKind::Changed);
        assert_eq!(wa_report.cases[0].diff[0].expected.as_deref(), Some("5"));
        assert_eq!(wa_report.cases[0].diff[0].actual.as_deref(), Some("6"));

        // 3. RE
        let re_src = write_file(
            tmp.path(),
            "re.cpp",
            r#"
#include <cstdlib>
int main() {
    return 42;
}
"#,
        );
        let re_report = run_cpp_samples(
            &PracticeRunRequest {
                source_file: re_src,
                inline_cases: vec![PracticeSampleCase {
                    name: "crash".to_owned(),
                    input: "1 2\n".to_owned(),
                    expected: Some("3\n".to_owned()),
                }],
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir.clone()),
                use_pch: false,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(!re_report.ok);
        assert_eq!(re_report.verdict, PracticeCaseVerdict::RE);
        assert_eq!(re_report.cases[0].exit_code, Some(42));

        // 4. CE
        let ce_src = write_file(
            tmp.path(),
            "ce.cpp",
            r#"
int main() {
    undeclared_symbol = 123;
    return 0;
}
"#,
        );
        let ce_report = run_cpp_samples(
            &PracticeRunRequest {
                source_file: ce_src,
                inline_cases: vec![PracticeSampleCase {
                    name: "t1".to_owned(),
                    input: "1\n".to_owned(),
                    expected: Some("1\n".to_owned()),
                }],
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir.clone()),
                use_pch: false,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(!ce_report.ok);
        assert_eq!(ce_report.verdict, PracticeCaseVerdict::CE);
        assert!(ce_report.compile_error.is_some());
        assert!(!ce_report.compile_stderr.trim().is_empty());
    }

    #[test]
    fn define_local_and_cerr_isolated_from_stdout_ac() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = shared_test_cache_dir();
        let src = write_file(
            tmp.path(),
            "local_debug.cpp",
            r#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
#ifdef LOCAL
    std::cerr << "debug: a=" << a << " b=" << b << "\n";
#endif
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        );

        let report = run_cpp_samples(
            &PracticeRunRequest {
                source_file: src,
                inline_cases: vec![PracticeSampleCase {
                    name: "s1".to_owned(),
                    input: "11 31\n".to_owned(),
                    expected: Some("42\n".to_owned()),
                }],
                define_local: true,
                use_pch: false,
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir),
                ..Default::default()
            },
            None,
        )
        .unwrap();

        assert!(report.ok);
        assert_eq!(report.verdict, PracticeCaseVerdict::AC);
        assert_eq!(report.cases[0].verdict, PracticeCaseVerdict::AC);
        assert_eq!(report.cases[0].stdout.trim(), "42");
        assert!(
            report.cases[0].stderr.contains("debug: a=11 b=31"),
            "expected stderr debug output, got: {:?}",
            report.cases[0].stderr
        );
    }

    #[test]
    fn snippets_header_first_uses_its_own_pch_and_falls_back_when_it_breaks() {
        use crate::toolchain::{CompilerKind, resolve_active_compiler};
        let Ok(compiler) = resolve_active_compiler(None) else {
            return;
        };
        if compiler.kind != CompilerKind::Gpp {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = shared_test_cache_dir();
        let snippets = tmp.path().join("snippets");
        write_file(
            &snippets,
            "dsu/code.hpp",
            "#pragma once\nstruct DSU { int n; DSU(int n): n(n) {} int size() const { return n; } };\n",
        );
        write_file(
            &snippets,
            "snippets.h",
            &xcpc_storage::snippets_header_text(&["dsu".to_owned()]),
        );
        let src = write_file(
            tmp.path(),
            "p/main.cpp",
            "// solution\n#include \"snippets.h\"\nusing namespace std;\nint main() { DSU d(5); cout << d.size() << \"\\n\"; }\n",
        );
        let compile = |include_dirs: Vec<PathBuf>| {
            compile_practice_cpp(&PracticeCompileOptions {
                include_dirs,
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir.clone()),
                ..PracticeCompileOptions::for_source(&src)
            })
            .unwrap()
        };
        let res = compile(vec![snippets.clone()]).expect("compiles");
        assert!(res.pch_hit, "snippets.h.gch is used");
        assert!(
            res.pch_include_dir
                .unwrap()
                .join("snippets.h.gch")
                .is_file()
        );

        // Without `snippets/`, a stand-in header keeps `#include "snippets.h"` compiling.
        let bare = write_file(
            tmp.path(),
            "q/main.cpp",
            "#include \"snippets.h\"\nint main() { std::vector<int> v; return int(v.size()); }\n",
        );
        let res = compile_practice_cpp(&PracticeCompileOptions {
            cache_dir: Some(cache_dir.clone()),
            pch_cache_root: Some(cache_dir.clone()),
            ..PracticeCompileOptions::for_source(&bare)
        })
        .unwrap();
        assert!(res.is_ok());

        // Two snippets with one name: no precompiled header, and the compile error says why.
        write_file(
            &snippets,
            "dsu2/code.hpp",
            "#pragma once\nstruct DSU { int m; };\n",
        );
        write_file(
            &snippets,
            "snippets.h",
            &xcpc_storage::snippets_header_text(&["dsu".to_owned(), "dsu2".to_owned()]),
        );
        let failure = compile(vec![snippets.clone()]).expect_err("redefinition");
        assert!(failure.stderr.contains("DSU"), "{}", failure.stderr);
    }

    #[test]
    fn sync_snippets_header_checked_skips_fragments_and_conflicts_and_recovers() {
        use crate::env::sync_snippets_header_checked;
        use crate::toolchain::resolve_active_compiler;
        if resolve_active_compiler(None).is_err() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let ws_root = tmp.path().join("ws");
        let cache_dir = shared_test_cache_dir();
        fs::create_dir_all(&ws_root).unwrap();
        fs::write(ws_root.join("workspace.toml"), "").unwrap();
        let ws = xcpc_storage::Workspace::open(&ws_root, false).unwrap();

        let meta = |title: &str| xcpc_domain::SnippetMeta {
            title: title.to_owned(),
            ..Default::default()
        };
        ws.create_snippet(
            "dsu",
            &meta("DSU"),
            Some("#pragma once\nstruct DSU { int n; DSU(int n): n(n) {} };\n"),
            None,
        )
        .unwrap();
        // Raw code fragment (not valid at file scope), like a quick binary-search snippet.
        ws.create_snippet(
            "binary-search-int",
            &meta("Binary Search"),
            Some(
                "while (lo < hi) {\n    int mid = (lo + hi) / 2;\n}\nstd::cout << lo << \"\\n\";\n",
            ),
            None,
        )
        .unwrap();
        // Conflicting symbol with `dsu`.
        ws.create_snippet(
            "dsu-alt",
            &meta("DSU Alt"),
            Some("#pragma once\nstruct DSU { int m; };\n"),
            None,
        )
        .unwrap();

        let res = sync_snippets_header_checked(&ws, None, Some(&cache_dir)).unwrap();
        assert_eq!(res.included, vec!["dsu".to_owned()]);
        assert_eq!(res.skipped.len(), 2, "skipped: {:?}", res.skipped);
        assert!(
            res.skipped
                .iter()
                .any(|(slug, _)| slug == "binary-search-int")
        );
        assert!(res.skipped.iter().any(|(slug, _)| slug == "dsu-alt"));

        let header =
            fs::read_to_string(ws_root.join(xcpc_storage::SNIPPETS_HEADER_REL_PATH)).unwrap();
        assert!(!ws_root.join("snippets/snippets.h").exists());
        assert!(header.contains("#include \"dsu/code.hpp\""));
        assert!(!header.contains("#include \"binary-search-int/code.hpp\""));
        assert!(!header.contains("#include \"dsu-alt/code.hpp\""));
        assert!(header.contains("// 已跳过"));

        // A solution using `#include "snippets.h"` compiles cleanly despite the fragment & conflict.
        let src = write_file(
            tmp.path(),
            "sol/main.cpp",
            "#include \"snippets.h\"\nusing namespace std;\nint main() { DSU d(4); cout << d.n << '\\n'; }\n",
        );
        let compiled = compile_practice_cpp(&PracticeCompileOptions {
            include_dirs: vec![ws_root.join("snippets")],
            cache_dir: Some(cache_dir.clone()),
            pch_cache_root: Some(cache_dir.clone()),
            ..PracticeCompileOptions::for_source(&src)
        })
        .unwrap();
        assert!(compiled.is_ok(), "compile failed: {:?}", compiled);

        // Second sync without edits hits the filter cache and does not rewrite.
        let res2 = sync_snippets_header_checked(&ws, None, Some(&cache_dir)).unwrap();
        assert!(!res2.written);
        assert_eq!(res2.included, res.included);
        assert_eq!(res2.skipped, res.skipped);

        // Once the fragment is turned into a valid function, it is automatically included again.
        let mut files = std::collections::BTreeMap::new();
        files.insert(
            "code.hpp".to_owned(),
            "#pragma once\ninline int bsearch_mid(int lo, int hi) { return lo + (hi - lo) / 2; }\n"
                .to_owned(),
        );
        ws.write_snippet_files("binary-search-int", &files).unwrap();
        let res3 = sync_snippets_header_checked(&ws, None, Some(&cache_dir)).unwrap();
        assert!(res3.included.contains(&"binary-search-int".to_owned()));
        assert!(res3.included.contains(&"dsu".to_owned()));
        assert_eq!(res3.skipped.len(), 1);
        assert_eq!(res3.skipped[0].0, "dsu-alt");
    }

    #[test]
    fn first_include_detection_skips_comments() {
        assert!(starts_with_snippets_header(
            "// hi\n/* x */\n#include \"snippets.h\"\n"
        ));
        assert!(starts_with_snippets_header("#  include \"snippets.h\""));
        assert!(!starts_with_snippets_header(
            "#include <bits/stdc++.h>\n#include \"snippets.h\"\n"
        ));
        assert!(!starts_with_snippets_header("int main() {}"));
    }

    #[test]
    fn pch_cache_auto_hit_and_no_pch_skip() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = tmp.path().join("cache");

        // Build PCH into isolated temp cache root.
        let pch_res = build_pch(&PchOptions {
            cache_root: Some(cache_dir.clone()),
            spec: PchSpec::default(),
            ..Default::default()
        });
        let Ok(built) = pch_res else {
            // Host compiler without <bits/stdc++.h> (e.g. Apple Clang): skip gracefully.
            return;
        };
        assert!(Path::new(&built.gch_path).is_file());

        let src = write_file(
            tmp.path(),
            "uses_stdc.cpp",
            r#"
#include <bits/stdc++.h>
using namespace std;
int main() {
    int x;
    cin >> x;
    cout << x * 2 << "\n";
    return 0;
}
"#,
        );

        // 1. use_pch = true -> pch_hit == true, first compile cache_hit == false
        let r1 = compile_practice_cpp(&PracticeCompileOptions {
            source_file: src.clone(),
            target_label: "uses_stdc".to_owned(),
            std: CppStd::Cpp20,
            define_local: true,
            use_pch: true,
            sanitize: false,
            extra_flags: Vec::new(),
            include_dirs: Vec::new(),
            cxx_override: None,
            cache_dir: Some(cache_dir.clone()),
            pch_cache_root: Some(cache_dir.clone()),
        })
        .unwrap()
        .unwrap();
        assert!(r1.pch_hit);
        assert!(!r1.cache_hit);

        // 2. Second compile with same source -> binary cache hit
        let r2 = compile_practice_cpp(&PracticeCompileOptions {
            source_file: src.clone(),
            target_label: "uses_stdc".to_owned(),
            std: CppStd::Cpp20,
            define_local: true,
            use_pch: true,
            sanitize: false,
            extra_flags: Vec::new(),
            include_dirs: Vec::new(),
            cxx_override: None,
            cache_dir: Some(cache_dir.clone()),
            pch_cache_root: Some(cache_dir.clone()),
        })
        .unwrap()
        .unwrap();
        assert!(r2.pch_hit);
        assert!(r2.cache_hit);

        // 3. use_pch = false -> pch_hit == false
        let r3 = compile_practice_cpp(&PracticeCompileOptions {
            source_file: src,
            target_label: "uses_stdc".to_owned(),
            std: CppStd::Cpp20,
            define_local: true,
            use_pch: false,
            sanitize: false,
            extra_flags: Vec::new(),
            include_dirs: Vec::new(),
            cxx_override: None,
            cache_dir: Some(cache_dir.clone()),
            pch_cache_root: Some(cache_dir),
        })
        .unwrap()
        .unwrap();
        assert!(!r3.pch_hit);
        assert!(r3.pch_include_dir.is_none());
    }

    #[test]
    fn stress_catches_buggy_solution_and_saves_hack_atomically() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = shared_test_cache_dir();

        // Buggy solution: fails when a == 3.
        let sol = write_file(
            tmp.path(),
            "sol.cpp",
            r#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
#ifdef LOCAL
    std::cerr << "sol saw " << a << " " << b << "\n";
#endif
    if (a == 3) {
        std::cout << (a + b + 1) << "\n";
    } else {
        std::cout << (a + b) << "\n";
    }
    return 0;
}
"#,
        );

        let brute = write_file(
            tmp.path(),
            "brute.cpp",
            r#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        );

        // Generator outputs `seed` and `seed * 10`.
        let gen_src = write_file(
            tmp.path(),
            "gen.cpp",
            r#"
#include <cstdlib>
#include <iostream>
int main(int argc, char** argv) {
    int seed = (argc > 1) ? std::atoi(argv[argc - 1]) : 1;
    std::cout << seed << " " << (seed * 10) << "\n";
    return 0;
}
"#,
        );

        let hack_dir = tmp.path().join("hacks");
        fs::create_dir_all(&hack_dir).unwrap();

        let report = run_cpp_stress(
            &PracticeStressRequest {
                solution: sol,
                brute,
                generator: gen_src,
                max_iterations: 20,
                timeout_secs: 15,
                use_pch: false,
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir),
                save_hack: Some(hack_dir.clone()),
                ..Default::default()
            },
            None,
        )
        .unwrap();

        assert!(report.found_counterexample);
        assert_eq!(report.iterations_run, 3);
        let ce = report.counterexample.as_ref().expect("counterexample");
        assert_eq!(ce.seed, 3);
        assert_eq!(ce.verdict, Verdict::WA);
        assert_eq!(ce.input.trim(), "3 30");
        assert_eq!(ce.brute_stdout.trim(), "33");
        assert_eq!(ce.solution_stdout.trim(), "34");
        assert!(ce.solution_stderr.contains("sol saw 3 30"));
        assert!(!ce.diff.is_empty());

        let saved_in = ce.saved_input_path.as_ref().expect("saved input path");
        let saved_ans = ce.saved_answer_path.as_ref().expect("saved answer path");
        assert_eq!(saved_in, &hack_dir.join("hack.in"));
        assert_eq!(saved_ans, &hack_dir.join("hack.ans"));
        assert_eq!(fs::read_to_string(saved_in).unwrap().trim(), "3 30");
        assert_eq!(fs::read_to_string(saved_ans).unwrap().trim(), "33");
    }

    #[test]
    fn custom_extra_flags_affect_compile_and_isolate_caches() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = shared_test_cache_dir();
        let src = write_file(
            tmp.path(),
            "flag_test.cpp",
            r#"
#include <iostream>
int main() {
#ifdef CUSTOM_MAGIC
    std::cout << CUSTOM_MAGIC << "\n";
#else
    std::cout << "0\n";
#endif
    return 0;
}
"#,
        );

        let r_default = compile_practice_cpp(&PracticeCompileOptions {
            use_pch: false,
            cache_dir: Some(cache_dir.clone()),
            pch_cache_root: Some(cache_dir.clone()),
            ..PracticeCompileOptions::for_source(&src)
        })
        .unwrap()
        .unwrap();

        let r_custom = compile_practice_cpp(&PracticeCompileOptions {
            use_pch: false,
            extra_flags: vec!["-DCUSTOM_MAGIC=42".to_owned(), "-O0".to_owned()],
            cache_dir: Some(cache_dir.clone()),
            pch_cache_root: Some(cache_dir.clone()),
            ..PracticeCompileOptions::for_source(&src)
        })
        .unwrap()
        .unwrap();

        assert_ne!(
            r_default.binary_hash, r_custom.binary_hash,
            "distinct extra_flags must produce distinct binary cache hashes"
        );

        // Verify PCH fingerprints also differ for distinct extra_flags.
        let compiler = resolve_active_compiler(None).unwrap();
        let fp_default = crate::env::pch_fingerprint(&compiler, &PchSpec::default());
        let fp_custom = crate::env::pch_fingerprint(
            &compiler,
            &PchSpec {
                extra_flags: vec!["-DCUSTOM_MAGIC=42".to_owned(), "-O0".to_owned()],
                ..PchSpec::default()
            },
        );
        assert_ne!(
            fp_default, fp_custom,
            "distinct extra_flags must produce distinct PCH fingerprints"
        );

        // Run sample with custom flag and verify output is 42.
        let run_rep = run_cpp_samples(
            &PracticeRunRequest {
                source_file: src,
                inline_cases: vec![PracticeSampleCase {
                    name: "01".to_owned(),
                    input: String::new(),
                    expected: Some("42\n".to_owned()),
                }],
                use_pch: false,
                extra_flags: vec!["-DCUSTOM_MAGIC=42".to_owned()],
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(
            run_rep.ok,
            "expected AC with -DCUSTOM_MAGIC=42: {run_rep:?}"
        );
    }

    #[test]
    fn compile_stderr_sidecar_persists_across_cache_hits_and_tolerates_missing_sidecar() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = tmp.path().join("cache");
        let src = write_file(
            tmp.path(),
            "warn.cpp",
            r#"
#include <iostream>
int main() {
    int unused_var = 42;
    std::cout << "ok\n";
    return 0;
}
"#,
        );

        for sanitize in [false, true] {
            let opts = PracticeCompileOptions {
                use_pch: false,
                sanitize,
                extra_flags: vec!["-Wall".to_owned()],
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir.clone()),
                ..PracticeCompileOptions::for_source(&src)
            };

            let fresh = compile_practice_cpp(&opts).unwrap().unwrap();
            assert!(!fresh.cache_hit);
            assert!(
                fresh.stderr.contains("unused_var"),
                "fresh compile (sanitize={sanitize}) should capture warning stderr, got: {:?}",
                fresh.stderr
            );

            let cache = JudgeCache::open(&cache_dir).unwrap();
            let sidecar = if sanitize {
                cache.sanitizer_binary_stderr_path(&fresh.binary_hash)
            } else {
                cache.binary_stderr_path(&fresh.binary_hash)
            };
            assert!(
                sidecar.is_file(),
                "expected .stderr sidecar at {}",
                sidecar.display()
            );

            // Second compile hits binary cache and returns the persisted warnings.
            let hit = compile_practice_cpp(&opts).unwrap().unwrap();
            assert!(hit.cache_hit);
            assert_eq!(hit.stderr, fresh.stderr);

            // Pre-existing cached binary without a .stderr sidecar falls back to empty stderr.
            fs::remove_file(&sidecar).unwrap();
            let legacy_hit = compile_practice_cpp(&opts).unwrap().unwrap();
            assert!(legacy_hit.cache_hit);
            assert!(legacy_hit.stderr.is_empty());
        }
    }

    #[test]
    fn stress_observed_reports_progress_and_respects_cancel() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = shared_test_cache_dir();

        let sol = write_file(
            tmp.path(),
            "main.cpp",
            r#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        );
        let brute = write_file(
            tmp.path(),
            "brute.cpp",
            r#"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        );
        let generator = write_file(
            tmp.path(),
            "gen.cpp",
            r#"
#include <cstdlib>
#include <iostream>
int main(int argc, char** argv) {
    int seed = argc > 1 ? std::atoi(argv[1]) : 1;
    std::cout << seed << " " << (seed * 2) << "\n";
    return 0;
}
"#,
        );

        let progress = Arc::new(AtomicUsize::new(0));
        let report = run_cpp_stress_observed(
            &PracticeStressRequest {
                solution: sol.clone(),
                brute: brute.clone(),
                generator: generator.clone(),
                max_iterations: 4,
                timeout_secs: 15,
                use_pch: false,
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir.clone()),
                ..Default::default()
            },
            None,
            Some(Arc::clone(&progress)),
        )
        .unwrap();

        assert!(!report.found_counterexample);
        assert_eq!(report.iterations_run, 4);
        assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), 4);

        let cancel = Arc::new(AtomicBool::new(true));
        let err = run_cpp_stress_observed(
            &PracticeStressRequest {
                solution: sol,
                brute,
                generator,
                max_iterations: 10,
                timeout_secs: 15,
                use_pch: false,
                cache_dir: Some(cache_dir.clone()),
                pch_cache_root: Some(cache_dir),
                ..Default::default()
            },
            Some(cancel),
            None,
        )
        .unwrap_err();
        assert!(matches!(err, JudgeError::Cancelled));
    }
}
