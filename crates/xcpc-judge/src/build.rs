//! Full package build & strict verification pipeline (`build_package`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use xcpc_storage::Workspace;

use crate::assets::{resolve_testlib, standard_checker_source};
use crate::cache::{CompiledDepEntry, JudgeCache, write_atomic};
use crate::error::{JudgeError, Result, io_err};
use crate::package::{
    CheckerSpec, DiscoveredSolution, ExpandedTest, TestSource, check_dirty_inputs,
    collect_test_outputs_manifest, compute_package_hash_for_scope, discover_solutions,
    effective_run_limits, expand_tests, find_generator_source, find_grader_headers,
    find_grader_source, find_interactor_source, find_validator_source, has_explicit_checker,
    is_legacy_frozen_snapshot, load_latest_report_in_dir, resolve_checker_spec,
    resolve_package_scope, verified_report_path_in_dir,
};
use crate::report::{
    BuildMode, BuildReport, GateResult, GateStatus, InteractionTranscript, MatrixCell,
    ProgressEvent, SafetyMargin, SelfTestResult, SolutionSummary, TestOutputEntry, TestSummary,
};
use crate::runner::{
    RunLimits, RunOutcome, Verdict, run_checker_with_score, run_multi_run_interactive,
    run_multi_run_process, run_process, run_validator_with_group,
};
use crate::subtask::{evaluate_solution_subtasks, validate_subtask_config};
use crate::toolchain::{
    CompileFailure, CompileResult, CppStd, GraderLinkSpec, SourceLanguage, compile_cached,
    compile_linked_cached, resolve_active_compiler,
};

/// Options controlling `build_package`.
#[derive(Debug, Clone, Default)]
pub struct BuildOptions {
    pub mode: BuildMode,
    /// Optional subset of tests (1-based index, test name, or tag). Must be empty in `Verify` mode.
    pub tests: Vec<String>,
    /// Optional subset of solution names. Must be empty in `Verify` mode.
    pub solutions: Vec<String>,
    /// Parallelism for compile, generator, validator, checker (default: CPU count).
    pub jobs: Option<usize>,
    /// Parallelism for running solutions (default: 1 = serial to avoid cache/turbo contention).
    pub solution_jobs: Option<usize>,
    /// Optional explicit compiler path override.
    pub cxx_override: Option<PathBuf>,
    /// Optional explicit cache directory override (default: `~/.cache/xcpc`).
    pub cache_dir: Option<PathBuf>,
    /// Check inside this contest: run under the contest's overridden time and memory limits.
    /// The verified state is kept per limit context ([`crate::contest_limits_key`]).
    pub contest: Option<String>,
}

/// Optional progress callback invoked during `build_package`.
pub type ProgressCallback<'a> = &'a (dyn Fn(ProgressEvent) + Send + Sync);

/// Outcome status of a single problem within `build_packages_batch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchBuildItemStatus {
    Passed,
    Failed,
    Skipped,
    Error,
    Cancelled,
}

/// Per-problem result entry in [`BatchBuildReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchBuildItemResult {
    pub problem_id: String,
    pub status: BatchBuildItemStatus,
    pub verified: bool,
    pub elapsed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Live streaming progress event emitted by [`build_packages_batch`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BatchBuildEvent {
    ProblemStarted {
        problem_id: String,
        index: usize,
        total: usize,
    },
    ProblemProgress {
        problem_id: String,
        index: usize,
        total: usize,
        event: ProgressEvent,
    },
    ProblemFinished {
        item: BatchBuildItemResult,
        index: usize,
        total: usize,
    },
    Cancelled {
        completed: usize,
        total: usize,
    },
    AllFinished {
        passed: usize,
        failed: usize,
        skipped: usize,
        cancelled: usize,
        total: usize,
        elapsed_ms: u64,
    },
}

/// Aggregated report returned by [`build_packages_batch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchBuildReport {
    pub ok: bool,
    pub cancelled: bool,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub cancelled_count: usize,
    pub elapsed_ms: u64,
    pub items: Vec<BatchBuildItemResult>,
}

/// Shared sequential batch driver used by [`build_packages_batch`] and
/// [`crate::sanitize::sanitize_packages_batch`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_packages_batch(
    ws: &Workspace,
    slugs: &[String],
    contest: Option<&str>,
    cxx_override: Option<&Path>,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<&(dyn Fn(BatchBuildEvent) + Send + Sync)>,
    format_skip_message: impl Fn(&str) -> String,
    emit_problem_finished_on_midflight_cancel: bool,
    run_problem: impl Fn(
        &str,
        Option<Arc<AtomicBool>>,
        Option<ProgressCallback<'_>>,
    ) -> Result<BatchBuildItemResult>,
) -> Result<BatchBuildReport> {
    if ws.is_read_only() {
        return Err(JudgeError::Storage(xcpc_storage::Error::ReadOnly));
    }
    resolve_active_compiler(cxx_override)?;

    let mut seen = HashSet::with_capacity(slugs.len());
    let unique_slugs: Vec<String> = slugs
        .iter()
        .filter(|s| seen.insert((*s).as_str()))
        .cloned()
        .collect();

    let total = unique_slugs.len();
    let batch_start = Instant::now();

    let is_cancelled = || cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed));
    let emit = |ev: BatchBuildEvent| {
        if let Some(cb) = progress {
            cb(ev);
        }
    };

    let mut items = Vec::with_capacity(total);
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut cancelled_count = 0usize;
    let mut was_cancelled = false;

    for (index, slug) in unique_slugs.iter().enumerate() {
        if is_cancelled() {
            was_cancelled = true;
            for rem_slug in &unique_slugs[index..] {
                cancelled_count += 1;
                items.push(BatchBuildItemResult {
                    problem_id: rem_slug.clone(),
                    status: BatchBuildItemStatus::Cancelled,
                    verified: false,
                    elapsed_ms: 0,
                    code: Some(JudgeError::Cancelled.code().to_owned()),
                    message: Some(JudgeError::Cancelled.human_message()),
                });
            }
            emit(BatchBuildEvent::Cancelled {
                completed: index,
                total,
            });
            break;
        }

        let item_start = Instant::now();

        let scope = match resolve_package_scope(ws, slug, contest) {
            Ok(s) => s,
            Err(je) => {
                let item = BatchBuildItemResult {
                    problem_id: slug.clone(),
                    status: BatchBuildItemStatus::Error,
                    verified: false,
                    elapsed_ms: item_start.elapsed().as_millis() as u64,
                    code: Some(je.code().to_owned()),
                    message: Some(je.human_message()),
                };
                failed += 1;
                emit(BatchBuildEvent::ProblemFinished {
                    item: item.clone(),
                    index,
                    total,
                });
                items.push(item);
                continue;
            }
        };

        let problem = match if scope.is_frozen_contest {
            ws.load_problem_at(slug, &scope.problem_dir_rel)
        } else {
            ws.load_problem(slug)
        } {
            Ok(p) => p,
            Err(e) => {
                let je = JudgeError::Storage(e);
                let item = BatchBuildItemResult {
                    problem_id: slug.clone(),
                    status: BatchBuildItemStatus::Error,
                    verified: false,
                    elapsed_ms: item_start.elapsed().as_millis() as u64,
                    code: Some(je.code().to_owned()),
                    message: Some(je.human_message()),
                };
                failed += 1;
                emit(BatchBuildEvent::ProblemFinished {
                    item: item.clone(),
                    index,
                    total,
                });
                items.push(item);
                continue;
            }
        };

        let prob_dir = scope.problem_dir;

        if !problem.meta.has_package_in_dir(&prob_dir) && find_grader_source(&prob_dir).is_none() {
            let item = BatchBuildItemResult {
                problem_id: slug.clone(),
                status: BatchBuildItemStatus::Skipped,
                verified: false,
                elapsed_ms: item_start.elapsed().as_millis() as u64,
                code: Some("not_a_package".to_owned()),
                message: Some(format_skip_message(slug)),
            };
            skipped += 1;
            emit(BatchBuildEvent::ProblemFinished {
                item: item.clone(),
                index,
                total,
            });
            items.push(item);
            continue;
        }

        emit(BatchBuildEvent::ProblemStarted {
            problem_id: slug.clone(),
            index,
            total,
        });

        let wrapped_cb = |ev: ProgressEvent| {
            if let Some(cb) = progress {
                cb(BatchBuildEvent::ProblemProgress {
                    problem_id: slug.clone(),
                    index,
                    total,
                    event: ev,
                });
            }
        };
        let inner_progress: Option<ProgressCallback<'_>> =
            progress.map(|_| &wrapped_cb as ProgressCallback<'_>);

        match run_problem(slug, cancel.clone(), inner_progress) {
            Ok(mut item) => {
                item.elapsed_ms = item_start.elapsed().as_millis() as u64;
                match item.status {
                    BatchBuildItemStatus::Passed => passed += 1,
                    BatchBuildItemStatus::Skipped => skipped += 1,
                    BatchBuildItemStatus::Failed | BatchBuildItemStatus::Error => failed += 1,
                    BatchBuildItemStatus::Cancelled => cancelled_count += 1,
                }
                emit(BatchBuildEvent::ProblemFinished {
                    item: item.clone(),
                    index,
                    total,
                });
                items.push(item);
            }
            Err(JudgeError::Cancelled) => {
                was_cancelled = true;
                let remaining_start = if emit_problem_finished_on_midflight_cancel {
                    let item = BatchBuildItemResult {
                        problem_id: slug.clone(),
                        status: BatchBuildItemStatus::Cancelled,
                        verified: false,
                        elapsed_ms: item_start.elapsed().as_millis() as u64,
                        code: Some(JudgeError::Cancelled.code().to_owned()),
                        message: Some(JudgeError::Cancelled.human_message()),
                    };
                    cancelled_count += 1;
                    emit(BatchBuildEvent::ProblemFinished {
                        item: item.clone(),
                        index,
                        total,
                    });
                    items.push(item);
                    index + 1
                } else {
                    index
                };

                for rem_slug in &unique_slugs[remaining_start..] {
                    cancelled_count += 1;
                    items.push(BatchBuildItemResult {
                        problem_id: rem_slug.clone(),
                        status: BatchBuildItemStatus::Cancelled,
                        verified: false,
                        elapsed_ms: 0,
                        code: Some(JudgeError::Cancelled.code().to_owned()),
                        message: Some(JudgeError::Cancelled.human_message()),
                    });
                }
                emit(BatchBuildEvent::Cancelled {
                    completed: index,
                    total,
                });
                break;
            }
            Err(e) => {
                failed += 1;
                let item = BatchBuildItemResult {
                    problem_id: slug.clone(),
                    status: BatchBuildItemStatus::Error,
                    verified: false,
                    elapsed_ms: item_start.elapsed().as_millis() as u64,
                    code: Some(e.code().to_owned()),
                    message: Some(e.human_message()),
                };
                emit(BatchBuildEvent::ProblemFinished {
                    item: item.clone(),
                    index,
                    total,
                });
                items.push(item);
            }
        }
    }

    let elapsed_ms = batch_start.elapsed().as_millis() as u64;
    emit(BatchBuildEvent::AllFinished {
        passed,
        failed,
        skipped,
        cancelled: cancelled_count,
        total,
        elapsed_ms,
    });

    Ok(BatchBuildReport {
        ok: failed == 0 && !was_cancelled,
        cancelled: was_cancelled,
        total,
        passed,
        failed,
        skipped,
        cancelled_count,
        elapsed_ms,
        items,
    })
}

/// Builds and/or strictly verifies multiple problem packages strictly sequentially.
///
/// Deduplicates `slugs` preserving caller order, pre-checks workspace writability and active
/// compiler once upfront, skips pure-publishing problems (`not_a_package`), and supports
/// cooperative cancellation via `cancel`.
pub fn build_packages_batch(
    ws: &Workspace,
    slugs: &[String],
    opts: &BuildOptions,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<&(dyn Fn(BatchBuildEvent) + Send + Sync)>,
) -> Result<BatchBuildReport> {
    run_packages_batch(
        ws,
        slugs,
        opts.contest.as_deref(),
        opts.cxx_override.as_deref(),
        cancel,
        progress,
        |slug| format!("题目「{slug}」为纯出版题（未配置题目包），已跳过。"),
        true,
        |slug, item_cancel, inner_progress| {
            let report = build_package(ws, slug, opts, item_cancel, inner_progress)?;
            let item = if report.ok {
                BatchBuildItemResult {
                    problem_id: slug.to_owned(),
                    status: BatchBuildItemStatus::Passed,
                    verified: report.verified,
                    elapsed_ms: 0,
                    code: None,
                    message: None,
                }
            } else {
                let msg = report
                    .gates
                    .iter()
                    .find(|g| g.status == GateStatus::Fail)
                    .map(|g| format!("{}：{}", g.title, g.message))
                    .or_else(|| report.diagnostics.first().cloned())
                    .unwrap_or_else(|| "题目包构建未通过验收门禁。".to_owned());
                BatchBuildItemResult {
                    problem_id: slug.to_owned(),
                    status: BatchBuildItemStatus::Failed,
                    verified: false,
                    elapsed_ms: 0,
                    code: Some("build_failed".to_owned()),
                    message: Some(msg),
                }
            };
            Ok(item)
        },
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedSolutionRun {
    verdict: Verdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    score_ratio: Option<f64>,
    cpu_time_ms: u64,
    wall_time_ms: u64,
    peak_memory_kib: u64,
    checker_message: String,
    stderr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transcript: Option<InteractionTranscript>,
}

#[derive(Debug, Clone)]
struct CompileTarget {
    id: String,
    display_path: String,
    language: SourceLanguage,
    source_bytes: Vec<u8>,
    disk_path: Option<PathBuf>,
    is_solution: bool,
}

/// Builds and/or strictly verifies a problem package.
///
/// Writes `build/problems/<slug>/report.json` atomically. When `mode == Verify` and all hard
/// gates pass, also writes `build/problems/<slug>/verified_report.json` so subsequent `Debug`
/// or subset runs never overwrite the verified acceptance state.
pub fn build_package(
    ws: &Workspace,
    slug: &str,
    opts: &BuildOptions,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<ProgressCallback<'_>>,
) -> Result<BuildReport> {
    let check_cancel = || -> Result<()> {
        if let Some(ref c) = cancel
            && c.load(Ordering::Relaxed)
        {
            return Err(JudgeError::Cancelled);
        }
        Ok(())
    };

    let emit = |ev: ProgressEvent| {
        if let Some(cb) = progress {
            cb(ev);
        }
    };

    check_cancel()?;

    let is_subset = !opts.tests.is_empty() || !opts.solutions.is_empty();
    if opts.mode == BuildMode::Verify && is_subset {
        return Err(JudgeError::InvalidConfig(
            "verify mode requires full tests and full solutions (remove --tests / --solutions)"
                .to_owned(),
        ));
    }

    let scope = resolve_package_scope(ws, slug, opts.contest.as_deref())?;
    let problem = if scope.is_frozen_contest {
        ws.load_problem_at(slug, &scope.problem_dir_rel)?
    } else {
        ws.load_problem(slug)?
    };
    let prob_dir = scope.problem_dir.clone();
    if scope.is_frozen_contest && is_legacy_frozen_snapshot(&prob_dir, &problem.meta) {
        return Err(JudgeError::InvalidConfig(format!(
            "frozen contest `{}` snapshot for `{slug}` is missing judge source files (legacy snapshot); please unfreeze and refreeze the contest",
            opts.contest.as_deref().unwrap_or_default()
        )));
    }
    fs::create_dir_all(&scope.build_dir)
        .map_err(|e| io_err(format!("create build dir {}", scope.build_dir.display()), e))?;
    let lock_path = scope.build_dir.join(".build.lock");
    let _build_lock = acquire_problem_build_lock(&lock_path)?;

    let compiler = resolve_active_compiler(opts.cxx_override.as_deref())?;
    let mut package_hash =
        compute_package_hash_for_scope(ws, slug, opts.contest.as_deref(), &scope, Some(&compiler))?;
    let cache = match &opts.cache_dir {
        Some(dir) => JudgeCache::open(dir)?,
        None => JudgeCache::open_default()?,
    };
    let testlib = resolve_testlib(&scope.testlib_root, &prob_dir);

    let limits = effective_run_limits(ws, slug, opts.contest.as_deref())?;

    let interactor_src = find_interactor_source(&prob_dir);
    let is_interactive = interactor_src.is_some();
    let grader_spec = GraderLinkSpec::from_problem_dir(&prob_dir)?;
    let sample_grader_spec = GraderLinkSpec::from_sample_grader(&prob_dir)?;
    let grader_rel = grader_spec.as_ref().map(|g| g.grader_rel.clone());
    let sample_grader_rel = sample_grader_spec.as_ref().map(|g| g.grader_rel.clone());
    let grader_headers: Vec<String> = find_grader_headers(&prob_dir)
        .into_iter()
        .map(|(_, rel)| rel)
        .collect();
    let runs = problem.meta.run_count();
    let use_checker = !is_interactive || has_explicit_checker(&prob_dir, &problem.meta);
    let checker_spec = resolve_checker_spec(&prob_dir, &problem.meta)?;
    let checker_display = if use_checker {
        checker_spec.display_name().to_owned()
    } else {
        "interactor".to_owned()
    };
    let validator_src = find_validator_source(&prob_dir);
    let all_tests = expand_tests(&prob_dir, &problem.meta)?;
    let all_solutions = discover_solutions(&prob_dir, &problem.meta)?;
    let subtask_val = validate_subtask_config(&problem.meta.subtask, &all_tests);
    let has_subtasks = !problem.meta.subtask.is_empty();

    // Validate main solution: must have exactly one `main = true`.
    let main_solutions: Vec<&DiscoveredSolution> =
        all_solutions.iter().filter(|s| s.is_main).collect();
    if main_solutions.is_empty() {
        return Err(JudgeError::NoMainSolution(slug.to_owned()));
    }
    if main_solutions.len() > 1 {
        return Err(JudgeError::MultipleMainSolutions(
            slug.to_owned(),
            main_solutions.iter().map(|s| s.name.clone()).collect(),
        ));
    }
    let main_sol = main_solutions[0].clone();

    // Apply subset filters.
    let selected_tests: Vec<ExpandedTest> = if opts.tests.is_empty() {
        all_tests.clone()
    } else {
        let filtered: Vec<ExpandedTest> = all_tests
            .iter()
            .filter(|t| matches_test_filter(t, &opts.tests))
            .cloned()
            .collect();
        if filtered.is_empty() {
            return Err(JudgeError::TestNotFound(opts.tests.join(", ")));
        }
        filtered
    };

    let selected_solutions: Vec<DiscoveredSolution> = if opts.solutions.is_empty() {
        all_solutions.clone()
    } else {
        let wanted: HashSet<&str> = opts.solutions.iter().map(String::as_str).collect();
        for w in &wanted {
            if !all_solutions.iter().any(|s| s.name == *w) {
                return Err(JudgeError::SolutionNotFound((*w).to_owned()));
            }
        }
        all_solutions
            .iter()
            .filter(|s| wanted.contains(s.name.as_str()))
            .cloned()
            .collect()
    };

    // Dirty input check on hand-written files.
    let dirty_inputs = check_dirty_inputs(&prob_dir);

    // Parallel thread pool for compile / self-test / generate / validate / check.
    let parallel_jobs = opts.jobs.filter(|&n| n > 0).unwrap_or_else(|| {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
    });
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(parallel_jobs)
        .build()
        .map_err(|e| JudgeError::Internal(format!("create thread pool: {e}")))?;

    // Collect compilation targets.
    let mut compile_targets: Vec<CompileTarget> = Vec::new();
    if let Some((ref p, ref rel, lang)) = validator_src {
        let bytes = fs::read(p).map_err(|e| io_err(format!("read {}", p.display()), e))?;
        compile_targets.push(CompileTarget {
            id: "validator".to_owned(),
            display_path: rel.clone(),
            language: lang,
            source_bytes: bytes,
            disk_path: Some(p.clone()),
            is_solution: false,
        });
    }

    if let Some((ref p, ref rel, lang)) = interactor_src {
        let bytes = fs::read(p).map_err(|e| io_err(format!("read {}", p.display()), e))?;
        compile_targets.push(CompileTarget {
            id: "interactor".to_owned(),
            display_path: rel.clone(),
            language: lang,
            source_bytes: bytes,
            disk_path: Some(p.clone()),
            is_solution: false,
        });
    }

    if use_checker {
        match &checker_spec {
            CheckerSpec::Builtin(name) => {
                let src = standard_checker_source(name)
                    .ok_or_else(|| JudgeError::UnknownChecker(name.clone()))?;
                compile_targets.push(CompileTarget {
                    id: "checker".to_owned(),
                    display_path: format!("<builtin:{name}>"),
                    language: SourceLanguage::Cpp { std: CppStd::Cpp20 },
                    source_bytes: src.as_bytes().to_vec(),
                    disk_path: None,
                    is_solution: false,
                });
            }
            CheckerSpec::Custom { path, display_name } => {
                let lang = SourceLanguage::from_path(path)
                    .unwrap_or(SourceLanguage::Cpp { std: CppStd::Cpp20 });
                let bytes =
                    fs::read(path).map_err(|e| io_err(format!("read {}", path.display()), e))?;
                compile_targets.push(CompileTarget {
                    id: "checker".to_owned(),
                    display_path: display_name.clone(),
                    language: lang,
                    source_bytes: bytes,
                    disk_path: Some(path.clone()),
                    is_solution: false,
                });
            }
        }
    }

    // Unique generators needed for selected tests.
    let mut seen_gens = HashSet::new();
    for t in &selected_tests {
        if let TestSource::Generated { ref gen_name, .. } = t.source
            && seen_gens.insert(gen_name.clone())
        {
            let (p, rel, lang) = find_generator_source(&prob_dir, gen_name)?;
            let bytes = fs::read(&p).map_err(|e| io_err(format!("read {}", p.display()), e))?;
            compile_targets.push(CompileTarget {
                id: format!("gen:{gen_name}"),
                display_path: rel,
                language: lang,
                source_bytes: bytes,
                disk_path: Some(p),
                is_solution: false,
            });
        }
    }

    // Solutions to compile: always include main_sol (needed to produce .ans) plus selected solutions.
    let mut sol_ids_seen = HashSet::new();
    let mut main_sol_bytes = Vec::new();
    for s in std::iter::once(&main_sol).chain(selected_solutions.iter()) {
        if sol_ids_seen.insert(s.name.clone()) {
            let bytes = fs::read(&s.source_path)
                .map_err(|e| io_err(format!("read {}", s.source_path.display()), e))?;
            if s.name == main_sol.name {
                main_sol_bytes = bytes.clone();
            }
            compile_targets.push(CompileTarget {
                id: format!("sol:{}", s.name),
                display_path: s.source_rel.clone(),
                language: s.language,
                source_bytes: bytes,
                disk_path: Some(s.source_path.clone()),
                is_solution: true,
            });
        }
    }

    check_cancel()?;

    // Phase 2: Parallel compilation.
    let total_compile = compile_targets.len();
    let done_compile = AtomicUsize::new(0);
    let compile_results: Vec<(String, std::result::Result<CompileResult, CompileFailure>)> = pool
        .install(|| {
            compile_targets
                .par_iter()
                .map(|t| {
                    let res = if t.is_solution
                        && let Some(ref grader) = grader_spec
                        && let Some(sol_disk_path) = t.disk_path.as_deref()
                    {
                        compile_linked_cached(
                            &cache,
                            &compiler,
                            grader,
                            t.language,
                            &t.id,
                            &t.display_path,
                            &t.source_bytes,
                            sol_disk_path,
                        )
                    } else {
                        compile_cached(
                            &cache,
                            &compiler,
                            t.language,
                            &t.id,
                            &t.display_path,
                            &t.source_bytes,
                            t.disk_path.as_deref(),
                            &testlib,
                        )
                    };
                    let completed = done_compile.fetch_add(1, Ordering::Relaxed) + 1;
                    emit(ProgressEvent::Compiling {
                        target: t.id.clone(),
                        completed,
                        total: total_compile,
                    });
                    (t.id.clone(), res)
                })
                .collect()
        });

    let mut compiled: HashMap<String, CompileResult> = HashMap::new();
    let mut compile_failures: Vec<CompileFailure> = Vec::new();
    for (id, res) in compile_results {
        match res {
            Ok(cr) => {
                compiled.insert(id, cr);
            }
            Err(fail) => {
                compile_failures.push(fail);
            }
        }
    }

    if !compile_failures.is_empty() {
        let mut diagnostics = Vec::new();
        for f in &compile_failures {
            diagnostics.push(format!("compile error in {} ({})", f.target, f.source_path));
        }
        let first_file = compile_failures.first().map(|f| {
            f.diagnostics
                .iter()
                .find_map(|d| d.file.clone())
                .unwrap_or_else(|| f.source_path.clone())
        });
        let gates = vec![GateResult {
            id: "compile".to_owned(),
            title: "编译通过".to_owned(),
            status: GateStatus::Fail,
            message: format!("{} 个目标编译失败", compile_failures.len()),
            file: first_file,
        }];
        let report = BuildReport {
            problem_id: slug.to_owned(),
            package_hash,
            mode: opts.mode,
            verified: false,
            ok: false,
            subset: is_subset,
            built_at_epoch_secs: now_epoch_secs(),
            compiler: Some(compiler),
            checker: checker_display,
            interactive: is_interactive,
            grader: grader_rel,
            sample_grader: sample_grader_rel,
            grader_headers,
            runs,
            subtasks: subtask_val.summaries,
            total_score: has_subtasks.then_some(subtask_val.total_score),
            compile_failures,
            dirty_inputs,
            self_tests: vec![],
            tests: vec![],
            test_outputs: vec![],
            compiled_deps: None,
            solutions: vec![],
            matrix: vec![],
            gates,
            safety_margin: SafetyMargin {
                time_limit_ms: limits.time_limit_ms,
                memory_limit_kib: limits.memory_limit_kib,
                ..Default::default()
            },
            diagnostics,
            repro_commands: vec![],
            next_steps: vec!["修复编译错误后重新运行构建。".to_owned()],
        };
        persist_report(&scope.build_dir, None, &report)?;
        emit(ProgressEvent::Finished {
            ok: false,
            verified: false,
        });
        return Ok(report);
    }

    // Optional sample grader compile check (compile-only, never executed).
    let sample_grader_compile_result: Option<std::result::Result<CompileResult, CompileFailure>> =
        if let Some(ref sample_grader) = sample_grader_spec {
            let res = compile_linked_cached(
                &cache,
                &compiler,
                sample_grader,
                main_sol.language,
                "sample_grader",
                &sample_grader.grader_rel,
                &main_sol_bytes,
                &main_sol.source_path,
            );
            Some(res)
        } else {
            None
        };

    let compiled_deps = collect_compiled_deps(
        compiled
            .values()
            .map(|cr| cr.compiled_deps.as_deref())
            .chain(
                sample_grader_compile_result
                    .iter()
                    .filter_map(|res| res.as_ref().ok().map(|cr| cr.compiled_deps.as_deref())),
            ),
    );

    check_cancel()?;

    // Phase 3: Self-tests (validator + custom checker) in parallel.
    let validator_bin = compiled.get("validator");
    let interactor_bin = compiled.get("interactor");
    let checker_bin = if use_checker {
        Some(compiled.get("checker").ok_or_else(|| {
            JudgeError::Internal("checker binary missing after compile".to_owned())
        })?)
    } else {
        None
    };

    let self_tests = run_self_tests(
        &pool,
        &prob_dir,
        validator_bin.map(|c| c.binary_path.as_path()),
        &checker_spec,
        checker_bin.map(|c| c.binary_path.as_path()),
        cancel.as_ref(),
        &emit,
    )?;

    check_cancel()?;

    // Phase 4: Materialize test inputs into a temporary staging directory under
    // `scope.build_dir` in parallel, swapping into `tests/` atomically only after
    // full builds succeed so interrupted or subset runs never mutate `tests/` in place.
    let build_tests_dir = scope.build_dir.join("tests");
    let staging_dir = tempfile::Builder::new()
        .prefix(".tests-staging-")
        .tempdir_in(&scope.build_dir)
        .map_err(|e| {
            io_err(
                format!("create staging tests dir in {}", scope.build_dir.display()),
                e,
            )
        })?;
    let staging_tests_dir = staging_dir.path().to_path_buf();

    let total_gen = selected_tests.len();
    let done_gen = AtomicUsize::new(0);
    let materialized: Vec<Result<MaterializedTest>> = pool.install(|| {
        selected_tests
            .par_iter()
            .map(|t| {
                let res = materialize_test(
                    &prob_dir,
                    &staging_tests_dir,
                    t,
                    &compiled,
                    &cache,
                    cancel.as_ref(),
                );
                let completed = done_gen.fetch_add(1, Ordering::Relaxed) + 1;
                emit(ProgressEvent::Generating {
                    test_name: t.name.clone(),
                    completed,
                    total: total_gen,
                });
                res
            })
            .collect()
    });

    let mut mat_tests: Vec<MaterializedTest> = Vec::with_capacity(materialized.len());
    for item in materialized {
        mat_tests.push(item?);
    }

    check_cancel()?;

    // Phase 5: Validate all materialized test inputs in parallel (if validator exists).
    let val_results: Vec<Result<Option<std::result::Result<(), String>>>> =
        if let Some(val_cr) = validator_bin {
            let total_val = mat_tests.len();
            let done_val = AtomicUsize::new(0);
            pool.install(|| {
                mat_tests
                    .par_iter()
                    .map(|mt| {
                        let r = run_validator_with_group(
                            &val_cr.binary_path,
                            &mt.input_path,
                            mt.spec.subtask.as_deref(),
                            cancel.as_ref(),
                        )?;
                        let completed = done_val.fetch_add(1, Ordering::Relaxed) + 1;
                        emit(ProgressEvent::Validating {
                            test_name: mt.spec.name.clone(),
                            completed,
                            total: total_val,
                        });
                        Ok(Some(r))
                    })
                    .collect()
            })
        } else {
            (0..mat_tests.len()).map(|_| Ok(None)).collect()
        };

    let mut test_summaries = Vec::with_capacity(mat_tests.len());
    let mut diagnostics = Vec::new();
    let mut repro_commands = Vec::new();
    let mut all_validator_ok = true;

    for (mt, vr) in mat_tests.iter().zip(val_results) {
        let vr = vr?;
        let (val_ok, val_msg) = match vr {
            None => (None, None),
            Some(Ok(())) => (Some(true), None),
            Some(Err(msg)) => {
                all_validator_ok = false;
                diagnostics.push(format!(
                    "validator failed on test #{} ({}): {msg}",
                    mt.spec.index, mt.spec.name
                ));
                repro_commands.push(format!(
                    "xcpc package build {slug} --tests {}",
                    mt.spec.index
                ));
                (Some(false), Some(msg))
            }
        };
        test_summaries.push(TestSummary {
            index: mt.spec.index,
            name: mt.spec.name.clone(),
            tag: mt.spec.tag.clone(),
            subtask: mt.spec.subtask.clone(),
            is_sample: mt.spec.is_sample,
            size_bytes: mt.size_bytes,
            gen_cmd: mt.spec.gen_cmd.clone(),
            validator_ok: val_ok,
            validator_message: val_msg,
            is_anomalous: val_ok == Some(false),
        });
    }

    check_cancel()?;

    // Phase 6: Run main solution (`std`) to generate `.ans` (when needed) and validate samples.
    let sol_jobs = opts.solution_jobs.unwrap_or(1).max(1);
    let main_cr = compiled
        .get(&format!("sol:{}", main_sol.name))
        .ok_or_else(|| JudgeError::Internal("main solution binary missing".to_owned()))?;

    // Total solution-test runs for progress reporting.
    let mut planned_runs = mat_tests.len(); // main_sol always runs on all selected tests
    for sol in &selected_solutions {
        if sol.name == main_sol.name {
            continue;
        }
        planned_runs += mat_tests
            .iter()
            .filter(|mt| solution_applies_to_test(sol, &mt.spec))
            .count();
    }
    let done_runs = AtomicUsize::new(0);

    let mut ans_paths: Vec<Option<(PathBuf, String)>> = vec![None; mat_tests.len()];
    let mut matrix_cells: Vec<MatrixCell> = Vec::new();
    let include_main_in_report = selected_solutions.iter().any(|s| s.name == main_sol.name);

    // Track existing sample input hashes and next sample number for idempotent `sample = true` write-back.
    let mut existing_sample_in_hashes = collect_existing_sample_input_hashes(&prob_dir);
    let mut next_sample_num = next_available_sample_number(&prob_dir);
    let mut wrote_back_sample = false;
    let mut main_all_ac = true;

    for (idx, mt) in mat_tests.iter().enumerate() {
        check_cancel()?;
        let out_path = staging_tests_dir.join(format!("{:03}.ans", mt.spec.index));

        let (
            cell_verdict,
            cell_ratio,
            checker_msg,
            cpu_time_ms,
            wall_time_ms,
            peak_memory_kib,
            cache_hit,
            stderr,
            transcript,
            main_output_preview,
        ) = if let Some(inter_cr) = interactor_bin {
            let tout_tmp = tempfile::NamedTempFile::new()
                .map_err(|e| io_err("create temp interactor tout", e))?
                .into_temp_path();
            let inter_out = run_multi_run_interactive(
                &inter_cr.binary_path,
                &main_cr.binary_path,
                &mt.input_path,
                &tout_tmp,
                runs,
                limits,
                cancel.as_ref(),
            )?;
            let mut verdict = inter_out.verdict;
            let mut ratio = inter_out.score_ratio;
            let mut msg = inter_out.checker_message;

            if verdict == Verdict::AC
                && let Some(chk_cr) = checker_bin
            {
                let tout_bytes = fs::read(&tout_tmp).unwrap_or_default();
                write_atomic(&out_path, &tout_bytes)?;
                ans_paths[idx] = Some((out_path.clone(), xcpc_storage::content_hash(&tout_bytes)));
                let chk_res = run_checker_with_score(
                    &chk_cr.binary_path,
                    &mt.input_path,
                    &out_path,
                    &out_path,
                    cancel.as_ref(),
                )?;
                verdict = chk_res.verdict;
                ratio = ratio.min(chk_res.score_ratio);
                msg = chk_res.message;
            }
            let preview = read_bounded_output_preview(&tout_tmp);
            (
                verdict,
                ratio,
                msg,
                inter_out.cpu_time_ms,
                inter_out.wall_time_ms,
                inter_out.peak_memory_kib,
                false,
                inter_out.stderr,
                Some(inter_out.transcript),
                preview,
            )
        } else {
            let chk_cr = checker_bin.expect("non-interactive build requires checker");
            let (outcome, hit) = run_solution_cached_with_output(
                &cache,
                main_cr,
                &mt.input_path,
                &mt.input_hash,
                &out_path,
                runs,
                limits,
                cancel.as_ref(),
            )?;

            let mut verdict = outcome.verdict;
            let mut ratio = if verdict == Verdict::AC { 1.0 } else { 0.0 };
            let mut msg = String::new();

            if verdict == Verdict::AC {
                if let TestSource::Sample {
                    manual_ans_rel: Some(ref ans_rel),
                    ..
                } = mt.spec.source
                {
                    let manual_ans_path = prob_dir.join(ans_rel);
                    let r1 = run_checker_with_score(
                        &chk_cr.binary_path,
                        &mt.input_path,
                        &out_path,
                        &manual_ans_path,
                        cancel.as_ref(),
                    )?;
                    let r2 = if r1.verdict == Verdict::AC {
                        run_checker_with_score(
                            &chk_cr.binary_path,
                            &mt.input_path,
                            &manual_ans_path,
                            &out_path,
                            cancel.as_ref(),
                        )?
                    } else {
                        r1.clone()
                    };
                    if r1.verdict != Verdict::AC {
                        verdict = r1.verdict;
                        ratio = r1.score_ratio;
                        msg = format!("std vs manual {ans_rel}: {}", r1.message);
                    } else if r2.verdict != Verdict::AC {
                        verdict = r2.verdict;
                        ratio = r2.score_ratio;
                        msg = format!("manual {ans_rel} vs std: {}", r2.message);
                    } else {
                        ratio = r1.score_ratio.min(r2.score_ratio);
                        msg = r1.message;
                    }
                    let ans_bytes = fs::read(&manual_ans_path)
                        .map_err(|e| io_err(format!("read {}", manual_ans_path.display()), e))?;
                    ans_paths[idx] =
                        Some((manual_ans_path, xcpc_storage::content_hash(&ans_bytes)));
                } else {
                    let ans_bytes = fs::read(&out_path)
                        .map_err(|e| io_err(format!("read {}", out_path.display()), e))?;
                    ans_paths[idx] =
                        Some((out_path.clone(), xcpc_storage::content_hash(&ans_bytes)));

                    if mt.spec.write_back_sample
                        && !scope.is_frozen_contest
                        && !ws.is_read_only()
                        && !existing_sample_in_hashes.contains(&mt.input_hash)
                    {
                        let samples_dir = prob_dir.join("samples");
                        let stem = loop {
                            let candidate = format!("{next_sample_num:02}");
                            next_sample_num += 1;
                            if !samples_dir.join(format!("{candidate}.in")).exists()
                                && !samples_dir.join(format!("{candidate}.ans")).exists()
                                && !samples_dir.join(format!("{candidate}.out")).exists()
                            {
                                break candidate;
                            }
                        };
                        let in_bytes = fs::read(&mt.input_path)
                            .map_err(|e| io_err(format!("read {}", mt.input_path.display()), e))?;
                        let in_rel = format!("{}/samples/{stem}.in", problem.dir);
                        let ans_rel = format!("{}/samples/{stem}.ans", problem.dir);
                        ws.write(&in_rel, &in_bytes)?;
                        ws.write(&ans_rel, &ans_bytes)?;
                        existing_sample_in_hashes.insert(mt.input_hash.clone());
                        wrote_back_sample = true;
                    }
                }
            }
            let preview = read_bounded_output_preview(&out_path);
            (
                verdict,
                ratio,
                msg,
                outcome.cpu_time_ms,
                outcome.wall_time_ms,
                outcome.peak_memory_kib,
                hit,
                outcome.stderr,
                None,
                preview,
            )
        };

        if cell_verdict != Verdict::AC {
            main_all_ac = false;
        }
        let repro = (!cell_verdict.is_ok()).then(|| {
            format!(
                "xcpc package build {slug} --tests {} --solutions {}",
                mt.spec.index, main_sol.name
            )
        });
        if let Some(ref r) = repro {
            diagnostics.push(format!(
                "main solution `{}` got {} on test #{} ({}): {}",
                main_sol.name, cell_verdict, mt.spec.index, mt.spec.name, checker_msg
            ));
            repro_commands.push(r.clone());
        }

        let main_cell = MatrixCell {
            test_index: mt.spec.index,
            test_name: mt.spec.name.clone(),
            solution: main_sol.name.clone(),
            verdict: cell_verdict,
            cpu_time_ms,
            wall_time_ms,
            peak_memory_kib,
            cache_hit,
            checker_message: checker_msg,
            stderr,
            output_preview: main_output_preview,
            stale: false,
            repro_cmd: repro,
            score_ratio: Some(cell_ratio),
            transcript,
            is_anomalous: compute_cell_anomaly(
                cell_verdict,
                &main_sol,
                mt.spec.subtask.as_deref(),
                None,
            ),
        };

        let completed = done_runs.fetch_add(1, Ordering::Relaxed) + 1;
        emit(ProgressEvent::Running {
            solution: main_sol.name.clone(),
            test_name: mt.spec.name.clone(),
            verdict: cell_verdict,
            cpu_time_ms,
            completed,
            total: planned_runs,
            cell: include_main_in_report.then(|| Box::new(main_cell.clone())),
        });

        if include_main_in_report {
            matrix_cells.push(main_cell);
        }
    }

    check_cancel()?;

    // Phase 7: Run non-main selected solutions (serial by default unless `solution_jobs > 1`).
    let other_solutions: Vec<&DiscoveredSolution> = selected_solutions
        .iter()
        .filter(|s| s.name != main_sol.name)
        .collect();

    let mut run_tasks: Vec<(&DiscoveredSolution, usize)> = Vec::new();
    for sol in &other_solutions {
        for (idx, mt) in mat_tests.iter().enumerate() {
            if solution_applies_to_test(sol, &mt.spec) {
                run_tasks.push((sol, idx));
            }
        }
    }

    let exec_one = |(sol, idx): &(&DiscoveredSolution, usize)| -> Result<MatrixCell> {
        let mt = &mat_tests[*idx];
        let sol_cr = compiled
            .get(&format!("sol:{}", sol.name))
            .ok_or_else(|| JudgeError::Internal(format!("missing binary for {}", sol.name)))?;

        let (cached, cache_hit) = if let Some(inter_cr) = interactor_bin {
            let chk_hash = checker_bin.map(|c| c.binary_hash.as_str()).unwrap_or("");
            let ans_hash = ans_paths[*idx]
                .as_ref()
                .map(|(_, h)| h.as_str())
                .unwrap_or("");
            let cache_key = interactive_run_cache_key(
                &sol_cr.binary_hash,
                &inter_cr.binary_hash,
                &mt.input_hash,
                runs,
                limits,
                chk_hash,
                ans_hash,
            );
            if let Some(hit) = cache.get_run_json::<CachedSolutionRun>(&cache_key) {
                (hit, true)
            } else {
                let tout_tmp = tempfile::NamedTempFile::new()
                    .map_err(|e| io_err("create temp interactor tout", e))?
                    .into_temp_path();
                let inter_out = run_multi_run_interactive(
                    &inter_cr.binary_path,
                    &sol_cr.binary_path,
                    &mt.input_path,
                    &tout_tmp,
                    runs,
                    limits,
                    cancel.as_ref(),
                )?;
                let mut final_verdict = inter_out.verdict;
                let mut score_ratio = inter_out.score_ratio;
                let mut checker_msg = inter_out.checker_message;

                if final_verdict == Verdict::AC
                    && let Some(chk_cr) = checker_bin
                {
                    let fallback_ans;
                    let ans_p = if let Some((ref p, _)) = ans_paths[*idx] {
                        p.as_path()
                    } else {
                        fallback_ans = tempfile::NamedTempFile::new()
                            .map_err(|e| io_err("create empty ans file", e))?
                            .into_temp_path();
                        fallback_ans.as_ref()
                    };
                    let chk_res = run_checker_with_score(
                        &chk_cr.binary_path,
                        &mt.input_path,
                        &tout_tmp,
                        ans_p,
                        cancel.as_ref(),
                    )?;
                    final_verdict = chk_res.verdict;
                    score_ratio = score_ratio.min(chk_res.score_ratio);
                    checker_msg = chk_res.message;
                }
                let output_preview = read_bounded_output_preview(&tout_tmp);
                let entry = CachedSolutionRun {
                    verdict: final_verdict,
                    score_ratio: Some(score_ratio),
                    cpu_time_ms: inter_out.cpu_time_ms,
                    wall_time_ms: inter_out.wall_time_ms,
                    peak_memory_kib: inter_out.peak_memory_kib,
                    checker_message: checker_msg,
                    stderr: inter_out.stderr,
                    output_preview,
                    transcript: Some(inter_out.transcript),
                };
                let _ = cache.put_run_json(&cache_key, &entry);
                (entry, false)
            }
        } else {
            let chk_cr = checker_bin.expect("non-interactive build requires checker");
            let Some((ref ans_path, ref ans_hash)) = ans_paths[*idx] else {
                let je_cell = MatrixCell {
                    test_index: mt.spec.index,
                    test_name: mt.spec.name.clone(),
                    solution: sol.name.clone(),
                    verdict: Verdict::JE,
                    cpu_time_ms: 0,
                    wall_time_ms: 0,
                    peak_memory_kib: 0,
                    cache_hit: false,
                    checker_message: "reference answer unavailable (main solution failed)"
                        .to_owned(),
                    stderr: String::new(),
                    output_preview: None,
                    stale: false,
                    repro_cmd: Some(format!(
                        "xcpc package build {slug} --tests {} --solutions {}",
                        mt.spec.index, sol.name
                    )),
                    score_ratio: Some(0.0),
                    transcript: None,
                    is_anomalous: compute_cell_anomaly(
                        Verdict::JE,
                        sol,
                        mt.spec.subtask.as_deref(),
                        None,
                    ),
                };
                let completed = done_runs.fetch_add(1, Ordering::Relaxed) + 1;
                emit(ProgressEvent::Running {
                    solution: sol.name.clone(),
                    test_name: mt.spec.name.clone(),
                    verdict: Verdict::JE,
                    cpu_time_ms: 0,
                    completed,
                    total: planned_runs,
                    cell: Some(Box::new(je_cell.clone())),
                });
                return Ok(je_cell);
            };

            let cache_key = run_cache_key(
                &sol_cr.binary_hash,
                &mt.input_hash,
                runs,
                limits,
                &chk_cr.binary_hash,
                ans_hash,
            );

            if let Some(hit) = cache.get_run_json::<CachedSolutionRun>(&cache_key) {
                (hit, true)
            } else {
                let tmp_out = tempfile::NamedTempFile::new()
                    .map_err(|e| io_err("create temp solution output", e))?
                    .into_temp_path();
                let outcome = run_multi_run_process(
                    &sol_cr.binary_path,
                    &mt.input_path,
                    &tmp_out,
                    runs,
                    limits,
                    cancel.as_ref(),
                )?;
                let (final_verdict, score_ratio, checker_msg) = if outcome.verdict == Verdict::AC {
                    let chk_res = run_checker_with_score(
                        &chk_cr.binary_path,
                        &mt.input_path,
                        &tmp_out,
                        ans_path,
                        cancel.as_ref(),
                    )?;
                    (chk_res.verdict, chk_res.score_ratio, chk_res.message)
                } else {
                    (outcome.verdict, 0.0, String::new())
                };
                let output_preview = read_bounded_output_preview(&tmp_out);
                let entry = CachedSolutionRun {
                    verdict: final_verdict,
                    score_ratio: Some(score_ratio),
                    cpu_time_ms: outcome.cpu_time_ms,
                    wall_time_ms: outcome.wall_time_ms,
                    peak_memory_kib: outcome.peak_memory_kib,
                    checker_message: checker_msg,
                    stderr: outcome.stderr,
                    output_preview,
                    transcript: None,
                };
                let _ = cache.put_run_json(&cache_key, &entry);
                (entry, false)
            }
        };

        let cell = MatrixCell {
            test_index: mt.spec.index,
            test_name: mt.spec.name.clone(),
            solution: sol.name.clone(),
            verdict: cached.verdict,
            cpu_time_ms: cached.cpu_time_ms,
            wall_time_ms: cached.wall_time_ms,
            peak_memory_kib: cached.peak_memory_kib,
            cache_hit,
            checker_message: cached.checker_message,
            stderr: cached.stderr,
            output_preview: cached.output_preview,
            stale: false,
            repro_cmd: None,
            score_ratio: cached.score_ratio,
            transcript: cached.transcript,
            is_anomalous: compute_cell_anomaly(
                cached.verdict,
                sol,
                mt.spec.subtask.as_deref(),
                None,
            ),
        };

        let completed = done_runs.fetch_add(1, Ordering::Relaxed) + 1;
        emit(ProgressEvent::Running {
            solution: sol.name.clone(),
            test_name: mt.spec.name.clone(),
            verdict: cell.verdict,
            cpu_time_ms: cell.cpu_time_ms,
            completed,
            total: planned_runs,
            cell: Some(Box::new(cell.clone())),
        });

        Ok(cell)
    };

    let other_cells: Vec<Result<MatrixCell>> = if sol_jobs == 1 {
        run_tasks
            .iter()
            .map(|task| {
                check_cancel()?;
                exec_one(task)
            })
            .collect()
    } else {
        let sol_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(sol_jobs)
            .build()
            .map_err(|e| JudgeError::Internal(format!("create solution thread pool: {e}")))?;
        sol_pool.install(|| run_tasks.par_iter().map(exec_one).collect())
    };

    for cell_res in other_cells {
        matrix_cells.push(cell_res?);
    }

    // Aggregate per-solution summaries.
    // Fix A-8: exclude tests where `validator_ok == Some(false)` from counting as a valid
    // trigger of `expect` for non-main solutions (so a wrong solution failing ONLY on an
    // invalid sample is NOT falsely reported as `matched = true`).
    let invalid_test_indices: HashSet<usize> = test_summaries
        .iter()
        .filter(|t| t.validator_ok == Some(false))
        .map(|t| t.index)
        .collect();
    let test_subtask_by_index: HashMap<usize, Option<String>> = test_summaries
        .iter()
        .map(|t| (t.index, t.subtask.clone()))
        .collect();

    let mut solution_summaries = Vec::new();
    let mut all_solutions_matched = true;

    for sol in &selected_solutions {
        let cells: Vec<&MatrixCell> = matrix_cells
            .iter()
            .filter(|c| c.solution == sol.name)
            .collect();
        let total_tests = cells.len();
        let passed_tests = cells.iter().filter(|c| c.verdict == Verdict::AC).count();
        let max_time_ms = cells.iter().map(|c| c.cpu_time_ms).max().unwrap_or(0);
        let max_memory_kib = cells.iter().map(|c| c.peak_memory_kib).max().unwrap_or(0);

        let eval_cells: Vec<&MatrixCell> = if sol.is_main {
            cells.clone()
        } else {
            cells
                .iter()
                .copied()
                .filter(|c| !invalid_test_indices.contains(&c.test_index))
                .collect()
        };

        let (actual_verdict, expect_matched) =
            if !sol.is_main && eval_cells.is_empty() && !cells.is_empty() {
                // All tests this solution ran on failed validator: cannot legitimately satisfy `expect`.
                let v = cells
                    .iter()
                    .find(|c| c.verdict != Verdict::AC)
                    .map(|c| c.verdict)
                    .unwrap_or(Verdict::AC);
                (v, false)
            } else {
                let v = eval_cells
                    .iter()
                    .find(|c| c.verdict != Verdict::AC)
                    .map(|c| c.verdict)
                    .unwrap_or(Verdict::AC);
                let ok = if sol.is_main {
                    v == Verdict::AC
                } else if let Some(ref exp) = sol.explicit_expect {
                    exp.matches(v.as_str())
                } else if sol.score.is_some() || !sol.subtasks.is_empty() {
                    true
                } else {
                    sol.expect.matches(v.as_str())
                };
                (v, ok)
            };

        let (total_score, max_score, subtask_scores, subtask_ok, subtask_reasons) = if has_subtasks
        {
            let by_test: HashMap<usize, &MatrixCell> =
                cells.iter().map(|c| (c.test_index, *c)).collect();
            let eval =
                evaluate_solution_subtasks(&subtask_val, sol, &by_test, &invalid_test_indices);
            (
                Some(eval.total_score),
                Some(eval.max_score),
                eval.subtask_scores,
                eval.assertions_matched,
                eval.failure_reasons,
            )
        } else {
            (None, None, Vec::new(), true, Vec::new())
        };

        let matched = expect_matched && subtask_ok;

        if !matched {
            all_solutions_matched = false;
            let first_bad_test = cells
                .iter()
                .find(|c| c.verdict != Verdict::AC)
                .map(|c| c.test_index)
                .or_else(|| cells.first().map(|c| c.test_index));
            let cmd = match first_bad_test {
                Some(ti) => {
                    format!(
                        "xcpc package build {slug} --tests {ti} --solutions {}",
                        sol.name
                    )
                }
                None => format!("xcpc package build {slug} --solutions {}", sol.name),
            };
            if !expect_matched {
                diagnostics.push(format!(
                    "solution `{}` expected {:?}, got {}",
                    sol.name,
                    sol.expect.normalized(),
                    actual_verdict
                ));
            }
            for reason in subtask_reasons {
                diagnostics.push(format!("solution `{}`: {reason}", sol.name));
            }
            repro_commands.push(cmd.clone());
            // Attach repro_cmd to the offending cell(s).
            for c in matrix_cells.iter_mut().filter(|c| c.solution == sol.name) {
                if c.repro_cmd.is_none() && Some(c.test_index) == first_bad_test {
                    c.repro_cmd = Some(cmd.clone());
                }
            }
        }
        // Refresh per-cell anomaly flags now that whole-solution `matched` status is known.
        for c in matrix_cells.iter_mut().filter(|c| c.solution == sol.name) {
            let sub = test_subtask_by_index
                .get(&c.test_index)
                .and_then(|s| s.as_deref());
            c.is_anomalous = compute_cell_anomaly(c.verdict, sol, sub, Some(matched));
        }

        solution_summaries.push(SolutionSummary {
            name: sol.name.clone(),
            is_main: sol.is_main,
            expected: sol.expect.normalized(),
            actual_verdict,
            matched,
            max_time_ms,
            max_memory_kib,
            passed_tests,
            total_tests,
            tags: sol.tags.clone(),
            total_score,
            max_score,
            subtask_scores,
        });
    }

    let anomalous_test_indices: HashSet<usize> = matrix_cells
        .iter()
        .filter(|c| c.is_anomalous)
        .map(|c| c.test_index)
        .collect();
    for ts in &mut test_summaries {
        ts.is_anomalous =
            ts.validator_ok == Some(false) || anomalous_test_indices.contains(&ts.index);
    }

    // Compute safety margins.
    let safety_margin =
        compute_safety_margin(&mat_tests, &solution_summaries, &main_sol.name, limits);

    // Phase 8: Evaluate two-tier gates (`Debug` vs `Verify`).
    let mut gates = Vec::new();
    let mut next_steps = Vec::new();

    // 1. Compile gate (already passed if we got here).
    gates.push(GateResult {
        id: "compile".to_owned(),
        title: "编译通过".to_owned(),
        status: GateStatus::Pass,
        message: format!("{} 个目标全部编译通过", compiled.len()),
        file: None,
    });

    // 1b. Optional sample grader compile gate (hard error blocking `verified`).
    if let Some(sg_res) = sample_grader_compile_result {
        let sg_rel = sample_grader_rel
            .clone()
            .unwrap_or_else(|| "grader/sample_grader.cpp".to_owned());
        match sg_res {
            Ok(_) => {
                gates.push(GateResult {
                    id: "sample_grader_compile".to_owned(),
                    title: "样例交互库编译".to_owned(),
                    status: GateStatus::Pass,
                    message: format!("{} 与标程 {} 联合编译通过", sg_rel, main_sol.name),
                    file: Some(sg_rel),
                });
            }
            Err(fail) => {
                let jump_file = fail
                    .diagnostics
                    .iter()
                    .find_map(|d| d.file.clone())
                    .unwrap_or_else(|| sg_rel.clone());
                let first_msg = fail
                    .diagnostics
                    .iter()
                    .find(|d| d.severity == "error" || d.severity == "fatal error")
                    .map(|d| d.message.clone())
                    .or_else(|| {
                        fail.stderr
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .map(|l| l.trim().to_owned())
                    })
                    .unwrap_or_else(|| "联合编译失败".to_owned());
                diagnostics.push(format!(
                    "sample_grader compile error ({jump_file}): {first_msg}"
                ));
                compile_failures.push(fail);
                gates.push(GateResult {
                    id: "sample_grader_compile".to_owned(),
                    title: "样例交互库编译".to_owned(),
                    status: GateStatus::Fail,
                    message: format!(
                        "样例交互库 {} 与标程 {} 联合编译失败：{}",
                        sg_rel, main_sol.name, first_msg
                    ),
                    file: Some(jump_file),
                });
                next_steps.push(format!(
                    "同步更新 {sg_rel} 以匹配头文件与标程接口，确保下发给选手的样例交互库可正常编译。"
                ));
            }
        }
    }

    // 2. Validator exists + self-tests.
    let val_valid_tests: Vec<&SelfTestResult> = self_tests
        .iter()
        .filter(|r| r.kind == "validator_valid")
        .collect();
    let val_invalid_tests: Vec<&SelfTestResult> = self_tests
        .iter()
        .filter(|r| r.kind == "validator_invalid")
        .collect();
    let val_self_all_pass =
        val_valid_tests.iter().all(|r| r.passed) && val_invalid_tests.iter().all(|r| r.passed);

    if validator_src.is_none() {
        let status = if opts.mode == BuildMode::Verify {
            GateStatus::Fail
        } else {
            GateStatus::Warn
        };
        gates.push(GateResult {
            id: "validator".to_owned(),
            title: "校验器与自测".to_owned(),
            status,
            message: "缺少 validator.cpp".to_owned(),
            file: None,
        });
        next_steps.push(
            "编写 validator.cpp 并添加 tests/validator/{valid,invalid}/ 自测用例。".to_owned(),
        );
    } else if !val_self_all_pass {
        gates.push(GateResult {
            id: "validator".to_owned(),
            title: "校验器与自测".to_owned(),
            status: GateStatus::Fail,
            message: "部分 validator 自测用例未通过".to_owned(),
            file: None,
        });
        next_steps.push("修复失败的 validator 或 tests/validator/ 自测用例。".to_owned());
    } else if val_valid_tests.is_empty() || val_invalid_tests.is_empty() {
        let status = if opts.mode == BuildMode::Verify {
            GateStatus::Fail
        } else {
            GateStatus::Warn
        };
        gates.push(GateResult {
            id: "validator".to_owned(),
            title: "校验器与自测".to_owned(),
            status,
            message: "校验器缺少自测用例（需要至少 1 组有效和 1 组无效用例）".to_owned(),
            file: None,
        });
        next_steps
            .push("在 tests/validator/valid/ 与 invalid/ 各添加至少 1 组自测用例。".to_owned());
    } else {
        gates.push(GateResult {
            id: "validator".to_owned(),
            title: "校验器与自测".to_owned(),
            status: GateStatus::Pass,
            message: format!(
                "已通过 {} 组有效和 {} 组无效自测用例",
                val_valid_tests.len(),
                val_invalid_tests.len()
            ),
            file: None,
        });
    }

    // 3. Custom checker self-tests (when using custom checker.cpp).
    if use_checker && checker_spec.is_custom() {
        let chk_ok: Vec<&SelfTestResult> = self_tests
            .iter()
            .filter(|r| r.kind == "checker_ok")
            .collect();
        let chk_wa: Vec<&SelfTestResult> = self_tests
            .iter()
            .filter(|r| r.kind == "checker_wa")
            .collect();
        let chk_pe: Vec<&SelfTestResult> = self_tests
            .iter()
            .filter(|r| r.kind == "checker_pe")
            .collect();
        let chk_all_pass = chk_ok.iter().all(|r| r.passed)
            && chk_wa.iter().all(|r| r.passed)
            && chk_pe.iter().all(|r| r.passed);
        if !chk_all_pass {
            gates.push(GateResult {
                id: "checker_self_tests".to_owned(),
                title: "评测器自测".to_owned(),
                status: GateStatus::Fail,
                message: "部分自定义 checker 自测未通过".to_owned(),
                file: None,
            });
            next_steps.push("修复自定义 checker.cpp 或 tests/checker/ 自测用例。".to_owned());
        } else if chk_ok.is_empty() || chk_wa.is_empty() {
            let status = if opts.mode == BuildMode::Verify {
                GateStatus::Fail
            } else {
                GateStatus::Warn
            };
            gates.push(GateResult {
                id: "checker_self_tests".to_owned(),
                title: "评测器自测".to_owned(),
                status,
                message: "自定义评测器缺少自测用例（需要至少 1 组通过和 1 组不通过用例）"
                    .to_owned(),
                file: None,
            });
            next_steps.push("在 tests/checker/ 添加至少 1 组 ok-* 与 1 组 wa-* 自测。".to_owned());
        } else {
            gates.push(GateResult {
                id: "checker_self_tests".to_owned(),
                title: "评测器自测".to_owned(),
                status: GateStatus::Pass,
                message: format!(
                    "已通过 {} 组通过和 {} 组不通过自测用例",
                    chk_ok.len(),
                    chk_wa.len()
                ),
                file: None,
            });
        }
    } else if !use_checker {
        gates.push(GateResult {
            id: "checker_self_tests".to_owned(),
            title: "交互器判定".to_owned(),
            status: GateStatus::Skip,
            message: "交互题由 interactor.cpp 直接判定（通过标程与错解验证）".to_owned(),
            file: None,
        });
    } else {
        gates.push(GateResult {
            id: "checker_self_tests".to_owned(),
            title: "内置评测器".to_owned(),
            status: GateStatus::Skip,
            message: format!("使用内置标准校验器 {}", checker_spec.display_name()),
            file: None,
        });
    }

    // 3b. OI Subtasks structural gate (when `[[subtask]]` is declared or any test specifies `subtask`).
    if has_subtasks || !subtask_val.errors.is_empty() {
        if !subtask_val.errors.is_empty() {
            for err in &subtask_val.errors {
                diagnostics.push(format!("subtask config error: {err}"));
            }
            gates.push(GateResult {
                id: "subtasks".to_owned(),
                title: "子任务配置".to_owned(),
                status: GateStatus::Fail,
                message: subtask_val.errors.join("；"),
                file: None,
            });
            next_steps.push(
                "修复 [[subtask]] 配置（检查依赖环、未知 ID、空子任务与未归属测试点）。".to_owned(),
            );
        } else if !subtask_val.warnings.is_empty() {
            gates.push(GateResult {
                id: "subtasks".to_owned(),
                title: "子任务配置".to_owned(),
                status: GateStatus::Warn,
                message: subtask_val.warnings.join("；"),
                file: None,
            });
        } else {
            gates.push(GateResult {
                id: "subtasks".to_owned(),
                title: "子任务配置".to_owned(),
                status: GateStatus::Pass,
                message: format!(
                    "{} 个子任务配置有效（总分 {}）",
                    subtask_val.summaries.len(),
                    subtask_val.total_score
                ),
                file: None,
            });
        }
    }

    // 4. Dirty inputs check (warning).
    if dirty_inputs.is_empty() {
        gates.push(GateResult {
            id: "dirty_inputs".to_owned(),
            title: "手写数据格式".to_owned(),
            status: GateStatus::Pass,
            message: "未发现 CRLF、BOM 或缺少末尾换行".to_owned(),
            file: None,
        });
    } else {
        gates.push(GateResult {
            id: "dirty_inputs".to_owned(),
            title: "手写数据格式".to_owned(),
            status: GateStatus::Warn,
            message: format!(
                "{} 个手写输入文件存在格式问题（CRLF、BOM 或缺少末尾换行）",
                dirty_inputs.len()
            ),
            file: None,
        });
        next_steps.push("清理手写数据文件中的 CRLF、UTF-8 BOM 或补全末尾换行符。".to_owned());
    }

    // 5. All tests pass validator.
    if validator_src.is_some() {
        gates.push(GateResult {
            id: "validator_tests".to_owned(),
            title: "测试数据格式".to_owned(),
            status: if all_validator_ok {
                GateStatus::Pass
            } else {
                GateStatus::Fail
            },
            message: if all_validator_ok {
                format!("{} 组测试数据全部通过 validator", mat_tests.len())
            } else {
                "存在未通过 validator 的测试数据".to_owned()
            },
            file: None,
        });
    }

    // 6. All solutions match expect.
    gates.push(GateResult {
        id: "solutions_expect".to_owned(),
        title: "解法结果符合预期".to_owned(),
        status: if all_solutions_matched {
            GateStatus::Pass
        } else {
            GateStatus::Fail
        },
        message: if all_solutions_matched {
            format!("{} 个解法全部符合 expect", solution_summaries.len())
        } else {
            "存在判定与 expect 不符的解法".to_owned()
        },
        file: None,
    });

    // 7. Std slowest time <= 50% of time limit.
    let std_within_margin = safety_margin.std_time_ratio <= 0.50;
    let margin_pct = (safety_margin.std_time_ratio * 100.0).round();
    gates.push(GateResult {
        id: "std_time_margin".to_owned(),
        title: "标程用时不超过时限一半".to_owned(),
        status: if std_within_margin {
            GateStatus::Pass
        } else if opts.mode == BuildMode::Verify {
            GateStatus::Fail
        } else {
            GateStatus::Warn
        },
        message: format!(
            "标程最慢 {}ms / {}ms（{margin_pct:.0}%）",
            safety_margin.std_max_time_ms, safety_margin.time_limit_ms
        ),
        file: None,
    });
    if !std_within_margin {
        next_steps.push("优化标程或评估时限设置，使标程最慢耗时不超过时限的 50%。".to_owned());
    }

    // 8. Cross-check & wrong solutions warning (prominent warning, never hard fail).
    let has_other_ac = all_solutions.iter().any(|s| {
        !s.is_main && s.score.is_none() && s.subtasks.is_empty() && s.expect.matches("AC")
    });
    let has_wrong_sol = all_solutions.iter().any(|s| {
        !s.is_main
            && (!s.expect.matches("AC")
                || s.score.is_some()
                || s.subtasks.values().any(|e| !e.matches("AC")))
    });
    if !has_other_ac || !has_wrong_sol {
        let mut missing = Vec::new();
        if !has_other_ac {
            missing.push("独立参考解（交叉验证）");
        }
        if !has_wrong_sol {
            missing.push("错解（如 WA/TLE 用来检验数据强度）");
        }
        gates.push(GateResult {
            id: "solution_diversity".to_owned(),
            title: "参考解与错解".to_owned(),
            status: GateStatus::Warn,
            message: format!("建议补充：{}", missing.join("、")),
            file: None,
        });
    } else {
        gates.push(GateResult {
            id: "solution_diversity".to_owned(),
            title: "参考解与错解".to_owned(),
            status: GateStatus::Pass,
            message: "已包含独立参考解与错解".to_owned(),
            file: None,
        });
    }

    let ok = !gates.iter().any(|g| g.status == GateStatus::Fail);
    let verified = opts.mode == BuildMode::Verify && !is_subset && ok;

    if opts.mode == BuildMode::Debug && ok && !is_subset {
        let contest_flag = opts
            .contest
            .as_deref()
            .map(|cid| format!(" --contest {cid}"))
            .unwrap_or_default();
        next_steps.push(format!(
            "运行 `xcpc package build {slug} --strict{contest_flag}` 完成严格验收。"
        ));
    }

    // Deduplicate repro_commands preserving order.
    let mut seen_repro = HashSet::new();
    repro_commands.retain(|c| seen_repro.insert(c.clone()));

    // If `sample = true` wrote new files into `samples/`, recompute `package_hash` so the
    // persisted report matches the post-writeback package contents on disk.
    if wrote_back_sample {
        package_hash = compute_package_hash_for_scope(
            ws,
            slug,
            opts.contest.as_deref(),
            &scope,
            Some(&compiler),
        )?;
    }

    // Atomically publish staged `.in` / `.ans` outputs to `build/problems/<slug>/tests/`
    // only on full builds where all selected tests succeeded (and all gates passed in Verify).
    // Subset debug runs and failed builds leave any existing `tests/` directory untouched.
    let should_publish_tests =
        !is_subset && all_validator_ok && main_all_ac && (opts.mode == BuildMode::Debug || ok);
    let test_outputs: Vec<TestOutputEntry> = if should_publish_tests {
        let manifest = collect_test_outputs_manifest(staging_dir.path())?;
        let staging_path = staging_dir.keep();
        if let Err(e) = swap_dir_atomic(&staging_path, &build_tests_dir) {
            let _ = fs::remove_dir_all(&staging_path);
            return Err(e);
        }
        manifest
    } else {
        Vec::new()
    };

    // P0-2: During subset runs, preserve untouched `(test_index, solution)` cells from the
    // previous report with `stale = true` so subset runs never wipe out the matrix overview.
    if is_subset && let Some(prev) = load_latest_report_in_dir(&scope.build_dir) {
        let fresh_keys: HashSet<(usize, String)> = matrix_cells
            .iter()
            .map(|c| (c.test_index, c.solution.clone()))
            .collect();
        for mut old_cell in prev.matrix {
            if !fresh_keys.contains(&(old_cell.test_index, old_cell.solution.clone())) {
                old_cell.stale = true;
                matrix_cells.push(old_cell);
            }
        }
        matrix_cells.sort_by(|a, b| {
            a.test_index
                .cmp(&b.test_index)
                .then_with(|| a.solution.cmp(&b.solution))
        });
    }

    let report = BuildReport {
        problem_id: slug.to_owned(),
        package_hash,
        mode: opts.mode,
        verified,
        ok,
        subset: is_subset,
        built_at_epoch_secs: now_epoch_secs(),
        compiler: Some(compiler),
        checker: checker_display,
        interactive: is_interactive,
        grader: grader_rel,
        sample_grader: sample_grader_rel,
        grader_headers,
        runs,
        subtasks: subtask_val.summaries,
        total_score: has_subtasks.then_some(subtask_val.total_score),
        compile_failures,
        dirty_inputs,
        self_tests,
        tests: test_summaries,
        test_outputs,
        compiled_deps,
        solutions: solution_summaries,
        matrix: matrix_cells,
        gates,
        safety_margin,
        diagnostics,
        repro_commands,
        next_steps,
    };

    persist_report(&scope.build_dir, None, &report)?;
    emit(ProgressEvent::Finished { ok, verified });
    Ok(report)
}

fn collect_compiled_deps<'a>(
    targets: impl IntoIterator<Item = Option<&'a [CompiledDepEntry]>>,
) -> Option<Vec<CompiledDepEntry>> {
    let mut by_path: BTreeMap<String, String> = BTreeMap::new();
    for deps in targets {
        let deps = deps?;
        for dep in deps {
            if let Some(prev) = by_path.insert(dep.path.clone(), dep.sha256.clone())
                && prev != dep.sha256
            {
                return None;
            }
        }
    }
    Some(
        by_path
            .into_iter()
            .map(|(path, sha256)| CompiledDepEntry { path, sha256 })
            .collect(),
    )
}

static SWAP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn acquire_problem_build_lock(lock_path: &Path) -> Result<fs::File> {
    let file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(lock_path)
        .map_err(|e| io_err(format!("open build lock {}", lock_path.display()), e))?;
    file.lock()
        .map_err(|e| io_err(format!("lock build lock {}", lock_path.display()), e))?;
    Ok(file)
}

/// Atomically replaces `target` directory with `staging` directory (both on the same filesystem).
/// Moves any existing `target` aside first (required on Windows and for non-empty dirs on Unix),
/// then moves `staging` into `target` and removes the old backup.
fn swap_dir_atomic(staging: &Path, target: &Path) -> Result<()> {
    if !target.exists() {
        return fs::rename(staging, target).map_err(|e| {
            io_err(
                format!("move staging {} to {}", staging.display(), target.display()),
                e,
            )
        });
    }

    let parent = target.parent().ok_or_else(|| {
        JudgeError::Internal(format!(
            "target tests dir has no parent: {}",
            target.display()
        ))
    })?;
    let seq = SWAP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let backup = parent.join(format!(".tests-old-{}-{seq}", std::process::id()));
    fs::rename(target, &backup).map_err(|e| {
        io_err(
            format!(
                "move old tests {} aside to {}",
                target.display(),
                backup.display()
            ),
            e,
        )
    })?;

    if let Err(e) = fs::rename(staging, target) {
        let _ = fs::rename(&backup, target);
        return Err(io_err(
            format!("move staging {} to {}", staging.display(), target.display()),
            e,
        ));
    }

    let _ = fs::remove_dir_all(&backup);
    Ok(())
}

fn persist_report(build_dir: &Path, limits_key: Option<&str>, report: &BuildReport) -> Result<()> {
    let json = serde_json::to_vec_pretty(report)
        .map_err(|e| JudgeError::Internal(format!("serialize build report: {e}")))?;
    write_atomic(&build_dir.join("report.json"), &json)?;

    // Preserve verified state separately so Debug / subset runs NEVER overwrite it.
    let verified_path = verified_report_path_in_dir(build_dir, limits_key);
    if report.verified {
        write_atomic(&verified_path, &json)?;
    } else if report.mode == BuildMode::Verify && !report.subset && verified_path.is_file() {
        // If a strict Verify run failed for the exact same package hash, invalidate the old
        // verified marker for that hash.
        if let Ok(bytes) = fs::read(&verified_path)
            && let Ok(prev) = serde_json::from_slice::<BuildReport>(&bytes)
            && prev.package_hash == report.package_hash
        {
            let _ = fs::remove_file(&verified_path);
        }
    }
    Ok(())
}

struct MaterializedTest {
    spec: ExpandedTest,
    input_path: PathBuf,
    input_hash: String,
    size_bytes: u64,
}

fn materialize_test(
    prob_dir: &Path,
    build_tests_dir: &Path,
    spec: &ExpandedTest,
    compiled: &HashMap<String, CompileResult>,
    cache: &JudgeCache,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<MaterializedTest> {
    let dest = build_tests_dir.join(format!("{:03}.in", spec.index));
    let bytes = match &spec.source {
        TestSource::Sample { input_rel, .. } => {
            let src = prob_dir.join(input_rel);
            fs::read(&src).map_err(|e| io_err(format!("read {}", src.display()), e))?
        }
        TestSource::File { file_rel } => {
            let src = prob_dir.join(file_rel);
            fs::read(&src).map_err(|e| io_err(format!("read {}", src.display()), e))?
        }
        TestSource::Generated {
            gen_name,
            args,
            args_raw,
        } => {
            let gen_cr = compiled
                .get(&format!("gen:{gen_name}"))
                .ok_or_else(|| JudgeError::GeneratorNotFound(gen_name.clone()))?;
            let gen_key = gen_cache_key(&gen_cr.binary_hash, args_raw);
            let cached_path = cache.gen_input_path(&gen_key);
            if cached_path.is_file() {
                fs::read(&cached_path)
                    .map_err(|e| io_err(format!("read cache {}", cached_path.display()), e))?
            } else {
                let tmp = tempfile::NamedTempFile::new()
                    .map_err(|e| io_err("create temp gen output", e))?
                    .into_temp_path();
                let outcome = run_process(
                    &gen_cr.binary_path,
                    args,
                    None,
                    Some(&tmp),
                    RunLimits::tool_defaults(),
                    cancel,
                )?;
                if outcome.verdict != Verdict::AC {
                    return Err(JudgeError::Internal(format!(
                        "generator `{gen_name}` failed on `{args_raw}` ({}): {}",
                        outcome.verdict,
                        outcome.stderr.trim()
                    )));
                }
                let data = fs::read(&tmp).map_err(|e| io_err("read generated input", e))?;
                let _ = cache.put_gen_input(&gen_key, &data);
                data
            }
        }
    };

    write_atomic(&dest, &bytes)?;
    let input_hash = xcpc_storage::content_hash(&bytes);
    let size_bytes = bytes.len() as u64;
    Ok(MaterializedTest {
        spec: spec.clone(),
        input_path: dest,
        input_hash,
        size_bytes,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_solution_cached_with_output(
    cache: &JudgeCache,
    sol_cr: &CompileResult,
    input_path: &Path,
    input_hash: &str,
    dest_out_path: &Path,
    runs: u32,
    limits: RunLimits,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<(RunOutcome, bool)> {
    let key = std_cache_key(&sol_cr.binary_hash, input_hash, runs, limits);
    let out_cache = cache.root().join("run").join(format!("{key}.out"));
    if let Some(outcome) = cache.get_run_json::<RunOutcome>(&key)
        && out_cache.is_file()
    {
        let bytes = fs::read(&out_cache)
            .map_err(|e| io_err(format!("read cached std output {}", out_cache.display()), e))?;
        write_atomic(dest_out_path, &bytes)?;
        return Ok((outcome, true));
    }

    let tmp = tempfile::NamedTempFile::new()
        .map_err(|e| io_err("create temp std output", e))?
        .into_temp_path();
    let outcome =
        run_multi_run_process(&sol_cr.binary_path, input_path, &tmp, runs, limits, cancel)?;
    let bytes = fs::read(&tmp).map_err(|e| io_err("read std output", e))?;
    write_atomic(dest_out_path, &bytes)?;
    let _ = write_atomic(&out_cache, &bytes);
    let _ = cache.put_run_json(&key, &outcome);
    Ok((outcome, false))
}

fn run_self_tests(
    pool: &rayon::ThreadPool,
    prob_dir: &Path,
    validator_bin: Option<&Path>,
    checker_spec: &CheckerSpec,
    checker_bin: Option<&Path>,
    cancel: Option<&Arc<AtomicBool>>,
    emit: &(impl Fn(ProgressEvent) + Sync),
) -> Result<Vec<SelfTestResult>> {
    enum Task {
        ValValid {
            name: String,
            path: PathBuf,
            group: Option<String>,
        },
        ValInvalid {
            name: String,
            path: PathBuf,
            group: Option<String>,
        },
        ChkCase {
            kind: String,
            name: String,
            expected: Verdict,
            dir: PathBuf,
        },
    }

    let mut tasks = Vec::new();

    if validator_bin.is_some() {
        for (sub, is_valid) in [("valid", true), ("invalid", false)] {
            let dir = prob_dir.join("tests").join("validator").join(sub);
            if dir.is_dir() {
                let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .collect();
                entries.sort();
                for p in entries {
                    if p.is_file()
                        && p.extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|e| e == "in")
                    {
                        let name = p
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("case")
                            .to_owned();
                        if is_valid {
                            tasks.push(Task::ValValid {
                                name,
                                path: p,
                                group: None,
                            });
                        } else {
                            tasks.push(Task::ValInvalid {
                                name,
                                path: p,
                                group: None,
                            });
                        }
                    } else if p.is_dir() {
                        // Optional grouped self-tests: `tests/validator/{valid,invalid}/<subtask_id>/*.in`
                        let Some(group_id) =
                            p.file_name().and_then(|s| s.to_str()).map(str::to_owned)
                        else {
                            continue;
                        };
                        let mut sub_files: Vec<PathBuf> = fs::read_dir(&p)
                            .into_iter()
                            .flatten()
                            .flatten()
                            .map(|e| e.path())
                            .filter(|sp| {
                                sp.is_file()
                                    && sp
                                        .extension()
                                        .and_then(|s| s.to_str())
                                        .is_some_and(|e| e == "in")
                            })
                            .collect();
                        sub_files.sort();
                        for sp in sub_files {
                            let fname = sp.file_name().and_then(|s| s.to_str()).unwrap_or("case");
                            let name = format!("{group_id}/{fname}");
                            if is_valid {
                                tasks.push(Task::ValValid {
                                    name,
                                    path: sp,
                                    group: Some(group_id.clone()),
                                });
                            } else {
                                tasks.push(Task::ValInvalid {
                                    name,
                                    path: sp,
                                    group: Some(group_id.clone()),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    if checker_bin.is_some() && checker_spec.is_custom() {
        let chk_dir = prob_dir.join("tests").join("checker");
        if chk_dir.is_dir() {
            let mut dirs: Vec<PathBuf> = fs::read_dir(&chk_dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for d in dirs {
                let name = d
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_owned();
                let (kind, expected) = if name.starts_with("ok-") {
                    ("checker_ok", Verdict::AC)
                } else if name.starts_with("wa-") {
                    ("checker_wa", Verdict::WA)
                } else if name.starts_with("pe-") {
                    ("checker_pe", Verdict::PE)
                } else {
                    continue;
                };
                tasks.push(Task::ChkCase {
                    kind: kind.to_owned(),
                    name,
                    expected,
                    dir: d,
                });
            }
        }
    }

    let total = tasks.len();
    if total == 0 {
        return Ok(Vec::new());
    }

    let done = AtomicUsize::new(0);
    let results: Vec<Result<SelfTestResult>> = pool.install(|| {
        tasks
            .par_iter()
            .map(|task| {
                let res = match task {
                    Task::ValValid { name, path, group } => {
                        let bin = validator_bin.expect("validator bin");
                        match run_validator_with_group(bin, path, group.as_deref(), cancel)? {
                            Ok(()) => SelfTestResult {
                                kind: "validator_valid".to_owned(),
                                name: name.clone(),
                                passed: true,
                                expected: "VALID".to_owned(),
                                actual: "VALID".to_owned(),
                                message: String::new(),
                            },
                            Err(msg) => SelfTestResult {
                                kind: "validator_valid".to_owned(),
                                name: name.clone(),
                                passed: false,
                                expected: "VALID".to_owned(),
                                actual: "INVALID".to_owned(),
                                message: msg,
                            },
                        }
                    }
                    Task::ValInvalid { name, path, group } => {
                        let bin = validator_bin.expect("validator bin");
                        match run_validator_with_group(bin, path, group.as_deref(), cancel)? {
                            Ok(()) => SelfTestResult {
                                kind: "validator_invalid".to_owned(),
                                name: name.clone(),
                                passed: false,
                                expected: "INVALID".to_owned(),
                                actual: "VALID".to_owned(),
                                message: "validator unexpectedly accepted invalid input".to_owned(),
                            },
                            Err(msg) => SelfTestResult {
                                kind: "validator_invalid".to_owned(),
                                name: name.clone(),
                                passed: true,
                                expected: "INVALID".to_owned(),
                                actual: "INVALID".to_owned(),
                                message: msg,
                            },
                        }
                    }
                    Task::ChkCase {
                        kind,
                        name,
                        expected,
                        dir,
                    } => {
                        let chk_bin = checker_bin.expect("checker bin");
                        let in_p = dir.join("in");
                        let out_p = dir.join("out");
                        let ans_p = dir.join("ans");
                        if !in_p.is_file() || !out_p.is_file() || !ans_p.is_file() {
                            SelfTestResult {
                                kind: kind.clone(),
                                name: name.clone(),
                                passed: false,
                                expected: expected.as_str().to_owned(),
                                actual: "JE".to_owned(),
                                message:
                                    "checker self-test dir must contain `in`, `out`, and `ans`"
                                        .to_owned(),
                            }
                        } else {
                            let outcome =
                                run_checker_with_score(chk_bin, &in_p, &out_p, &ans_p, cancel)?;
                            SelfTestResult {
                                kind: kind.clone(),
                                name: name.clone(),
                                passed: outcome.verdict == *expected,
                                expected: expected.as_str().to_owned(),
                                actual: outcome.verdict.as_str().to_owned(),
                                message: outcome.message,
                            }
                        }
                    }
                };
                let completed = done.fetch_add(1, Ordering::Relaxed) + 1;
                emit(ProgressEvent::SelfTesting { completed, total });
                Ok(res)
            })
            .collect()
    });

    let mut out = Vec::with_capacity(results.len());
    for r in results {
        out.push(r?);
    }
    Ok(out)
}

fn compute_safety_margin(
    tests: &[MaterializedTest],
    solutions: &[SolutionSummary],
    main_name: &str,
    limits: RunLimits,
) -> SafetyMargin {
    let max_input_bytes = tests.iter().map(|t| t.size_bytes).max().unwrap_or(0);
    let std_summary = solutions.iter().find(|s| s.name == main_name);
    let std_max_time_ms = std_summary.map(|s| s.max_time_ms).unwrap_or(0);
    let std_max_memory_kib = std_summary.map(|s| s.max_memory_kib).unwrap_or(0);
    let std_time_ratio = if limits.time_limit_ms > 0 {
        std_max_time_ms as f64 / limits.time_limit_ms as f64
    } else {
        0.0
    };

    let slowest_ac = solutions
        .iter()
        .filter(|s| s.actual_verdict == Verdict::AC)
        .max_by_key(|s| s.max_time_ms);

    let fastest_tle = solutions
        .iter()
        .filter(|s| s.actual_verdict == Verdict::TLE)
        .min_by_key(|s| s.max_time_ms);

    SafetyMargin {
        max_input_bytes,
        time_limit_ms: limits.time_limit_ms,
        memory_limit_kib: limits.memory_limit_kib,
        std_max_time_ms,
        std_time_ratio,
        std_max_memory_kib,
        slowest_ac_solution: slowest_ac.map(|s| s.name.clone()),
        slowest_ac_time_ms: slowest_ac.map(|s| s.max_time_ms),
        fastest_tle_solution: fastest_tle.map(|s| s.name.clone()),
        fastest_tle_time_ms: fastest_tle.map(|s| s.max_time_ms),
    }
}

fn matches_test_filter(test: &ExpandedTest, filters: &[String]) -> bool {
    filters.iter().any(|f| {
        let f = f.trim();
        if let Ok(idx) = f.parse::<usize>()
            && idx == test.index
        {
            return true;
        }
        if test.name == f {
            return true;
        }
        if let Some(ref tag) = test.tag
            && tag == f
        {
            return true;
        }
        false
    })
}

fn solution_applies_to_test(sol: &DiscoveredSolution, test: &ExpandedTest) -> bool {
    let Some(ref allowed_tags) = sol.tags else {
        return true;
    };
    if allowed_tags.is_empty() {
        return true;
    }
    test.tag
        .as_deref()
        .is_some_and(|t| allowed_tags.iter().any(|a| a == t))
}

fn collect_existing_sample_input_hashes(prob_dir: &Path) -> HashSet<String> {
    let mut hashes = HashSet::new();
    let samples_dir = prob_dir.join("samples");
    let Ok(entries) = fs::read_dir(samples_dir) else {
        return hashes;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path.extension().and_then(|s| s.to_str()) == Some("in")
            && let Ok(bytes) = fs::read(&path)
        {
            hashes.insert(xcpc_storage::content_hash(&bytes));
        }
    }
    hashes
}

fn next_available_sample_number(prob_dir: &Path) -> u32 {
    let samples_dir = prob_dir.join("samples");
    let Ok(entries) = fs::read_dir(samples_dir) else {
        return 1;
    };
    let mut max_n = 0u32;
    for entry in entries.flatten() {
        if let Some(name) = entry.file_name().to_str()
            && let Some(stem) = name.strip_suffix(".in")
            && let Ok(n) = stem.parse::<u32>()
        {
            max_n = max_n.max(n);
        }
    }
    max_n + 1
}

pub(crate) fn gen_cache_key(gen_bin_hash: &str, args_raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"xcpc-gen-v2\0");
    h.update(gen_bin_hash.as_bytes());
    h.update(b"\0");
    h.update(args_raw.as_bytes());
    format!("{:x}", h.finalize())
}

fn std_cache_key(sol_bin_hash: &str, input_hash: &str, runs: u32, limits: RunLimits) -> String {
    let mut h = Sha256::new();
    h.update(b"xcpc-std-v3\0");
    h.update(sol_bin_hash.as_bytes());
    h.update(b"\0");
    h.update(input_hash.as_bytes());
    h.update(b"\0");
    h.update(runs.to_le_bytes());
    h.update(limits.time_limit_ms.to_le_bytes());
    h.update(limits.memory_limit_kib.to_le_bytes());
    format!("{:x}", h.finalize())
}

fn read_bounded_output_preview(path: &Path) -> Option<String> {
    use std::io::Read;
    const MAX_BYTES: usize = 1024;
    const MAX_LINE_CHARS: usize = 200;

    let mut f = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; MAX_BYTES + 1];
    let n = f.read(&mut buf).ok()?;
    if n == 0 {
        return None;
    }
    let truncated_by_size = n > MAX_BYTES;
    buf.truncate(n.min(MAX_BYTES));
    let text = String::from_utf8_lossy(&buf);

    let mut out = String::new();
    let mut truncated = truncated_by_size;
    for (i, line) in text.lines().enumerate() {
        let char_count = line.chars().count();
        let clean = if char_count > MAX_LINE_CHARS {
            truncated = true;
            let prefix: String = line.chars().take(MAX_LINE_CHARS).collect();
            format!("{prefix}… (+{} chars)", char_count - MAX_LINE_CHARS)
        } else {
            line.to_owned()
        };
        let sep = usize::from(i > 0);
        if out.len() + sep + clean.len() > MAX_BYTES {
            truncated = true;
            let rem = MAX_BYTES.saturating_sub(out.len() + sep);
            if rem > 0 {
                if i > 0 {
                    out.push('\n');
                }
                let mut end = rem.min(clean.len());
                while end > 0 && !clean.is_char_boundary(end) {
                    end -= 1;
                }
                out.push_str(&clean[..end]);
            }
            break;
        }
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&clean);
    }
    if truncated && !out.ends_with('…') {
        out.push('…');
    }
    (!out.is_empty()).then_some(out)
}

fn run_cache_key(
    sol_bin_hash: &str,
    input_hash: &str,
    runs: u32,
    limits: RunLimits,
    checker_bin_hash: &str,
    ans_hash: &str,
) -> String {
    let mut h = Sha256::new();
    h.update(b"xcpc-run-v3\0");
    h.update(sol_bin_hash.as_bytes());
    h.update(b"\0");
    h.update(input_hash.as_bytes());
    h.update(b"\0");
    h.update(runs.to_le_bytes());
    h.update(limits.time_limit_ms.to_le_bytes());
    h.update(limits.memory_limit_kib.to_le_bytes());
    h.update(b"\0");
    h.update(checker_bin_hash.as_bytes());
    h.update(b"\0");
    h.update(ans_hash.as_bytes());
    format!("{:x}", h.finalize())
}

fn interactive_run_cache_key(
    sol_bin_hash: &str,
    interactor_bin_hash: &str,
    input_hash: &str,
    runs: u32,
    limits: RunLimits,
    checker_bin_hash: &str,
    ans_hash: &str,
) -> String {
    let mut h = Sha256::new();
    h.update(b"xcpc-inter-v1\0");
    h.update(sol_bin_hash.as_bytes());
    h.update(b"\0");
    h.update(interactor_bin_hash.as_bytes());
    h.update(b"\0");
    h.update(input_hash.as_bytes());
    h.update(b"\0");
    h.update(runs.to_le_bytes());
    h.update(limits.time_limit_ms.to_le_bytes());
    h.update(limits.memory_limit_kib.to_le_bytes());
    h.update(b"\0");
    h.update(checker_bin_hash.as_bytes());
    h.update(b"\0");
    h.update(ans_hash.as_bytes());
    format!("{:x}", h.finalize())
}

/// Computes whether a single matrix cell breaks its solution's expectation,
/// matching the build gate and OI subtask rules.
pub(crate) fn compute_cell_anomaly(
    verdict: Verdict,
    sol: &DiscoveredSolution,
    subtask_id: Option<&str>,
    solution_matched: Option<bool>,
) -> bool {
    if let Some(sid) = subtask_id
        && let Some(sub_expect) = sol.subtasks.get(sid)
    {
        return !sub_expect.matches(verdict.as_str());
    }
    if !sol.is_main && (sol.score.is_some() || !sol.subtasks.is_empty()) {
        return false;
    }
    if sol.is_main {
        return verdict != Verdict::AC;
    }
    let exp = sol.expect.normalized();
    if exp.is_empty() || (exp.len() == 1 && exp[0].eq_ignore_ascii_case("AC")) {
        return verdict != Verdict::AC;
    }
    if verdict == Verdict::AC {
        return solution_matched == Some(false);
    }
    !sol.expect.matches(verdict.as_str())
}

pub(crate) fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[allow(dead_code)]
fn _unused_btreemap_marker(_: BTreeMap<String, String>) {}

#[cfg(test)]
mod anomaly_tests {
    use super::*;
    use xcpc_domain::{ExpectVerdict, ScoreExpect};

    fn make_sol(
        name: &str,
        is_main: bool,
        expect: ExpectVerdict,
        score: Option<ScoreExpect>,
        subtasks: BTreeMap<String, ExpectVerdict>,
    ) -> DiscoveredSolution {
        DiscoveredSolution {
            name: name.to_owned(),
            source_path: PathBuf::from(format!("solutions/{name}.cpp")),
            source_rel: format!("solutions/{name}.cpp"),
            language: crate::toolchain::SourceLanguage::Cpp {
                std: crate::toolchain::CppStd::Cpp17,
            },
            is_main,
            expect: expect.clone(),
            explicit_expect: Some(expect),
            tags: None,
            score,
            subtasks,
        }
    }

    #[test]
    fn compute_cell_anomaly_handles_icpc_roles_and_streaming_refresh() {
        let std_sol = make_sol(
            "std",
            true,
            ExpectVerdict::Single("AC".to_owned()),
            None,
            BTreeMap::new(),
        );
        assert!(!compute_cell_anomaly(Verdict::AC, &std_sol, None, None));
        assert!(compute_cell_anomaly(Verdict::WA, &std_sol, None, None));

        let wrong_sol = make_sol(
            "wa",
            false,
            ExpectVerdict::Single("WA".to_owned()),
            None,
            BTreeMap::new(),
        );
        // Streaming (solution_matched = None): AC on a sample is not yet anomalous; RE is anomalous.
        assert!(!compute_cell_anomaly(Verdict::AC, &wrong_sol, None, None));
        assert!(!compute_cell_anomaly(Verdict::WA, &wrong_sol, None, None));
        assert!(compute_cell_anomaly(Verdict::RE, &wrong_sol, None, None));
        // Final refresh: if wrong solution matched overall (failed elsewhere), AC is not anomalous.
        assert!(!compute_cell_anomaly(
            Verdict::AC,
            &wrong_sol,
            None,
            Some(true)
        ));
        // If wrong solution unexpectedly passed all tests (matched = false), AC becomes anomalous.
        assert!(compute_cell_anomaly(
            Verdict::AC,
            &wrong_sol,
            None,
            Some(false)
        ));
    }

    #[test]
    fn compute_cell_anomaly_respects_oi_subtask_overrides_and_partial_score() {
        let mut subtasks = BTreeMap::new();
        subtasks.insert("s1".to_owned(), ExpectVerdict::Single("AC".to_owned()));
        subtasks.insert(
            "s2".to_owned(),
            ExpectVerdict::Multiple(vec!["TLE".to_owned(), "WA".to_owned()]),
        );
        let partial = make_sol(
            "brute",
            false,
            ExpectVerdict::Single("ANY".to_owned()),
            Some(ScoreExpect::Exact(40)),
            subtasks,
        );
        // Subtask s1 override: expects AC.
        assert!(!compute_cell_anomaly(
            Verdict::AC,
            &partial,
            Some("s1"),
            Some(true)
        ));
        assert!(compute_cell_anomaly(
            Verdict::WA,
            &partial,
            Some("s1"),
            Some(false)
        ));
        // Subtask s2 override: expects TLE or WA.
        assert!(!compute_cell_anomaly(
            Verdict::TLE,
            &partial,
            Some("s2"),
            Some(true)
        ));
        assert!(compute_cell_anomaly(
            Verdict::AC,
            &partial,
            Some("s2"),
            Some(false)
        ));
        // Subtask s3 (no per-subtask override): suppressed for partial-score solution.
        assert!(!compute_cell_anomaly(
            Verdict::WA,
            &partial,
            Some("s3"),
            Some(true)
        ));
        assert!(!compute_cell_anomaly(
            Verdict::AC,
            &partial,
            None,
            Some(false)
        ));
    }
}
