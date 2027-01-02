//! Package discovery, content hashing, static freshness checking, test expansion,
//! and dirty-input inspection.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;
use xcpc_domain::{ExpectVerdict, ProblemMeta, ScoreExpect};
use xcpc_storage::Workspace;

use crate::assets::is_standard_checker;
use crate::error::{JudgeError, Result, io_err};
use crate::report::{BuildReport, DirtyInputIssue, TestOutputEntry};
use crate::runner::RunLimits;
use crate::toolchain::{DetectedCompiler, SourceLanguage};

/// Static freshness status of a problem package (never compiles or executes anything).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PackageFreshness {
    /// Pure publishing problem (no `solutions/` files, no `[[test]]`, no `[solutions.*]`).
    NotAPackage,
    /// Last strict verification succeeded and matches current package content hash.
    VerifiedFresh {
        package_hash: String,
        built_at_epoch_secs: u64,
    },
    /// A previous strict verification exists, but package files have changed since.
    Stale {
        current_hash: String,
        verified_hash: String,
    },
    /// Package has never been strictly verified (or only debug runs exist).
    Unverified { package_hash: String },
    /// The latest build for the current package hash failed.
    Failed {
        package_hash: String,
        summary: String,
    },
}

/// Resolved checker configuration for a problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckerSpec {
    /// One of the 9 bundled standard checkers (`wcmp`, `ncmp`, ...).
    Builtin(String),
    /// Custom `checker.cpp` (or other path in problem dir).
    Custom { path: PathBuf, display_name: String },
}

impl CheckerSpec {
    pub fn display_name(&self) -> &str {
        match self {
            CheckerSpec::Builtin(name) => name.as_str(),
            CheckerSpec::Custom { display_name, .. } => display_name.as_str(),
        }
    }

    pub fn is_custom(&self) -> bool {
        matches!(self, CheckerSpec::Custom { .. })
    }
}

/// Source of one expanded test case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TestSource {
    /// Leading test automatically picked up from `samples/<stem>.in`.
    Sample {
        stem: String,
        input_rel: String,
        manual_ans_rel: Option<String>,
    },
    /// Hand-written input file declared by `[[test]] file = "..."`.
    File { file_rel: String },
    /// Generated input declared by `[[test]] gen = "..."`.
    Generated {
        gen_name: String,
        args: Vec<String>,
        args_raw: String,
    },
}

/// One statically expanded test case in execution order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpandedTest {
    /// 1-based test index.
    pub index: usize,
    /// Human-readable name (e.g. `"sample-01"`, `"min-bound"`, `"gen_tree-1"`).
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Optional OI subtask ID (`[[test]].subtask`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtask: Option<String>,
    pub is_sample: bool,
    /// When `true`, write generated `.in` and `std` `.ans` back into `samples/`.
    pub write_back_sample: bool,
    pub source: TestSource,
    /// Human-readable generator command string if generated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gen_cmd: Option<String>,
    /// 0-based index of the `[[test]]` rule in `problem.toml`, or `None` for leading `samples/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_index: Option<usize>,
}

/// One discovered solution combining `solutions/*.cpp` on disk with `[solutions.<name>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredSolution {
    pub name: String,
    pub source_path: PathBuf,
    pub source_rel: String,
    pub language: SourceLanguage,
    pub is_main: bool,
    pub expect: ExpectVerdict,
    /// Explicitly configured `expect` in `problem.toml` (vs default).
    pub explicit_expect: Option<ExpectVerdict>,
    pub tags: Option<Vec<String>>,
    /// Optional expected total score for OI subtask problems.
    pub score: Option<ScoreExpect>,
    /// Optional per-subtask expected verdict assertions.
    pub subtasks: BTreeMap<String, ExpectVerdict>,
}

/// Resolved source directory, build directory, and workspace `testlib.h` root for a problem
/// in either standalone/unfrozen or frozen-contest scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPackageScope {
    /// Workspace-relative problem source directory (`problems/<slug>` or
    /// `contests/<cid>/snapshot/<label>`).
    pub problem_dir_rel: String,
    /// Resolved absolute path of [`Self::problem_dir_rel`].
    pub problem_dir: PathBuf,
    /// Build output directory (`build/problems/<slug>` or `build/contests/<cid>/<label>`).
    pub build_dir: PathBuf,
    /// Directory containing optional workspace-level `testlib.h` (`ws.root()` for live problems,
    /// `contests/<cid>/snapshot` for frozen contests).
    pub testlib_root: PathBuf,
    /// `true` when `contest` targets a frozen contest.
    pub is_frozen_contest: bool,
    /// Contest label when `is_frozen_contest` is `true`.
    pub contest_label: Option<String>,
}

/// Resolves the source directory, build directory, and `testlib.h` root for `slug`.
///
/// Every contest-scoped operation (`contest: Some(cid)`), whether unfrozen or frozen,
/// routes build artifacts to `build/contests/<cid>/<label>/`. Frozen contests read sources
/// from `contests/<cid>/snapshot/<label>/` while unfrozen contests read live `problems/<slug>/`.
/// Standalone operations (`contest: None`) route to `build/problems/<slug>/`.
pub fn resolve_package_scope(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
) -> Result<ResolvedPackageScope> {
    if let Some(cid) = contest {
        let c = ws.load_contest(cid)?;
        let item = c
            .meta
            .problems
            .iter()
            .find(|i| i.id == slug)
            .ok_or_else(|| {
                JudgeError::Storage(xcpc_storage::Error::NotFound(format!(
                    "problem {slug:?} in contest {cid:?}"
                )))
            })?;
        let build_dir = ws
            .root()
            .join("build")
            .join("contests")
            .join(cid)
            .join(&item.label);
        if c.meta.frozen {
            let problem_dir_rel = format!("contests/{cid}/snapshot/{}", item.label);
            let problem_dir = ws.resolve(&problem_dir_rel)?;
            let testlib_root = ws.resolve(&format!("contests/{cid}/snapshot"))?;
            return Ok(ResolvedPackageScope {
                problem_dir_rel,
                problem_dir,
                build_dir,
                testlib_root,
                is_frozen_contest: true,
                contest_label: Some(item.label.clone()),
            });
        }
        let problem_dir_rel = format!("problems/{slug}");
        let problem_dir = ws.resolve(&problem_dir_rel)?;
        return Ok(ResolvedPackageScope {
            problem_dir_rel,
            problem_dir,
            build_dir,
            testlib_root: ws.root().to_path_buf(),
            is_frozen_contest: false,
            contest_label: Some(item.label.clone()),
        });
    }

    let problem_dir_rel = format!("problems/{slug}");
    let problem_dir = ws.resolve(&problem_dir_rel)?;
    Ok(ResolvedPackageScope {
        problem_dir_rel,
        problem_dir,
        build_dir: build_dir_for(ws, slug),
        testlib_root: ws.root().to_path_buf(),
        is_frozen_contest: false,
        contest_label: None,
    })
}

/// Returns `true` when a frozen contest snapshot directory is missing judge or attachment
/// source files declared in its `problem.toml` (i.e. a legacy snapshot created before
/// self-contained source snapshots).
pub fn is_legacy_frozen_snapshot(prob_dir: &Path, meta: &ProblemMeta) -> bool {
    let has_solutions_file = prob_dir.join("solutions").is_dir()
        && fs::read_dir(prob_dir.join("solutions"))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .any(|e| e.file_type().is_ok_and(|t| t.is_file()));

    if (!meta.solutions.is_empty() || !meta.test.is_empty()) && !has_solutions_file {
        return true;
    }

    if let Some(raw) = meta
        .package
        .as_ref()
        .and_then(|p| p.checker.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_standard_checker(raw)
        && !prob_dir.join(raw).is_file()
    {
        return true;
    }

    for spec in &meta.attachment {
        if let Ok(norm) = spec.normalized_file()
            && !prob_dir.join(&norm).is_file()
        {
            return true;
        }
    }

    false
}

/// Returns `<workspace>/build/problems/<slug>`.
pub fn build_dir_for(ws: &Workspace, slug: &str) -> PathBuf {
    ws.root().join("build").join("problems").join(slug)
}

/// Returns the build directory for `slug` in `contest` (`build/contests/<cid>/<label>` for
/// frozen contests, `build/problems/<slug>` otherwise).
pub fn build_dir_for_in(ws: &Workspace, slug: &str, contest: Option<&str>) -> Result<PathBuf> {
    Ok(resolve_package_scope(ws, slug, contest)?.build_dir)
}

/// Path to the latest build report (`build/problems/<slug>/report.json`).
pub fn report_path_for(ws: &Workspace, slug: &str) -> PathBuf {
    build_dir_for(ws, slug).join("report.json")
}

/// Path to the preserved strict-verified report (`build/problems/<slug>/verified_report.json`).
pub fn verified_report_path_for(ws: &Workspace, slug: &str) -> PathBuf {
    build_dir_for(ws, slug).join("verified_report.json")
}

/// Path to the strict-verified report for a contest limit context (`key` from
/// [`contest_limits_key`]); `None` is the problem's own limits ([`verified_report_path_for`]).
pub fn verified_report_path_in(ws: &Workspace, slug: &str, key: Option<&str>) -> PathBuf {
    verified_report_path_in_dir(&build_dir_for(ws, slug), key)
}

/// Path to the strict-verified report inside an explicit `build_dir`.
pub fn verified_report_path_in_dir(build_dir: &Path, key: Option<&str>) -> PathBuf {
    match key {
        None => build_dir.join("verified_report.json"),
        Some(k) => build_dir.join(format!("verified_report.{k}.json")),
    }
}

/// Path to the isolated sanitizer UB check report (`build/problems/<slug>/sanitizer-report.json`).
pub fn sanitizer_report_path_for(ws: &Workspace, slug: &str) -> PathBuf {
    build_dir_for(ws, slug).join("sanitizer-report.json")
}

/// Loads the latest build report from an explicit `build_dir` if present and valid JSON.
pub fn load_latest_report_in_dir(build_dir: &Path) -> Option<BuildReport> {
    let bytes = fs::read(build_dir.join("report.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Loads the latest build report if present and valid JSON.
pub fn load_latest_report(ws: &Workspace, slug: &str) -> Option<BuildReport> {
    load_latest_report_in_dir(&build_dir_for(ws, slug))
}

/// Loads the latest build report for `slug` in `contest` (resolving frozen contests to
/// `build/contests/<cid>/<label>/report.json`).
pub fn load_latest_report_for_contest(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
) -> Option<BuildReport> {
    let build_dir = build_dir_for_in(ws, slug, contest).ok()?;
    load_latest_report_in_dir(&build_dir)
}

/// Loads the strict-verified report from an explicit `build_dir` if present and valid JSON.
pub fn load_verified_report_in_dir(build_dir: &Path, key: Option<&str>) -> Option<BuildReport> {
    let bytes = fs::read(verified_report_path_in_dir(build_dir, key)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Loads the preserved strict-verified report if present and valid JSON.
pub fn load_verified_report(ws: &Workspace, slug: &str) -> Option<BuildReport> {
    load_verified_report_in_dir(&build_dir_for(ws, slug), None)
}

/// Loads the strict-verified report for a contest limit context (see [`verified_report_path_in`]).
pub fn load_verified_report_in(
    ws: &Workspace,
    slug: &str,
    key: Option<&str>,
) -> Option<BuildReport> {
    load_verified_report_in_dir(&build_dir_for(ws, slug), key)
}

/// Loads the strict-verified report for `slug` in `contest` (resolving frozen contests to
/// `build/contests/<cid>/<label>/verified_report.json`).
pub fn load_verified_report_for_contest(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
    key: Option<&str>,
) -> Option<BuildReport> {
    let build_dir = build_dir_for_in(ws, slug, contest).ok()?;
    load_verified_report_in_dir(&build_dir, key)
}

/// The time and memory limits a check of `slug` runs under: the problem's own `[limits]`,
/// or, inside `contest`, the contest item's overrides over them (reading from the frozen
/// snapshot when `contest` is frozen).
pub fn effective_run_limits(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
) -> Result<RunLimits> {
    if let Some(cid) = contest {
        let c = ws.load_contest(cid)?;
        if c.meta.frozen {
            let item = c
                .meta
                .problems
                .iter()
                .find(|i| i.id == slug)
                .ok_or_else(|| {
                    JudgeError::Storage(xcpc_storage::Error::NotFound(format!(
                        "problem {slug:?} in frozen contest {cid:?}"
                    )))
                })?;
            let snap_rel = format!("contests/{cid}/snapshot/{}", item.label);
            let problem = ws.load_problem_at(slug, &snap_rel)?;
            let limits = item.apply(&problem.meta).limits;
            return RunLimits::from_problem_limits(
                limits.time.as_deref(),
                limits.memory.as_deref(),
            );
        }
        let meta = ws.load_problem_meta(slug)?;
        let mut limits = meta.limits.clone();
        if let Some(item) = c.meta.problems.iter().find(|i| i.id == slug) {
            limits = item.apply(&meta).limits;
        }
        return RunLimits::from_problem_limits(limits.time.as_deref(), limits.memory.as_deref());
    }
    let meta = ws.load_problem_meta(slug)?;
    RunLimits::from_problem_limits(meta.limits.time.as_deref(), meta.limits.memory.as_deref())
}

/// Legacy limit-suffix key helper.
///
/// Every contest-scoped build now has its own isolated `build/contests/<cid>/<label>/`
/// directory and hashes its effective merged `problem.toml` directly, so verified reports
/// are always stored as `verified_report.json` without filename suffixing (`Ok(None)`).
pub fn contest_limits_key(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
) -> Result<Option<String>> {
    if let Some(cid) = contest {
        let _ = resolve_package_scope(ws, slug, Some(cid))?;
    }
    Ok(None)
}

/// [`compute_package_hash`] for a limit context: the plain hash when `key` is `None`.
pub fn compute_package_hash_in(ws: &Workspace, slug: &str, key: Option<&str>) -> Result<String> {
    let compiler = crate::toolchain::resolve_active_compiler_optional(None);
    compute_package_hash_in_with_compiler(ws, slug, key, compiler.as_ref())
}

/// [`compute_package_hash_in`] using an explicit resolved compiler identity.
pub fn compute_package_hash_in_with_compiler(
    ws: &Workspace,
    slug: &str,
    key: Option<&str>,
    compiler: Option<&DetectedCompiler>,
) -> Result<String> {
    let base = compute_package_hash_with_compiler(ws, slug, compiler)?;
    Ok(mix_limits_key(base, key))
}

fn mix_limits_key(base: String, key: Option<&str>) -> String {
    let Some(k) = key else {
        return base;
    };
    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-package-hash-limits-v1\0");
    hasher.update(base.as_bytes());
    hasher.update(b"\0");
    hasher.update(k.as_bytes());
    format!("{:x}", hasher.finalize())
}

const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const STAT_CACHE_MAX_ENTRIES: usize = 4096;
/// Avoid trusting a stat-cache entry for files modified within the last 2 seconds
/// ("racy-clean" guard against coarse filesystem timestamp granularity on rapid rewrites).
const STAT_CACHE_RACY_WINDOW: Duration = Duration::from_secs(2);

type StatKey = (PathBuf, u64, Option<SystemTime>);

pub(crate) fn file_sha256_cached(abs: &Path) -> Result<(u64, [u8; 32])> {
    static CACHE: OnceLock<Mutex<HashMap<StatKey, [u8; 32]>>> = OnceLock::new();
    let meta = fs::metadata(abs).map_err(|e| io_err(format!("stat {}", abs.display()), e))?;
    let len = meta.len();
    let mtime = meta.modified().ok();
    let is_cacheable = mtime.is_some_and(|t| {
        SystemTime::now()
            .duration_since(t)
            .is_ok_and(|age| age >= STAT_CACHE_RACY_WINDOW)
    });
    let key = (abs.to_path_buf(), len, mtime);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if is_cacheable
        && let Ok(guard) = cache.lock()
        && let Some(&digest) = guard.get(&key)
    {
        return Ok((len, digest));
    }

    let mut file = File::open(abs).map_err(|e| io_err(format!("read {}", abs.display()), e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; STREAM_CHUNK_BYTES];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| io_err(format!("read {}", abs.display()), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();

    if is_cacheable && let Ok(mut guard) = cache.lock() {
        if guard.len() >= STAT_CACHE_MAX_ENTRIES {
            guard.clear();
        }
        guard.insert(key, digest);
    }
    Ok((len, digest))
}

pub(crate) fn file_sha256_hex_cached(abs: &Path) -> Result<(u64, String)> {
    let (len, digest) = file_sha256_cached(abs)?;
    Ok((len, hex_encode(&digest)))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn is_header_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "h" | "hpp" | "hh" | "hxx"
            )
        })
}

/// Computes a deterministic SHA-256 content hash over all package-relevant files of `slug`:
/// `problem.toml`, `validator.cpp`, `checker.cpp`, `interactor.cpp`, problem-root headers
/// (`*.h`, `*.hpp`, `*.hh`, `*.hxx`), `grader/*`, `generators/*`, `solutions/*`, `samples/*`,
/// `tests/**/*`, `resources/**/*`, resolved custom checker path, user `testlib.h`, and the
/// active compiler identity.
pub fn compute_package_hash(ws: &Workspace, slug: &str) -> Result<String> {
    let compiler = crate::toolchain::resolve_active_compiler_optional(None);
    compute_package_hash_with_compiler(ws, slug, compiler.as_ref())
}

fn compute_package_hash_with_compiler(
    ws: &Workspace,
    slug: &str,
    compiler: Option<&DetectedCompiler>,
) -> Result<String> {
    let _meta = ws.load_problem_meta(slug)?;
    let prob_dir = ws.resolve(&format!("problems/{slug}"))?;
    compute_package_hash_at_with_compiler(&prob_dir, ws.root(), None, compiler)
}

/// Computes a deterministic SHA-256 content hash over all package-relevant files inside
/// `prob_dir` (with optional `testlib.h` resolved under `testlib_root`), optionally mixed
/// with a contest limits `key`.
pub fn compute_package_hash_at(
    prob_dir: &Path,
    testlib_root: &Path,
    key: Option<&str>,
) -> Result<String> {
    let compiler = crate::toolchain::resolve_active_compiler_optional(None);
    compute_package_hash_at_with_compiler(prob_dir, testlib_root, key, compiler.as_ref())
}

/// [`compute_package_hash_at`] using an explicit resolved compiler identity.
pub fn compute_package_hash_at_with_compiler(
    prob_dir: &Path,
    testlib_root: &Path,
    key: Option<&str>,
    compiler: Option<&DetectedCompiler>,
) -> Result<String> {
    compute_package_hash_at_with_compiler_and_toml(prob_dir, testlib_root, key, compiler, None)
}

/// Computes the effective package hash for a resolved standalone or contest scope.
///
/// For unfrozen contests, merges the contest item's metadata overrides into `problem.toml`
/// in memory via [`xcpc_storage::edit::apply_item_overrides_to_toml`] so the hash matches
/// the post-freeze snapshot identically.
pub(crate) fn compute_package_hash_for_scope(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
    scope: &ResolvedPackageScope,
    compiler: Option<&DetectedCompiler>,
) -> Result<String> {
    let merged_toml = if let Some(cid) = contest
        && !scope.is_frozen_contest
    {
        let c = ws.load_contest(cid)?;
        let item = c
            .meta
            .problems
            .iter()
            .find(|i| i.id == slug)
            .ok_or_else(|| {
                JudgeError::Storage(xcpc_storage::Error::NotFound(format!(
                    "problem {slug:?} in contest {cid:?}"
                )))
            })?;
        let meta_rel = format!("problems/{slug}/problem.toml");
        let raw_meta = ws.read_text(&meta_rel)?;
        let merged = xcpc_storage::edit::apply_item_overrides_to_toml(&raw_meta, item, &meta_rel)?;
        Some(merged.into_bytes())
    } else {
        None
    };
    compute_package_hash_at_with_compiler_and_toml(
        &scope.problem_dir,
        &scope.testlib_root,
        None,
        compiler,
        merged_toml.as_deref(),
    )
}

fn compute_package_hash_at_with_compiler_and_toml(
    prob_dir: &Path,
    testlib_root: &Path,
    key: Option<&str>,
    compiler: Option<&DetectedCompiler>,
    problem_toml_override: Option<&[u8]>,
) -> Result<String> {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();

    // Single files at problem root.
    for name in [
        "problem.toml",
        "validator.cpp",
        "validator.17.cpp",
        "validator.20.cpp",
        "validator.23.cpp",
        "checker.cpp",
        "checker.17.cpp",
        "checker.20.cpp",
        "checker.23.cpp",
        "interactor.cpp",
        "interactor.17.cpp",
        "interactor.20.cpp",
        "interactor.23.cpp",
        "testlib.h",
    ] {
        let p = prob_dir.join(name);
        if p.is_file() {
            entries.push((name.to_owned(), p));
        }
    }

    // All problem-root C/C++ header files (`*.h`, `*.hpp`, `*.hh`, `*.hxx`).
    if let Ok(read_dir) = fs::read_dir(prob_dir) {
        for entry in read_dir.flatten() {
            let p = entry.path();
            if p.is_file()
                && is_header_extension(&p)
                && let Some(name) = p.file_name().and_then(|n| n.to_str())
            {
                entries.push((name.to_owned(), p));
            }
        }
    }

    // Resolved custom checker path (even if outside the problem root).
    if let Ok(raw_toml) = fs::read_to_string(prob_dir.join("problem.toml"))
        && let Ok(meta) = toml::from_str::<ProblemMeta>(&raw_toml)
        && let Ok(CheckerSpec::Custom { path, display_name }) =
            resolve_checker_spec(prob_dir, &meta)
        && path.is_file()
    {
        let key = match path.strip_prefix(prob_dir) {
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => format!("@custom_checker:{display_name}"),
        };
        entries.push((key, path));
    }

    // Optional workspace-level (or snapshot-level) testlib.h.
    let ws_testlib = testlib_root.join("testlib.h");
    if ws_testlib.is_file() {
        entries.push(("../testlib.h".to_owned(), ws_testlib));
    }

    // Optional functional grader files (`grader/grader.*`, `grader/sample_grader.*`, `grader/*.{h,hpp}`).
    let grader_dir = prob_dir.join("grader");
    if grader_dir.is_dir() {
        for name in [
            "grader.cpp",
            "grader.17.cpp",
            "grader.20.cpp",
            "grader.23.cpp",
            "sample_grader.cpp",
            "sample_grader.17.cpp",
            "sample_grader.20.cpp",
            "sample_grader.23.cpp",
        ] {
            let p = grader_dir.join(name);
            if p.is_file() {
                entries.push((format!("grader/{name}"), p));
            }
        }
        for (abs, rel) in find_grader_headers(prob_dir) {
            entries.push((rel, abs));
        }
    }

    // Subdirectories: generators/, solutions/, samples/, tests/, resources/ (recursive).
    for sub in ["generators", "solutions", "samples", "tests", "resources"] {
        let dir = prob_dir.join(sub);
        if !dir.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&dir).follow_links(false).into_iter().flatten() {
            if entry.file_type().is_file()
                && let Ok(rel) = entry.path().strip_prefix(prob_dir)
            {
                let key = rel.to_string_lossy().replace('\\', "/");
                entries.push((key, entry.path().to_path_buf()));
            }
        }
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries.dedup_by(|a, b| a.0 == b.0);

    let mut hasher = Sha256::new();
    hasher.update(b"xcpc-package-hash-v3\0");
    hasher.update(b"compiler\0");
    if let Some(c) = compiler {
        hasher.update(c.path.as_bytes());
        hasher.update(b"\0");
        hasher.update(c.version.as_bytes());
        hasher.update(b"\0");
        hasher.update(c.target.as_bytes());
        hasher.update(b"\0");
    } else {
        hasher.update(b"<none>\0");
        if let Ok(env_cxx) = std::env::var("XCPC_CXX") {
            hasher.update(env_cxx.trim().as_bytes());
        }
        hasher.update(b"\0");
    }
    for (rel, abs) in entries {
        let (len, digest) = if rel == "problem.toml" {
            if let Some(override_bytes) = problem_toml_override {
                problem_toml_sha256_ignoring_attachments_bytes(override_bytes)
            } else {
                problem_toml_sha256_ignoring_attachments(&abs)?
            }
        } else {
            file_sha256_cached(&abs)?
        };
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hasher.update(len.to_le_bytes());
        hasher.update(digest);
        hasher.update(b"\0");
    }

    let base = format!("{:x}", hasher.finalize());
    Ok(mix_limits_key(base, key))
}

/// Collects a sorted manifest of every `.in` and `.ans` file inside `tests_dir`.
pub(crate) fn collect_test_outputs_manifest(tests_dir: &Path) -> Result<Vec<TestOutputEntry>> {
    let mut entries = Vec::new();
    let read_dir = fs::read_dir(tests_dir)
        .map_err(|e| io_err(format!("read test outputs dir {}", tests_dir.display()), e))?;
    for entry in read_dir {
        let entry =
            entry.map_err(|e| io_err(format!("read entry in {}", tests_dir.display()), e))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !(name.ends_with(".in") || name.ends_with(".ans")) {
            continue;
        }
        let (size_bytes, sha256) = file_sha256_hex_cached(&path)?;
        entries.push(TestOutputEntry {
            relative_name: name.to_owned(),
            size_bytes,
            sha256,
        });
    }
    entries.sort_by(|a, b| a.relative_name.cmp(&b.relative_name));
    Ok(entries)
}

/// Verifies that `tests_dir` exists and contains the exact set of files in `expected`
/// with matching file sizes and SHA-256 digests (no missing, modified, or unexpected files).
pub(crate) fn verify_test_outputs_manifest(tests_dir: &Path, expected: &[TestOutputEntry]) -> bool {
    if expected.is_empty() || !tests_dir.is_dir() {
        return false;
    }

    let Ok(read_dir) = fs::read_dir(tests_dir) else {
        return false;
    };
    let mut actual_names: Vec<String> = Vec::new();
    for entry in read_dir {
        let Ok(entry) = entry else {
            return false;
        };
        let path = entry.path();
        if !path.is_file() {
            return false;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        actual_names.push(name.to_owned());
    }
    actual_names.sort();

    if actual_names.len() != expected.len() {
        return false;
    }

    for (actual_name, exp) in actual_names.iter().zip(expected.iter()) {
        if actual_name != &exp.relative_name {
            return false;
        }
        let file_path = tests_dir.join(actual_name);
        let Ok((size_bytes, sha256)) = file_sha256_hex_cached(&file_path) else {
            return false;
        };
        if size_bytes != exp.size_bytes || sha256 != exp.sha256 {
            return false;
        }
    }

    true
}

/// Computes `(len, sha256)` of `problem.toml` with any `[[attachment]]` array stripped so
/// editing contestant-facing attachments never invalidates strict judge verification.
fn problem_toml_sha256_ignoring_attachments(abs: &Path) -> Result<(u64, [u8; 32])> {
    let raw = fs::read(abs).map_err(|e| io_err(format!("read {}", abs.display()), e))?;
    Ok(problem_toml_sha256_ignoring_attachments_bytes(&raw))
}

fn problem_toml_sha256_ignoring_attachments_bytes(raw: &[u8]) -> (u64, [u8; 32]) {
    let effective_bytes = match std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse::<toml_edit::DocumentMut>().ok())
    {
        Some(mut doc) => {
            doc.remove("attachment");
            doc.to_string().trim_end().as_bytes().to_vec()
        }
        None => raw.to_vec(),
    };
    let len = effective_bytes.len() as u64;
    let digest: [u8; 32] = Sha256::digest(&effective_bytes).into();
    (len, digest)
}

/// Performs a pure static freshness check for `slug` without compiling or executing anything.
/// Used by `xcpc check` and `freeze_contest`.
pub fn check_package_freshness(ws: &Workspace, slug: &str) -> Result<PackageFreshness> {
    check_package_freshness_in(ws, slug, None)
}

/// [`check_package_freshness`] for a check inside `contest`: uses the contest's overridden
/// time and memory limits (see [`contest_limits_key`]), and resolves frozen contests against
/// `contests/<id>/snapshot/<label>/` and `build/contests/<id>/<label>/`.
pub fn check_package_freshness_in(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
) -> Result<PackageFreshness> {
    check_package_freshness_in_with_cxx(ws, slug, contest, None)
}

std::thread_local! {
    static PACKAGE_FRESHNESS_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Returns the number of times [`check_package_freshness_in_with_cxx`] has been invoked
/// on the current thread. Intended for regression tests asserting cache hits skip hashing.
#[doc(hidden)]
pub fn package_freshness_call_count() -> u64 {
    PACKAGE_FRESHNESS_CALLS.with(std::cell::Cell::get)
}

/// [`check_package_freshness_in`] with an optional explicit compiler override path.
pub fn check_package_freshness_in_with_cxx(
    ws: &Workspace,
    slug: &str,
    contest: Option<&str>,
    cxx_override: Option<&Path>,
) -> Result<PackageFreshness> {
    PACKAGE_FRESHNESS_CALLS.with(|c| c.set(c.get().wrapping_add(1)));
    let scope = resolve_package_scope(ws, slug, contest)?;
    let meta = if scope.is_frozen_contest {
        ws.load_problem_at(slug, &scope.problem_dir_rel)?.meta
    } else {
        ws.load_problem_meta(slug)?
    };

    if !meta.has_package_in_dir(&scope.problem_dir)
        && find_grader_source(&scope.problem_dir).is_none()
    {
        return Ok(PackageFreshness::NotAPackage);
    }

    if scope.is_frozen_contest && is_legacy_frozen_snapshot(&scope.problem_dir, &meta) {
        return Ok(PackageFreshness::Failed {
            package_hash: String::new(),
            summary: format!(
                "定稿比赛「{}」的快照缺少评测源文件（旧版快照），请先解冻并重新定稿（unfreeze & refreeze）",
                contest.unwrap_or_default()
            ),
        });
    }

    let compiler = crate::toolchain::resolve_active_compiler_optional(cxx_override);
    let current_hash =
        compute_package_hash_for_scope(ws, slug, contest, &scope, compiler.as_ref())?;
    Ok(evaluate_package_freshness_in_dir(
        &scope.build_dir,
        None,
        true,
        current_hash,
    ))
}

pub(crate) fn evaluate_package_freshness_in_dir(
    build_dir: &Path,
    key: Option<&str>,
    has_package: bool,
    current_hash: String,
) -> PackageFreshness {
    if !has_package {
        return PackageFreshness::NotAPackage;
    }

    if let Some(verified) = load_verified_report_in_dir(build_dir, key)
        && verified.verified
    {
        if verified.package_hash == current_hash {
            let tests_dir = build_dir.join("tests");
            let deps_ok = verified
                .compiled_deps
                .as_deref()
                .is_some_and(crate::toolchain::validate_compiled_deps);
            if verify_test_outputs_manifest(&tests_dir, &verified.test_outputs) && deps_ok {
                return PackageFreshness::VerifiedFresh {
                    package_hash: current_hash,
                    built_at_epoch_secs: verified.built_at_epoch_secs,
                };
            }
            return PackageFreshness::Stale {
                current_hash,
                verified_hash: verified.package_hash,
            };
        }
        // Check if the latest report for the *current* hash failed.
        if let Some(latest) = load_latest_report_in_dir(build_dir)
            && latest.package_hash == current_hash
            && !latest.ok
        {
            return PackageFreshness::Failed {
                package_hash: current_hash,
                summary: summarize_failure(&latest),
            };
        }
        return PackageFreshness::Stale {
            current_hash,
            verified_hash: verified.package_hash,
        };
    }

    if let Some(latest) = load_latest_report_in_dir(build_dir)
        && latest.package_hash == current_hash
        && !latest.ok
    {
        return PackageFreshness::Failed {
            package_hash: current_hash,
            summary: summarize_failure(&latest),
        };
    }

    PackageFreshness::Unverified {
        package_hash: current_hash,
    }
}

fn summarize_failure(report: &BuildReport) -> String {
    if !report.compile_failures.is_empty() {
        let targets: Vec<&str> = report
            .compile_failures
            .iter()
            .map(|c| c.target.as_str())
            .collect();
        return format!("编译失败：{}", targets.join("、"));
    }
    // The concrete reason (gate message), never just the gate title.
    let failed_gates: Vec<&str> = report
        .gates
        .iter()
        .filter(|g| g.status == crate::report::GateStatus::Fail)
        .map(|g| {
            if g.message.trim().is_empty() {
                g.title.as_str()
            } else {
                g.message.as_str()
            }
        })
        .collect();
    if !failed_gates.is_empty() {
        return failed_gates.join("；");
    }
    "检查没有通过".to_owned()
}

/// Resolves which checker to use for a problem.
pub fn resolve_checker_spec(prob_dir: &Path, meta: &ProblemMeta) -> Result<CheckerSpec> {
    if let Some(raw) = meta
        .package
        .as_ref()
        .and_then(|p| p.checker.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if is_standard_checker(raw) {
            return Ok(CheckerSpec::Builtin(raw.to_owned()));
        }
        let candidate = prob_dir.join(raw);
        if candidate.is_file() {
            return Ok(CheckerSpec::Custom {
                path: candidate,
                display_name: raw.to_owned(),
            });
        }
        return Err(JudgeError::UnknownChecker(raw.to_owned()));
    }

    // Omitted: use checker.cpp (or checker.17/20/23.cpp) if present, else default `wcmp`.
    for name in [
        "checker.cpp",
        "checker.20.cpp",
        "checker.23.cpp",
        "checker.17.cpp",
    ] {
        let candidate = prob_dir.join(name);
        if candidate.is_file() {
            return Ok(CheckerSpec::Custom {
                path: candidate,
                display_name: name.to_owned(),
            });
        }
    }

    Ok(CheckerSpec::Builtin("wcmp".to_owned()))
}

/// Finds `validator.cpp` (or `validator.{17,20,23}.cpp`) in `prob_dir` if present.
pub fn find_validator_source(prob_dir: &Path) -> Option<(PathBuf, String, SourceLanguage)> {
    for name in [
        "validator.cpp",
        "validator.20.cpp",
        "validator.23.cpp",
        "validator.17.cpp",
    ] {
        let p = prob_dir.join(name);
        if p.is_file()
            && let Some(lang) = SourceLanguage::from_path(&p)
        {
            return Some((p, name.to_owned(), lang));
        }
    }
    None
}

/// Finds `interactor.cpp` (or `interactor.{17,20,23}.cpp`) in `prob_dir` if present.
/// Presence of an interactor automatically classifies the problem as interactive.
pub fn find_interactor_source(prob_dir: &Path) -> Option<(PathBuf, String, SourceLanguage)> {
    for name in [
        "interactor.cpp",
        "interactor.20.cpp",
        "interactor.23.cpp",
        "interactor.17.cpp",
    ] {
        let p = prob_dir.join(name);
        if p.is_file()
            && let Some(lang) = SourceLanguage::from_path(&p)
        {
            return Some((p, name.to_owned(), lang));
        }
    }
    None
}

/// Finds `grader/grader.cpp` (or `grader/grader.{20,23,17}.cpp`) in `prob_dir` if present.
/// Presence of a grader automatically enables functional linked compilation mode.
pub fn find_grader_source(prob_dir: &Path) -> Option<(PathBuf, String, SourceLanguage)> {
    let grader_dir = prob_dir.join("grader");
    for name in [
        "grader.cpp",
        "grader.20.cpp",
        "grader.23.cpp",
        "grader.17.cpp",
    ] {
        let p = grader_dir.join(name);
        if p.is_file()
            && let Some(lang) = SourceLanguage::from_path(&p)
        {
            return Some((p, format!("grader/{name}"), lang));
        }
    }
    None
}

/// Finds `grader/sample_grader.cpp` (or `grader/sample_grader.{20,23,17}.cpp`) in `prob_dir` if present.
pub fn find_sample_grader_source(prob_dir: &Path) -> Option<(PathBuf, String, SourceLanguage)> {
    let grader_dir = prob_dir.join("grader");
    for name in [
        "sample_grader.cpp",
        "sample_grader.20.cpp",
        "sample_grader.23.cpp",
        "sample_grader.17.cpp",
    ] {
        let p = grader_dir.join(name);
        if p.is_file()
            && let Some(lang) = SourceLanguage::from_path(&p)
        {
            return Some((p, format!("grader/{name}"), lang));
        }
    }
    None
}

/// Finds all top-level `.h` and `.hpp` header files inside `prob_dir/grader/`, sorted
/// lexicographically by relative path (`grader/<filename>`).
pub fn find_grader_headers(prob_dir: &Path) -> Vec<(PathBuf, String)> {
    let grader_dir = prob_dir.join("grader");
    let Ok(entries) = fs::read_dir(&grader_dir) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, String)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_file() {
                return None;
            }
            let ext = p.extension()?.to_str()?.to_ascii_lowercase();
            if ext != "h" && ext != "hpp" {
                return None;
            }
            let name = p.file_name()?.to_str()?.to_owned();
            Some((p, format!("grader/{name}")))
        })
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// Returns `true` if a checker is explicitly configured via `[package].checker` or if a
/// custom `checker.cpp` (or `checker.{17,20,23}.cpp`) exists in `prob_dir`.
///
/// For interactive problems, two-stage checking (passing interactor `tout` to `checker`)
/// is enabled iff this returns `true`.
pub fn has_explicit_checker(prob_dir: &Path, meta: &ProblemMeta) -> bool {
    if meta
        .package
        .as_ref()
        .and_then(|p| p.checker.as_deref())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
    {
        return true;
    }
    [
        "checker.cpp",
        "checker.20.cpp",
        "checker.23.cpp",
        "checker.17.cpp",
    ]
    .iter()
    .any(|name| prob_dir.join(name).is_file())
}

/// Finds a generator source file `generators/<name>.cpp` (or `.17/.20/.23.cpp`).
pub fn find_generator_source(
    prob_dir: &Path,
    gen_name: &str,
) -> Result<(PathBuf, String, SourceLanguage)> {
    let gen_dir = prob_dir.join("generators");
    for suffix in [".cpp", ".20.cpp", ".23.cpp", ".17.cpp", ".cc", ".cxx"] {
        let filename = format!("{gen_name}{suffix}");
        let p = gen_dir.join(&filename);
        if p.is_file()
            && let Some(lang) = SourceLanguage::from_path(&p)
        {
            return Ok((p, format!("generators/{filename}"), lang));
        }
    }
    // Also allow passing exact filename like `gen_tree.cpp`.
    let direct = gen_dir.join(gen_name);
    if direct.is_file()
        && let Some(lang) = SourceLanguage::from_path(&direct)
    {
        return Ok((direct, format!("generators/{gen_name}"), lang));
    }
    Err(JudgeError::GeneratorNotFound(gen_name.to_owned()))
}

/// Discovers all solutions in `solutions/` and merges declarations from `[solutions.<name>]`.
pub fn discover_solutions(prob_dir: &Path, meta: &ProblemMeta) -> Result<Vec<DiscoveredSolution>> {
    let sol_dir = prob_dir.join("solutions");
    let mut files_by_name: BTreeMap<String, (PathBuf, String, SourceLanguage)> = BTreeMap::new();

    if sol_dir.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(&sol_dir)
            .map_err(|e| io_err(format!("read {}", sol_dir.display()), e))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        entries.sort();

        for path in entries {
            if let (Some(lang), Some(stem)) = (
                SourceLanguage::from_path(&path),
                SourceLanguage::logical_stem(&path),
            ) {
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_owned();
                files_by_name.insert(stem, (path, format!("solutions/{fname}"), lang));
            }
        }
    }

    // Verify every declared `[solutions.<name>]` exists on disk.
    for declared in meta.solutions.keys() {
        if !files_by_name.contains_key(declared) {
            return Err(JudgeError::SolutionNotFound(declared.clone()));
        }
    }

    let mut out = Vec::new();
    for (name, (path, rel, lang)) in files_by_name {
        let spec = meta.solutions.get(&name);
        let is_main = spec.and_then(|s| s.main).unwrap_or(false);
        let explicit_expect = spec.and_then(|s| s.expect.clone());
        let score = spec.and_then(|s| s.score);
        let subtasks = spec.map(|s| s.subtasks.clone()).unwrap_or_default();
        let expect = explicit_expect.clone().unwrap_or_else(|| {
            if !is_main && (score.is_some() || !subtasks.is_empty()) {
                ExpectVerdict::Single("ANY".to_owned())
            } else {
                ExpectVerdict::Single("AC".to_owned())
            }
        });
        let tags = spec.and_then(|s| s.tags.clone());
        out.push(DiscoveredSolution {
            name,
            source_path: path,
            source_rel: rel,
            language: lang,
            is_main,
            expect,
            explicit_expect,
            tags,
            score,
            subtasks,
        });
    }

    // Sort main solution first, then alphabetically by name.
    out.sort_by(|a, b| b.is_main.cmp(&a.is_main).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

fn normalize_sample_input_rel(raw: &str) -> Option<(String, String)> {
    let normalized = raw.replace('\\', "/");
    let mut trimmed = normalized.as_str();
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    let rest = trimmed.strip_prefix("samples/")?;
    if rest.contains('/') {
        return None;
    }
    let stem = rest.strip_suffix(".in")?;
    if stem.is_empty() {
        return None;
    }
    Some((format!("samples/{stem}.in"), stem.to_owned()))
}

fn find_sample_manual_ans_rel(samples_dir: &Path, stem: &str) -> Option<String> {
    if samples_dir.join(format!("{stem}.ans")).is_file() {
        Some(format!("samples/{stem}.ans"))
    } else if samples_dir.join(format!("{stem}.out")).is_file() {
        Some(format!("samples/{stem}.out"))
    } else {
        None
    }
}

/// Statically expands `samples/` (leading tests with tag `"sample"`, skipped automatically
/// for interactive problems with `interactor.cpp` or functional problems with `grader/grader.cpp`)
/// followed by `[[test]]`.
pub fn expand_tests(prob_dir: &Path, meta: &ProblemMeta) -> Result<Vec<ExpandedTest>> {
    let mut tests = Vec::new();
    let skip_auto_samples =
        find_interactor_source(prob_dir).is_some() || find_grader_source(prob_dir).is_some();

    let explicit_sample_inputs: HashSet<String> = meta
        .test
        .iter()
        .filter_map(|spec| {
            if spec.generator.is_none() {
                spec.file
                    .as_deref()
                    .and_then(normalize_sample_input_rel)
                    .map(|(norm, _)| norm)
            } else {
                None
            }
        })
        .collect();

    // 1. Leading tests from `samples/*.in` (skipped for interactive / functional grader problems
    // unless explicitly declared via `[[test]]`, and deduplicated against explicit `samples/*.in`
    // entries in `meta.test`).
    let samples_dir = prob_dir.join("samples");
    if !skip_auto_samples && samples_dir.is_dir() {
        let mut stems: Vec<String> = fs::read_dir(&samples_dir)
            .map_err(|e| io_err(format!("read {}", samples_dir.display()), e))?
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if !p.is_file() {
                    return None;
                }
                let name = p.file_name()?.to_str()?;
                let stem = name.strip_suffix(".in")?;
                (!stem.is_empty()).then(|| stem.to_owned())
            })
            .collect();
        stems.sort();

        for stem in stems {
            let input_rel = format!("samples/{stem}.in");
            if explicit_sample_inputs.contains(&input_rel) {
                continue;
            }
            let ans_rel = find_sample_manual_ans_rel(&samples_dir, &stem);
            let idx = tests.len() + 1;
            tests.push(ExpandedTest {
                index: idx,
                name: format!("sample-{stem}"),
                tag: Some("sample".to_owned()),
                subtask: None,
                is_sample: true,
                write_back_sample: false,
                source: TestSource::Sample {
                    stem,
                    input_rel,
                    manual_ans_rel: ans_rel,
                },
                gen_cmd: None,
                rule_index: None,
            });
        }
    }

    // 2. Expand `[[test]]` specs in order, disambiguating duplicate generated base names
    // sequentially across rules (e.g. gen_random-1..3, gen_random-4..5).
    let mut base_name_totals: BTreeMap<String, u32> = BTreeMap::new();
    for spec in &meta.test {
        if let (None, Some(gen_name)) = (&spec.file, &spec.generator) {
            let repeat = spec.repeat.unwrap_or(1).max(1);
            let base = spec.name.clone().unwrap_or_else(|| gen_name.clone());
            *base_name_totals.entry(base).or_insert(0) += repeat;
        }
    }
    let mut base_name_seq: BTreeMap<String, u32> = BTreeMap::new();

    for (spec_idx, spec) in meta.test.iter().enumerate() {
        let write_back_sample = spec.sample.unwrap_or(false);
        let subtask = spec
            .subtask
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        match (&spec.file, &spec.generator) {
            (Some(file), None) => {
                let idx = tests.len() + 1;
                if !skip_auto_samples
                    && let Some((input_rel, stem)) = normalize_sample_input_rel(file)
                {
                    let manual_ans_rel = find_sample_manual_ans_rel(&samples_dir, &stem);
                    let default_name = format!("sample-{stem}");
                    tests.push(ExpandedTest {
                        index: idx,
                        name: spec.name.clone().unwrap_or(default_name),
                        tag: spec.tag.clone().or_else(|| Some("sample".to_owned())),
                        subtask,
                        is_sample: true,
                        write_back_sample,
                        source: TestSource::Sample {
                            stem,
                            input_rel,
                            manual_ans_rel,
                        },
                        gen_cmd: None,
                        rule_index: Some(spec_idx),
                    });
                } else {
                    let default_name = Path::new(file)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("hand")
                        .to_owned();
                    tests.push(ExpandedTest {
                        index: idx,
                        name: spec.name.clone().unwrap_or(default_name),
                        tag: spec.tag.clone(),
                        subtask,
                        is_sample: write_back_sample,
                        write_back_sample,
                        source: TestSource::File {
                            file_rel: file.clone(),
                        },
                        gen_cmd: None,
                        rule_index: Some(spec_idx),
                    });
                }
            }
            (None, Some(gen_name)) => {
                let repeat = spec.repeat.unwrap_or(1).max(1);
                let raw_template = spec.args.clone().unwrap_or_default();
                let has_placeholder = raw_template.contains("{i}");
                let base_name = spec.name.clone().unwrap_or_else(|| gen_name.clone());
                let total_for_base = base_name_totals.get(&base_name).copied().unwrap_or(repeat);
                for i in 1..=repeat {
                    let expanded_raw = if has_placeholder {
                        raw_template.replace("{i}", &i.to_string())
                    } else if repeat > 1 {
                        if raw_template.trim().is_empty() {
                            i.to_string()
                        } else {
                            format!("{raw_template} {i}")
                        }
                    } else {
                        raw_template.clone()
                    };
                    let args = shlex::split(&expanded_raw).ok_or_else(|| {
                        JudgeError::InvalidConfig(format!(
                            "test #{} has unclosed quote in args: {expanded_raw:?}",
                            spec_idx + 1
                        ))
                    })?;
                    let idx = tests.len() + 1;
                    let seq_num = base_name_seq.entry(base_name.clone()).or_insert(0);
                    *seq_num += 1;
                    let name = if total_for_base > 1 {
                        format!("{base_name}-{seq_num}")
                    } else {
                        base_name.clone()
                    };
                    let gen_cmd = if expanded_raw.trim().is_empty() {
                        gen_name.clone()
                    } else {
                        format!("{gen_name} {expanded_raw}")
                    };
                    tests.push(ExpandedTest {
                        index: idx,
                        name,
                        tag: spec.tag.clone(),
                        subtask: subtask.clone(),
                        is_sample: write_back_sample,
                        write_back_sample,
                        source: TestSource::Generated {
                            gen_name: gen_name.clone(),
                            args,
                            args_raw: expanded_raw,
                        },
                        gen_cmd: Some(gen_cmd),
                        rule_index: Some(spec_idx),
                    });
                }
            }
            (Some(_), Some(_)) => {
                return Err(JudgeError::InvalidConfig(format!(
                    "[[test]] #{} cannot specify both `file` and `gen`",
                    spec_idx + 1
                )));
            }
            (None, None) => {
                return Err(JudgeError::InvalidConfig(format!(
                    "[[test]] #{} must specify either `file` or `gen`",
                    spec_idx + 1
                )));
            }
        }
    }

    Ok(tests)
}

type DirtyFlags = (bool, bool, bool);

fn inspect_dirty_input_cached(path: &Path) -> Option<DirtyFlags> {
    static CACHE: OnceLock<Mutex<HashMap<StatKey, DirtyFlags>>> = OnceLock::new();
    let meta = fs::metadata(path).ok()?;
    let len = meta.len();
    let key = (path.to_path_buf(), len, meta.modified().ok());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(&flags) = guard.get(&key)
    {
        return Some(flags);
    }

    let flags = if len == 0 {
        (false, false, false)
    } else {
        let mut file = File::open(path).ok()?;
        let mut buf = [0u8; STREAM_CHUNK_BYTES];
        let mut head = [0u8; 3];
        let mut head_len = 0usize;
        let mut prev_was_cr = false;
        let mut has_crlf = false;
        let mut last_byte: Option<u8> = None;

        loop {
            let n = file.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            let chunk = &buf[..n];
            if head_len < 3 {
                let take = (3 - head_len).min(n);
                head[head_len..head_len + take].copy_from_slice(&chunk[..take]);
                head_len += take;
            }
            if !has_crlf
                && ((prev_was_cr && chunk[0] == b'\n') || chunk.windows(2).any(|w| w == b"\r\n"))
            {
                has_crlf = true;
            }
            prev_was_cr = chunk[n - 1] == b'\r';
            last_byte = Some(chunk[n - 1]);
        }

        let has_bom = head_len == 3 && head == [0xEF, 0xBB, 0xBF];
        let missing_trailing_newline = last_byte.is_some_and(|b| b != b'\n');
        (has_crlf, has_bom, missing_trailing_newline)
    };

    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= STAT_CACHE_MAX_ENTRIES {
            guard.clear();
        }
        guard.insert(key, flags);
    }
    Some(flags)
}

/// Checks hand-written inputs in `samples/*.in` and `tests/*.in` for CRLF, UTF-8 BOM,
/// or missing trailing newline.
pub fn check_dirty_inputs(prob_dir: &Path) -> Vec<DirtyInputIssue> {
    let mut issues = Vec::new();

    let mut check_file = |rel: String, path: &Path| {
        let Some((has_crlf, has_bom, missing_trailing_newline)) = inspect_dirty_input_cached(path)
        else {
            return;
        };
        if has_bom || has_crlf || missing_trailing_newline {
            issues.push(DirtyInputIssue {
                path: rel,
                has_crlf,
                has_bom,
                missing_trailing_newline,
            });
        }
    };

    for (dir_name, recursive) in [("samples", false), ("tests", false)] {
        let dir = prob_dir.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        let walker = if recursive {
            WalkDir::new(&dir)
        } else {
            WalkDir::new(&dir).max_depth(1)
        };
        let mut paths: Vec<PathBuf> = walker
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .map(|e| e.path().to_path_buf())
            .filter(|p| {
                p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext == "in")
            })
            .collect();
        paths.sort();
        for p in paths {
            if let Ok(rel) = p.strip_prefix(prob_dir) {
                check_file(rel.to_string_lossy().replace('\\', "/"), &p);
            }
        }
    }

    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use xcpc_domain::TestSpec;

    #[test]
    fn expand_tests_deduplicates_explicit_sample_specs_and_preserves_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        let prob_dir = tmp.path();
        fs::create_dir_all(prob_dir.join("samples")).unwrap();
        fs::create_dir_all(prob_dir.join("tests")).unwrap();

        fs::write(prob_dir.join("samples/01.in"), "1\n").unwrap();
        fs::write(prob_dir.join("samples/01.ans"), "1\n").unwrap();
        fs::write(prob_dir.join("samples/02.in"), "2\n").unwrap();
        fs::write(prob_dir.join("samples/02.out"), "2\n").unwrap();
        fs::write(prob_dir.join("samples/03.in"), "3\n").unwrap();
        fs::write(prob_dir.join("samples/03.ans"), "3\n").unwrap();
        fs::write(prob_dir.join("samples/04.in"), "4\n").unwrap();
        fs::write(prob_dir.join("samples/04.ans"), "4\n").unwrap();
        fs::write(prob_dir.join("tests/05.in"), "5\n").unwrap();

        let meta = ProblemMeta {
            test: vec![
                TestSpec {
                    file: Some("samples/01.in".to_owned()),
                    subtask: Some("sub1".to_owned()),
                    ..Default::default()
                },
                TestSpec {
                    file: Some("./samples/02.in".to_owned()),
                    subtask: Some("sub1".to_owned()),
                    name: Some("custom-s2".to_owned()),
                    ..Default::default()
                },
                TestSpec {
                    file: Some(r"samples\03.in".to_owned()),
                    subtask: Some("sub2".to_owned()),
                    ..Default::default()
                },
                TestSpec {
                    file: Some("tests/05.in".to_owned()),
                    subtask: Some("sub2".to_owned()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let expanded = expand_tests(prob_dir, &meta).unwrap();
        assert_eq!(
            expanded.len(),
            5,
            "each sample should appear once: {expanded:#?}"
        );

        // Leading auto-expanded sample: only unreferenced samples/04.in.
        assert_eq!(expanded[0].name, "sample-04");
        assert!(expanded[0].is_sample);
        assert_eq!(expanded[0].subtask, None);
        assert_eq!(
            expanded[0].source,
            TestSource::Sample {
                stem: "04".to_owned(),
                input_rel: "samples/04.in".to_owned(),
                manual_ans_rel: Some("samples/04.ans".to_owned()),
            }
        );

        // Explicit samples preserve is_sample, subtask, and manual_ans_rel.
        assert_eq!(expanded[1].name, "sample-01");
        assert!(expanded[1].is_sample);
        assert_eq!(expanded[1].subtask.as_deref(), Some("sub1"));
        assert_eq!(
            expanded[1].source,
            TestSource::Sample {
                stem: "01".to_owned(),
                input_rel: "samples/01.in".to_owned(),
                manual_ans_rel: Some("samples/01.ans".to_owned()),
            }
        );

        assert_eq!(expanded[2].name, "custom-s2");
        assert!(expanded[2].is_sample);
        assert_eq!(expanded[2].subtask.as_deref(), Some("sub1"));
        assert_eq!(
            expanded[2].source,
            TestSource::Sample {
                stem: "02".to_owned(),
                input_rel: "samples/02.in".to_owned(),
                manual_ans_rel: Some("samples/02.out".to_owned()),
            }
        );

        assert_eq!(expanded[3].name, "sample-03");
        assert!(expanded[3].is_sample);
        assert_eq!(expanded[3].subtask.as_deref(), Some("sub2"));
        assert_eq!(
            expanded[3].source,
            TestSource::Sample {
                stem: "03".to_owned(),
                input_rel: "samples/03.in".to_owned(),
                manual_ans_rel: Some("samples/03.ans".to_owned()),
            }
        );

        // Regular non-sample test stays TestSource::File with is_sample = false.
        assert!(!expanded[4].is_sample);
        assert_eq!(expanded[4].subtask.as_deref(), Some("sub2"));
        assert_eq!(
            expanded[4].source,
            TestSource::File {
                file_rel: "tests/05.in".to_owned(),
            }
        );
    }

    #[test]
    fn expand_tests_keeps_skipping_auto_samples_for_interactive_problems() {
        let tmp = tempfile::tempdir().unwrap();
        let prob_dir = tmp.path();
        fs::create_dir_all(prob_dir.join("samples")).unwrap();
        fs::create_dir_all(prob_dir.join("tests")).unwrap();
        fs::write(prob_dir.join("interactor.cpp"), "int main(){}\n").unwrap();
        fs::write(prob_dir.join("samples/01.in"), "1\n").unwrap();
        fs::write(prob_dir.join("tests/01.in"), "2\n").unwrap();

        let meta = ProblemMeta {
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };

        let expanded = expand_tests(prob_dir, &meta).unwrap();
        assert_eq!(expanded.len(), 1);
        assert!(!expanded[0].is_sample);
    }
}
