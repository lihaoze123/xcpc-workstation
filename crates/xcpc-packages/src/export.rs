//! Minimal-set OJ package exporter for DOMjudge (`Polygon2DOMjudge`-aligned) and Hydro OJ.
//!
//! Enforces strict static/dynamic separation ("动静分离"): this module NEVER compiles or
//! executes C++ code. It checks the latest strict verification report from `xcpc-judge`
//! and packages pre-built testdata from `build/problems/<slug>/tests/`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use xcpc_convert::{Book, Document, Entry};
use xcpc_domain::{
    ContestItem, ContestMeta, Language, Problem, ProblemMeta, SubtaskScoring, SubtaskSpec,
    check_id, parse_plugin_template_ref,
};
use xcpc_engine::{Engine, FontOptions, SnapshotScope};
use xcpc_judge::{
    CheckerSpec, PackageFreshness, RunLimits, SourceLanguage, TESTLIB_H,
    check_package_freshness_in, find_grader_headers, find_grader_source, find_interactor_source,
    find_sample_grader_source, has_explicit_checker, is_legacy_frozen_snapshot,
    load_latest_report_in_dir, load_verified_report_in_dir, resolve_checker_spec,
    resolve_package_scope, standard_checker_source,
};
use xcpc_storage::Workspace;

use crate::error::{PackageError, Result, io_err};
use crate::types::{
    BatchExportEvent, BatchExportItemResult, BatchExportItemStatus, BatchExportOjResult,
    ExportOjOptions, ExportOjResult, ExportTarget, ExportedArtifact, OjFormat, PackageWarning,
};
use crate::zip_util::AtomicZipWriter;

/// Exports one problem or all problems in a contest to DOMjudge or Hydro ZIP package(s).
///
/// Never compiles or runs C++ code. Refuses unless the problem's latest strict verification
/// (`verified == true`) matches the current package content hash, unless `opts.force == true`
/// (which still requires built testdata under `build/problems/<slug>/tests/`).
pub fn export_oj_package(
    ws: &Workspace,
    target: &ExportTarget,
    opts: &ExportOjOptions,
) -> Result<ExportOjResult> {
    let mut warnings = Vec::new();

    match target {
        ExportTarget::Problem(slug) => {
            let problem = ws.load_problem(slug)?;
            let prepared =
                prepare_export_item(ws, &problem, None, None, None, None, opts, &mut warnings)?;
            let zip_path = if opts.output_path.is_dir() {
                opts.output_path.join(format!("{}.zip", problem.id))
            } else {
                opts.output_path.clone()
            };
            let mut engine = create_export_engine(ws, opts);
            let artifact = write_oj_zip(ws, &prepared, &zip_path, opts, &mut engine)?;
            Ok(ExportOjResult {
                format: opts.format,
                artifacts: vec![artifact],
                warnings,
            })
        }
        ExportTarget::Contest(contest_id) => {
            let contest = ws.load_contest(contest_id)?;
            let items = ws.contest_problems(&contest)?;
            if items.is_empty() {
                return Err(PackageError::InvalidFormat(format!(
                    "contest {contest_id:?} has no problems to export"
                )));
            }

            // Pre-validate ALL problems before writing any ZIPs so a failing gate never leaves
            // partial contest output on disk.
            let mut prepared_list = Vec::with_capacity(items.len());
            for (item, problem) in &items {
                let effective_meta = item.apply(&problem.meta);
                let lang = opts.language.unwrap_or(contest.meta.language);
                let prepared = prepare_export_item(
                    ws,
                    problem,
                    Some(contest_id.as_str()),
                    Some(&contest.meta),
                    Some(item.clone()),
                    Some((effective_meta, lang)),
                    opts,
                    &mut warnings,
                )?;
                prepared_list.push(prepared);
            }

            fs::create_dir_all(&opts.output_path).map_err(|e| {
                io_err(
                    format!("create output directory {}", opts.output_path.display()),
                    e,
                )
            })?;

            let mut engine = create_export_engine(ws, opts);
            let mut artifacts = Vec::with_capacity(prepared_list.len());
            for prepared in &prepared_list {
                let label = prepared.label.as_deref().unwrap_or("P");
                let zip_path = opts
                    .output_path
                    .join(format!("{label}-{}.zip", prepared.problem.id));
                let artifact = write_oj_zip(ws, prepared, &zip_path, opts, &mut engine)?;
                artifacts.push(artifact);
            }

            Ok(ExportOjResult {
                format: opts.format,
                artifacts,
                warnings,
            })
        }
    }
}

/// Default relative output directory under the workspace for a batch OJ export:
/// `build/batch-<format>-<YYYYMMDD-HHMMSS>`.
pub fn default_batch_export_dir(format: OjFormat) -> PathBuf {
    let ts = format_utc_timestamp(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    );
    PathBuf::from(format!("build/batch-{}-{ts}", format.as_str()))
}

/// Formats a Unix timestamp (seconds since 1970-01-01T00:00:00Z) as `YYYYMMDD-HHMMSS` (UTC).
fn format_utc_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil_from_days algorithm (exact proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}{m:02}{d:02}-{hour:02}{min:02}{sec:02}")
}

/// Batch-exports multiple problems to DOMjudge or Hydro ZIP packages (`<slug>.zip`)
/// inside a single target directory.
///
/// - Enforces `ws.is_read_only()` upfront.
/// - Strictly enforces static/dynamic separation ("动静分离"): NEVER compiles or runs C++.
///   Pure-publishing, unverified, stale, or missing-testdata problems are recorded as
///   `Skipped` (`not_a_package` / `not_verified` / `missing_testdata`) without aborting
///   the rest of the batch.
/// - Reuses one `Engine` instance across the batch and checks `cancel` between problems.
/// - When `opts.output_path` is empty, writes into `ws.root()/build/batch-<format>-<YYYYMMDD-HHMMSS>/`.
pub fn export_oj_packages_batch(
    ws: &Workspace,
    slugs: &[String],
    opts: &ExportOjOptions,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<&(dyn Fn(BatchExportEvent) + Send + Sync)>,
) -> Result<BatchExportOjResult> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }

    // Deduplicate preserving caller order.
    let mut seen = HashSet::with_capacity(slugs.len());
    let mut unique_slugs = Vec::with_capacity(slugs.len());
    for slug in slugs {
        if seen.insert(slug.clone()) {
            unique_slugs.push(slug.clone());
        }
    }

    let output_dir = if opts.output_path.as_os_str().is_empty() {
        ws.root().join(default_batch_export_dir(opts.format))
    } else {
        opts.output_path.clone()
    };
    let output_dir_str = output_dir.display().to_string();

    let total = unique_slugs.len();
    let mut items = Vec::with_capacity(total);
    let mut warnings = Vec::new();
    let mut exported = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut cancelled_count = 0usize;
    let mut cancelled = false;
    let mut dir_created = false;

    let mut engine = create_export_engine(ws, opts);

    for (idx, slug) in unique_slugs.iter().enumerate() {
        if cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed)) {
            for rem in &unique_slugs[idx..] {
                items.push(BatchExportItemResult {
                    problem_id: rem.clone(),
                    status: BatchExportItemStatus::Cancelled,
                    zip_path: None,
                    size_bytes: None,
                    sample_count: 0,
                    secret_count: 0,
                    verified: false,
                    forced: false,
                    code: Some("cancelled".to_owned()),
                    message: Some("已取消批量导出。".to_owned()),
                });
                cancelled_count += 1;
            }
            cancelled = true;
            if let Some(cb) = progress {
                cb(BatchExportEvent::Cancelled {
                    completed: idx,
                    total,
                });
            }
            break;
        }

        if let Some(cb) = progress {
            cb(BatchExportEvent::ProblemStarted {
                problem_id: slug.clone(),
                index: idx,
                total,
            });
        }

        let item = export_batch_single_item(
            ws,
            slug,
            opts,
            &output_dir,
            &mut dir_created,
            &mut engine,
            &mut warnings,
        );

        match item.status {
            BatchExportItemStatus::Exported => exported += 1,
            BatchExportItemStatus::Skipped => skipped += 1,
            BatchExportItemStatus::Failed => failed += 1,
            BatchExportItemStatus::Cancelled => cancelled_count += 1,
        }

        if let Some(cb) = progress {
            cb(BatchExportEvent::ProblemFinished {
                item: item.clone(),
                index: idx,
                total,
            });
        }
        items.push(item);
    }

    if let Some(cb) = progress {
        cb(BatchExportEvent::AllFinished {
            exported,
            skipped,
            failed,
            cancelled: cancelled_count,
            total,
            output_dir: output_dir_str.clone(),
        });
    }

    Ok(BatchExportOjResult {
        ok: failed == 0 && !cancelled,
        format: opts.format,
        output_dir: output_dir_str,
        cancelled,
        total,
        exported,
        skipped,
        failed,
        cancelled_count,
        items,
        warnings,
    })
}

fn export_batch_single_item(
    ws: &Workspace,
    slug: &str,
    opts: &ExportOjOptions,
    output_dir: &Path,
    dir_created: &mut bool,
    engine: &mut Engine,
    warnings: &mut Vec<PackageWarning>,
) -> BatchExportItemResult {
    let problem = match ws.load_problem(slug) {
        Ok(p) => p,
        Err(e) => {
            return BatchExportItemResult {
                problem_id: slug.to_owned(),
                status: BatchExportItemStatus::Failed,
                zip_path: None,
                size_bytes: None,
                sample_count: 0,
                secret_count: 0,
                verified: false,
                forced: false,
                code: Some(e.code().to_owned()),
                message: Some(e.human_message()),
            };
        }
    };

    let prob_dir = match ws.resolve(&problem.dir) {
        Ok(d) => d,
        Err(e) => {
            return BatchExportItemResult {
                problem_id: slug.to_owned(),
                status: BatchExportItemStatus::Failed,
                zip_path: None,
                size_bytes: None,
                sample_count: 0,
                secret_count: 0,
                verified: false,
                forced: false,
                code: Some(e.code().to_owned()),
                message: Some(e.human_message()),
            };
        }
    };

    // Pure publishing problem (no local Polygon package): always Skipped with `not_a_package`.
    if !problem.meta.has_package_in_dir(&prob_dir) && find_grader_source(&prob_dir).is_none() {
        return BatchExportItemResult {
            problem_id: slug.to_owned(),
            status: BatchExportItemStatus::Skipped,
            zip_path: None,
            size_bytes: None,
            sample_count: 0,
            secret_count: 0,
            verified: false,
            forced: false,
            code: Some("not_a_package".to_owned()),
            message: Some(format!("题目「{slug}」不是题目包（仅含题面），已跳过。")),
        };
    }

    let prepared = match prepare_export_item(ws, &problem, None, None, None, None, opts, warnings) {
        Ok(p) => p,
        Err(e @ PackageError::NotVerified { .. }) => {
            return BatchExportItemResult {
                problem_id: slug.to_owned(),
                status: BatchExportItemStatus::Skipped,
                zip_path: None,
                size_bytes: None,
                sample_count: 0,
                secret_count: 0,
                verified: false,
                forced: false,
                code: Some(e.code().to_owned()),
                message: Some(e.human_message()),
            };
        }
        Err(e @ PackageError::MissingTestdata { .. }) => {
            return BatchExportItemResult {
                problem_id: slug.to_owned(),
                status: BatchExportItemStatus::Skipped,
                zip_path: None,
                size_bytes: None,
                sample_count: 0,
                secret_count: 0,
                verified: false,
                forced: false,
                code: Some(e.code().to_owned()),
                message: Some(e.human_message()),
            };
        }
        Err(e) => {
            return BatchExportItemResult {
                problem_id: slug.to_owned(),
                status: BatchExportItemStatus::Failed,
                zip_path: None,
                size_bytes: None,
                sample_count: 0,
                secret_count: 0,
                verified: false,
                forced: false,
                code: Some(e.code().to_owned()),
                message: Some(e.human_message()),
            };
        }
    };

    if !*dir_created {
        if let Err(e) = fs::create_dir_all(output_dir) {
            let err = io_err(
                format!("create output directory {}", output_dir.display()),
                e,
            );
            return BatchExportItemResult {
                problem_id: slug.to_owned(),
                status: BatchExportItemStatus::Failed,
                zip_path: None,
                size_bytes: None,
                sample_count: 0,
                secret_count: 0,
                verified: false,
                forced: false,
                code: Some(err.code().to_owned()),
                message: Some(err.human_message()),
            };
        }
        *dir_created = true;
    }

    let zip_path = output_dir.join(format!("{}.zip", problem.id));
    match write_oj_zip(ws, &prepared, &zip_path, opts, engine) {
        Ok(artifact) => BatchExportItemResult {
            problem_id: artifact.problem_id,
            status: BatchExportItemStatus::Exported,
            zip_path: Some(artifact.zip_path),
            size_bytes: Some(artifact.size_bytes),
            sample_count: artifact.sample_count,
            secret_count: artifact.secret_count,
            verified: artifact.verified,
            forced: artifact.forced,
            code: None,
            message: None,
        },
        Err(e) => BatchExportItemResult {
            problem_id: slug.to_owned(),
            status: BatchExportItemStatus::Failed,
            zip_path: None,
            size_bytes: None,
            sample_count: 0,
            secret_count: 0,
            verified: false,
            forced: false,
            code: Some(e.code().to_owned()),
            message: Some(e.human_message()),
        },
    }
}

struct PreparedTest {
    is_sample: bool,
    subtask: Option<String>,
    input_bytes: Vec<u8>,
    answer_bytes: Vec<u8>,
}

struct PreparedAttachment {
    export_name: String,
    bytes: Vec<u8>,
}

struct PreparedExport {
    problem: Problem,
    effective_meta: ProblemMeta,
    contest_id: Option<String>,
    contest_meta: Option<ContestMeta>,
    is_frozen_contest: bool,
    contest_item: Option<ContestItem>,
    label: Option<String>,
    language: Language,
    prob_dir: PathBuf,
    testlib_root: PathBuf,
    checker_spec: CheckerSpec,
    interactor_path: Option<PathBuf>,
    helper_headers: Vec<(PathBuf, String)>,
    grader_path: Option<PathBuf>,
    sample_grader_path: Option<PathBuf>,
    grader_headers: Vec<(PathBuf, String)>,
    attachments: Vec<PreparedAttachment>,
    subtasks: Vec<SubtaskSpec>,
    limits: RunLimits,
    tests: Vec<PreparedTest>,
    verified: bool,
    forced: bool,
}

fn create_export_engine(ws: &Workspace, opts: &ExportOjOptions) -> Engine {
    let mut engine = Engine::new(&FontOptions::from_env(), Some(ws.root().to_path_buf()));
    if !opts.plugin_mounts.is_empty() {
        engine.set_plugin_mounts(opts.plugin_mounts.clone());
    }
    engine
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

fn find_problem_helper_headers(prob_dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(read_dir) = fs::read_dir(prob_dir) else {
        return Vec::new();
    };
    let mut headers: Vec<(PathBuf, String)> = read_dir
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() || !is_header_extension(&path) {
                return None;
            }
            let name = path.file_name()?.to_str()?.to_owned();
            if name.eq_ignore_ascii_case("testlib.h") {
                return None;
            }
            Some((path, name))
        })
        .collect();
    headers.sort_by(|a, b| a.1.cmp(&b.1));
    headers
}

#[allow(clippy::too_many_arguments)]
fn prepare_export_item(
    ws: &Workspace,
    problem: &Problem,
    contest_id: Option<&str>,
    contest_meta: Option<&ContestMeta>,
    contest_item: Option<ContestItem>,
    override_meta_lang: Option<(ProblemMeta, Language)>,
    opts: &ExportOjOptions,
    warnings: &mut Vec<PackageWarning>,
) -> Result<PreparedExport> {
    let slug = &problem.id;
    let scope = resolve_package_scope(ws, slug, contest_id)?;
    let prob_rel = scope.problem_dir_rel.clone();
    let prob_dir = scope.problem_dir.clone();

    let (effective_meta, language) = match override_meta_lang {
        Some((m, l)) => (m, l),
        None => (
            problem.meta.clone(),
            opts.language.unwrap_or_else(|| problem.default_language()),
        ),
    };

    if scope.is_frozen_contest && is_legacy_frozen_snapshot(&prob_dir, &effective_meta) {
        return Err(PackageError::NotVerified {
            slug: slug.clone(),
            reason: format!(
                "frozen contest `{}` snapshot is missing judge/attachment source files (legacy snapshot); please unfreeze and refreeze the contest",
                contest_id.unwrap_or_default()
            ),
            contest_id: contest_id.map(str::to_owned),
        });
    }

    // 1. Strict gate check (pure static, no execution), scoped to contest limits & frozen snapshot.
    let freshness = check_package_freshness_in(ws, slug, contest_id)?;
    let (verified, forced) = match freshness {
        PackageFreshness::VerifiedFresh { .. } => (true, false),
        other => {
            let reason = match other {
                PackageFreshness::NotAPackage => "problem has no local Polygon package".to_owned(),
                PackageFreshness::Stale { .. } => {
                    "package files changed since last strict verification".to_owned()
                }
                PackageFreshness::Unverified { .. } => {
                    "no strict verification report found".to_owned()
                }
                PackageFreshness::Failed { summary, .. } => {
                    format!("latest build failed: {summary}")
                }
                PackageFreshness::VerifiedFresh { .. } => unreachable!(),
            };
            if !opts.force {
                return Err(PackageError::NotVerified {
                    slug: slug.clone(),
                    reason,
                    contest_id: contest_id.map(str::to_owned),
                });
            }
            warnings.push(PackageWarning::with_path(
                "forced_unverified_export",
                format!("exported unverified package `{slug}` with --force ({reason})"),
                problem.dir.clone(),
            ));
            (false, true)
        }
    };

    // 2. Load built testdata from `scope.build_dir/tests/` (required even with `force`).
    let report = if verified {
        load_verified_report_in_dir(&scope.build_dir, None)
    } else {
        load_latest_report_in_dir(&scope.build_dir)
            .or_else(|| load_verified_report_in_dir(&scope.build_dir, None))
    }
    .ok_or_else(|| PackageError::MissingTestdata {
        slug: slug.clone(),
        detail: format!("build report not found under {}", scope.build_dir.display()),
        contest_id: contest_id.map(str::to_owned),
    })?;

    if report.tests.is_empty() {
        return Err(PackageError::MissingTestdata {
            slug: slug.clone(),
            detail: "build report contains 0 tests".to_owned(),
            contest_id: contest_id.map(str::to_owned),
        });
    }

    let interactor_path = find_interactor_source(&prob_dir).map(|(p, _, _)| p);
    let helper_headers = find_problem_helper_headers(&prob_dir);
    let grader_path = find_grader_source(&prob_dir).map(|(p, _, _)| p);
    let sample_grader_path = find_sample_grader_source(&prob_dir).map(|(p, _, _)| p);
    let grader_headers: Vec<(PathBuf, String)> = find_grader_headers(&prob_dir)
        .into_iter()
        .filter_map(|(abs, _)| {
            let fname = abs.file_name()?.to_str()?.to_owned();
            Some((abs, fname))
        })
        .collect();
    let explicit_checker = has_explicit_checker(&prob_dir, &effective_meta);
    let runs = effective_meta.run_count();
    let subtasks = effective_meta.subtask.clone();

    let tests_dir = scope.build_dir.join("tests");
    let mut tests = Vec::with_capacity(report.tests.len());
    for t in &report.tests {
        let in_path = tests_dir.join(format!("{:03}.in", t.index));
        let ans_path = tests_dir.join(format!("{:03}.ans", t.index));
        let input_bytes = fs::read(&in_path).map_err(|_| PackageError::MissingTestdata {
            slug: slug.clone(),
            detail: format!("missing built input {}", in_path.display()),
            contest_id: contest_id.map(str::to_owned),
        })?;
        let answer_bytes = if interactor_path.is_some() {
            fs::read(&ans_path).unwrap_or_default()
        } else {
            fs::read(&ans_path).map_err(|_| PackageError::MissingTestdata {
                slug: slug.clone(),
                detail: format!("missing built answer {}", ans_path.display()),
                contest_id: contest_id.map(str::to_owned),
            })?
        };
        tests.push(PreparedTest {
            is_sample: t.is_sample,
            subtask: t.subtask.clone(),
            input_bytes,
            answer_bytes,
        });
    }

    // Platform-specific structured warnings for Phase 3C features.
    match opts.format {
        OjFormat::Domjudge => {
            if interactor_path.is_some() && explicit_checker {
                warnings.push(PackageWarning::with_path(
                    "domjudge_interactive_checker_ignored",
                    format!(
                        "DOMjudge `custom interactive` only runs interactor.cpp; standalone checker for `{slug}` was not packaged"
                    ),
                    problem.dir.clone(),
                ));
            }
            if runs > 1 {
                warnings.push(PackageWarning::with_path(
                    "domjudge_multi_run_unsupported",
                    format!(
                        "DOMjudge does not natively support multi-run communication (runs={runs}) for `{slug}`; exported package may require manual adaptation"
                    ),
                    problem.dir.clone(),
                ));
            }
            if !subtasks.is_empty() {
                warnings.push(PackageWarning::with_path(
                    "domjudge_subtasks_flattened",
                    format!(
                        "DOMjudge uses ICPC-style judging and does not support OI subtasks ({} subtasks declared in `{slug}`); all secret tests were flattened into data/secret/",
                        subtasks.len()
                    ),
                    problem.dir.clone(),
                ));
            }
            if grader_path.is_some() {
                warnings.push(PackageWarning::with_path(
                    "domjudge_functional_grader_unsupported",
                    format!(
                        "DOMjudge follows ICPC standards and does not natively support C++ functional grader.cpp linked compilation for `{slug}`; testdata was packaged without grader.cpp — manual adaptation (or converting to stdio interactive) is required"
                    ),
                    problem.dir.clone(),
                ));
            }
        }
        OjFormat::Hydro => {
            if interactor_path.is_some() && explicit_checker {
                warnings.push(PackageWarning::with_path(
                    "hydro_interactive_checker_ignored",
                    format!(
                        "Hydro `type: interactive` only runs interactor.cpp; standalone checker for `{slug}` was not packaged"
                    ),
                    problem.dir.clone(),
                ));
            }
            if runs > 1 {
                warnings.push(PackageWarning::with_path(
                    "hydro_multi_run_unsupported",
                    format!(
                        "Hydro OJ does not natively support Polygon multi-run communication (runs={runs}) for `{slug}`; exported package may require manual adaptation"
                    ),
                    problem.dir.clone(),
                ));
            }
            if grader_path.is_some() {
                warnings.push(PackageWarning::with_path(
                    "hydro_functional_grader_compile_hint",
                    format!(
                        "Hydro OJ's `user_extra_files` does not pass extra `.cpp` files to the compiler, so `testdata/` headers for `{slug}` automatically `#include \"grader.cpp\"` (while `additional_file/` keeps unmodified headers and `sample_grader.cpp` for local testing); keep internal helpers in `grader.cpp` inside a private namespace to avoid single-TU symbol collisions"
                    ),
                    problem.dir.clone(),
                ));
            }
        }
    }

    let attachments = if opts.format == OjFormat::Hydro {
        prepare_hydro_attachments(
            ws,
            problem,
            &prob_rel,
            &prob_dir,
            grader_path.is_some(),
            &grader_headers,
            sample_grader_path.is_some(),
        )?
    } else {
        if !problem.meta.attachment.is_empty() {
            let names: Vec<String> = problem
                .meta
                .attachment
                .iter()
                .map(|a| a.resolved_export_name().unwrap_or_else(|_| a.file.clone()))
                .collect();
            warnings.push(PackageWarning::with_path(
                "domjudge_attachments_skipped",
                format!(
                    "DOMjudge does not support contestant attachments; skipped {} attachment(s) for `{slug}`: {}",
                    names.len(),
                    names.join(", ")
                ),
                problem.dir.clone(),
            ));
        }
        Vec::new()
    };

    let checker_spec = resolve_checker_spec(&prob_dir, &effective_meta)?;
    let limits = RunLimits::from_problem_limits(
        effective_meta.limits.time.as_deref(),
        effective_meta.limits.memory.as_deref(),
    )?;
    let label = contest_item.as_ref().map(|c| c.label.clone());

    Ok(PreparedExport {
        problem: problem.clone(),
        effective_meta,
        contest_id: contest_id.map(str::to_owned),
        contest_meta: contest_meta.cloned(),
        is_frozen_contest: scope.is_frozen_contest,
        contest_item,
        label,
        language,
        prob_dir,
        testlib_root: scope.testlib_root,
        checker_spec,
        interactor_path,
        helper_headers,
        grader_path,
        sample_grader_path,
        grader_headers,
        attachments,
        subtasks,
        limits,
        tests,
        verified,
        forced,
    })
}

fn prepare_hydro_attachments(
    ws: &Workspace,
    problem: &Problem,
    prob_rel: &str,
    prob_dir: &Path,
    has_grader: bool,
    grader_headers: &[(PathBuf, String)],
    has_sample_grader: bool,
) -> Result<Vec<PreparedAttachment>> {
    if problem.meta.attachment.is_empty() {
        return Ok(Vec::new());
    }
    let slug = &problem.id;
    let mut reserved: HashSet<String> = HashSet::new();
    reserved.insert("problem.pdf".to_owned());
    if has_grader {
        for (_, hdr_name) in grader_headers {
            reserved.insert(hdr_name.clone());
        }
        if has_sample_grader {
            reserved.insert("sample_grader.cpp".to_owned());
        }
    }

    let mut seen_names: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(problem.meta.attachment.len());

    for spec in &problem.meta.attachment {
        let norm_file = spec.normalized_file().map_err(|e| {
            PackageError::InvalidFormat(format!("problem `{slug}` attachment: {e}"))
        })?;
        let export_name = spec.resolved_export_name().map_err(|e| {
            PackageError::InvalidFormat(format!("problem `{slug}` attachment: {e}"))
        })?;

        if reserved.contains(&export_name) {
            return Err(PackageError::InvalidFormat(format!(
                "problem `{slug}` attachment `{export_name}` collides with auto-generated additional_file/{export_name}"
            )));
        }
        if !seen_names.insert(export_name.clone()) {
            return Err(PackageError::InvalidFormat(format!(
                "problem `{slug}` has duplicate attachment target name `{export_name}`"
            )));
        }

        // Enforce workspace + problem-directory confinement and reject symlinks/directories.
        let _ = ws.resolve(&format!("{prob_rel}/{norm_file}"))?;
        let mut cur = prob_dir.to_path_buf();
        for seg in norm_file.split('/') {
            cur.push(seg);
            let meta = fs::symlink_metadata(&cur).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => PackageError::InvalidFormat(format!(
                    "problem `{slug}` attachment file `{norm_file}` not found"
                )),
                _ => io_err(format!("stat attachment {}", cur.display()), e),
            })?;
            if meta.file_type().is_symlink() {
                return Err(PackageError::InvalidFormat(format!(
                    "problem `{slug}` attachment file `{norm_file}` must not be a symlink"
                )));
            }
        }
        let final_meta = fs::symlink_metadata(&cur)
            .map_err(|e| io_err(format!("stat attachment {}", cur.display()), e))?;
        if !final_meta.file_type().is_file() {
            return Err(PackageError::InvalidFormat(format!(
                "problem `{slug}` attachment `{norm_file}` is not a regular file"
            )));
        }
        let bytes =
            fs::read(&cur).map_err(|e| io_err(format!("read attachment {}", cur.display()), e))?;
        out.push(PreparedAttachment { export_name, bytes });
    }

    Ok(out)
}

fn write_oj_zip(
    ws: &Workspace,
    prep: &PreparedExport,
    zip_path: &Path,
    opts: &ExportOjOptions,
    engine: &mut Engine,
) -> Result<ExportedArtifact> {
    let sample_count = prep.tests.iter().filter(|t| t.is_sample).count();
    let secret_count = prep.tests.len() - sample_count;

    let size_bytes = match opts.format {
        OjFormat::Domjudge => write_domjudge_zip(ws, prep, zip_path, engine)?,
        OjFormat::Hydro => write_hydro_zip(ws, prep, zip_path, engine)?,
    };

    Ok(ExportedArtifact {
        problem_id: prep.problem.id.clone(),
        label: prep.label.clone(),
        zip_path: zip_path.display().to_string(),
        sample_count,
        secret_count,
        size_bytes,
        verified: prep.verified,
        forced: prep.forced,
    })
}

// ---------------------------------------------------------------------------
// DOMjudge Export (`cn-xcpc-tools/Polygon2DOMjudge` aligned)
// ---------------------------------------------------------------------------

fn domjudge_cpp_std_flag(source_path: &Path) -> &'static str {
    match SourceLanguage::from_path(source_path) {
        Some(SourceLanguage::Cpp { std }) => std.flag(),
        None => "-std=c++20",
    }
}

fn domjudge_build_sh(source_name: &str, bin_name: &str, std_flag: &str) -> String {
    format!(
        "#!/bin/sh\nset -e\nDIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\ng++ -O2 {std_flag} \"$DIR/{source_name}\" -o \"$DIR/{bin_name}\"\n"
    )
}

const DOMJUDGE_CHECKER_RUN_SH: &str = "\
#!/bin/sh
DIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"
TEST_IN=\"$1\"
TEST_ANS=\"$2\"
FEEDBACK_DIR=\"$3\"
TEAM_OUT=\"$FEEDBACK_DIR/team_out.tmp\"
cat > \"$TEAM_OUT\"
set +e
\"$DIR/checker_bin\" \"$TEST_IN\" \"$TEAM_OUT\" \"$TEST_ANS\" 2> \"$FEEDBACK_DIR/judgemessage.txt\"
RC=$?
rm -f \"$TEAM_OUT\"
if [ \"$RC\" -eq 0 ]; then
  exit 42
elif [ \"$RC\" -eq 1 ] || [ \"$RC\" -eq 2 ] || [ \"$RC\" -eq 4 ] || [ \"$RC\" -eq 8 ]; then
  exit 43
else
  exit \"$RC\"
fi
";

const DOMJUDGE_INTERACTOR_RUN_SH: &str = "\
#!/bin/sh
DIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"
TEST_IN=\"$1\"
TEST_ANS=\"$2\"
FEEDBACK_DIR=\"$3\"
TEAM_OUT=\"$FEEDBACK_DIR/team_out.tmp\"
set +e
\"$DIR/interactor_bin\" \"$TEST_IN\" \"$TEAM_OUT\" \"$TEST_ANS\" 2> \"$FEEDBACK_DIR/judgemessage.txt\"
RC=$?
rm -f \"$TEAM_OUT\"
if [ \"$RC\" -eq 0 ]; then
  exit 42
elif [ \"$RC\" -eq 1 ] || [ \"$RC\" -eq 2 ] || [ \"$RC\" -eq 4 ] || [ \"$RC\" -eq 8 ]; then
  exit 43
else
  exit \"$RC\"
fi
";

fn write_domjudge_zip(
    ws: &Workspace,
    prep: &PreparedExport,
    zip_path: &Path,
    engine: &mut Engine,
) -> Result<u64> {
    let mut zip = AtomicZipWriter::create(zip_path)?;

    // 1. `domjudge-problem.ini` (LF, NO `color`)
    let short_name = prep.label.as_deref().unwrap_or(&prep.problem.id);
    let timelimit = format_domjudge_timelimit(prep.limits.time_limit_ms);
    let ini = format!(
        "short-name = {short_name}\nexternalid = {}\ntimelimit = {timelimit}\n",
        prep.problem.id
    );
    zip.add_file("domjudge-problem.ini", ini.as_bytes())?;

    // 2. `problem.yaml`
    let memory_mib = prep.limits.memory_limit_kib.div_ceil(1024).max(1);
    let (validation, validator_flags) = if prep.interactor_path.is_some() {
        ("custom interactive", None)
    } else {
        domjudge_validation_config(&prep.checker_spec)
    };
    let mut yaml = String::new();
    yaml.push_str(&format!(
        "name: {}\nlimits:\n  memory: {memory_mib}\nvalidation: {validation}\n",
        yaml_scalar(&prep.effective_meta.title)
    ));
    if let Some(flags) = validator_flags {
        yaml.push_str(&format!("validator_flags: {flags}\n"));
    }
    zip.add_file("problem.yaml", yaml.as_bytes())?;

    // 3. `problem.pdf` compiled via `xcpc-convert` + `xcpc-engine`
    let pdf_bytes = compile_problem_pdf(ws, engine, prep)?;
    zip.add_file("problem.pdf", &pdf_bytes)?;

    // 4. `data/sample/` and `data/secret/` (adaptive zero-padding preserves lexicographical order >= 100)
    let sample_total = prep.tests.iter().filter(|t| t.is_sample).count();
    let secret_total = prep.tests.len() - sample_total;
    let sample_width = sample_total.to_string().len().max(2);
    let secret_width = secret_total.to_string().len().max(2);
    let mut sample_idx = 0usize;
    let mut secret_idx = 0usize;
    for t in &prep.tests {
        if t.is_sample {
            sample_idx += 1;
            zip.add_file(
                &format!("data/sample/{sample_idx:0sample_width$}.in"),
                &t.input_bytes,
            )?;
            zip.add_file(
                &format!("data/sample/{sample_idx:0sample_width$}.ans"),
                &t.answer_bytes,
            )?;
        } else {
            secret_idx += 1;
            zip.add_file(
                &format!("data/secret/{secret_idx:0secret_width$}.in"),
                &t.input_bytes,
            )?;
            zip.add_file(
                &format!("data/secret/{secret_idx:0secret_width$}.ans"),
                &t.answer_bytes,
            )?;
        }
    }

    // 5. `output_validators/` (interactive interactor OR custom checker)
    if let Some(ref inter_path) = prep.interactor_path {
        let inter_bytes = fs::read(inter_path)
            .map_err(|e| io_err(format!("read interactor {}", inter_path.display()), e))?;
        let testlib_bytes = read_effective_testlib(&prep.testlib_root, &prep.prob_dir);
        let build_sh = domjudge_build_sh(
            "interactor.cpp",
            "interactor_bin",
            domjudge_cpp_std_flag(inter_path),
        );

        zip.add_file("output_validators/interactor/interactor.cpp", &inter_bytes)?;
        zip.add_file("output_validators/interactor/testlib.h", &testlib_bytes)?;
        for (hdr_path, hdr_name) in &prep.helper_headers {
            let hdr_bytes = fs::read(hdr_path)
                .map_err(|e| io_err(format!("read helper header {}", hdr_path.display()), e))?;
            zip.add_file(
                &format!("output_validators/interactor/{hdr_name}"),
                &hdr_bytes,
            )?;
        }
        zip.add_file_with_mode(
            "output_validators/interactor/build",
            build_sh.as_bytes(),
            0o755,
        )?;
        zip.add_file_with_mode(
            "output_validators/interactor/run",
            DOMJUDGE_INTERACTOR_RUN_SH.as_bytes(),
            0o755,
        )?;
    } else if let CheckerSpec::Custom { ref path, .. } = prep.checker_spec {
        let checker_bytes = fs::read(path)
            .map_err(|e| io_err(format!("read custom checker {}", path.display()), e))?;
        let testlib_bytes = read_effective_testlib(&prep.testlib_root, &prep.prob_dir);
        let build_sh = domjudge_build_sh("checker.cpp", "checker_bin", domjudge_cpp_std_flag(path));

        zip.add_file("output_validators/checker/checker.cpp", &checker_bytes)?;
        zip.add_file("output_validators/checker/testlib.h", &testlib_bytes)?;
        for (hdr_path, hdr_name) in &prep.helper_headers {
            let hdr_bytes = fs::read(hdr_path)
                .map_err(|e| io_err(format!("read helper header {}", hdr_path.display()), e))?;
            zip.add_file(&format!("output_validators/checker/{hdr_name}"), &hdr_bytes)?;
        }
        zip.add_file_with_mode(
            "output_validators/checker/build",
            build_sh.as_bytes(),
            0o755,
        )?;
        zip.add_file_with_mode(
            "output_validators/checker/run",
            DOMJUDGE_CHECKER_RUN_SH.as_bytes(),
            0o755,
        )?;
    }

    zip.finish()
}

fn domjudge_validation_config(spec: &CheckerSpec) -> (&'static str, Option<&'static str>) {
    match spec {
        CheckerSpec::Builtin(name) => match name.as_str() {
            "wcmp" | "ncmp" | "lcmp" => ("default", Some("case_sensitive")),
            "fcmp" => ("default", Some("space_change_sensitive case_sensitive")),
            "rcmp4" => ("default", Some("float_tolerance 1e-4")),
            "rcmp6" => ("default", Some("float_tolerance 1e-6")),
            "rcmp9" => ("default", Some("float_tolerance 1e-9")),
            "yesno" | "nyesno" => ("default", None),
            _ => ("default", Some("case_sensitive")),
        },
        CheckerSpec::Custom { .. } => ("custom", None),
    }
}

fn format_domjudge_timelimit(ms: u64) -> String {
    let secs = ms as f64 / 1000.0;
    if ms.is_multiple_of(1000) {
        format!("{}.0", ms / 1000)
    } else {
        let s = format!("{secs:.3}");
        let trimmed = s.trim_end_matches('0');
        if trimmed.ends_with('.') {
            format!("{trimmed}0")
        } else {
            trimmed.to_owned()
        }
    }
}

fn compile_problem_pdf(
    ws: &Workspace,
    engine: &mut Engine,
    prep: &PreparedExport,
) -> Result<Vec<u8>> {
    let mut book = Book::single(prep.language);
    let mut active_plugin_id: Option<String> = None;
    let mut extra_font_key: Option<String> = None;
    let mut extra_font_dirs: Vec<PathBuf> = Vec::new();
    let mut snapshot_scope: Option<SnapshotScope> = None;

    if prep.is_frozen_contest
        && let Some(cid) = prep.contest_id.as_deref()
    {
        let snap_dir = ws.resolve(&format!("contests/{cid}/snapshot"))?;
        let prefix_remaps = prep
            .contest_item
            .iter()
            .map(|item| {
                (
                    format!("/problems/{}/", prep.problem.id),
                    format!("/contests/{cid}/snapshot/{}/", item.label),
                )
            })
            .collect();
        let mut scope = SnapshotScope::new(snap_dir, prefix_remaps);
        let snap = ws.load_snapshot_template(cid);
        let snap_bundle_entry =
            snap.as_ref()
                .and_then(|s| s.entry.as_deref())
                .and_then(|entry_rel| {
                    let rel = format!("contests/{cid}/snapshot/template/{entry_rel}");
                    ws.resolve(&rel).ok().filter(|p| p.is_file()).map(|_| rel)
                });
        let snap_tpl_rel = format!("contests/{cid}/snapshot/template.typ");
        let has_snap_tpl = ws.resolve(&snap_tpl_rel).is_ok_and(|p| p.is_file());
        if let Some(bundle_rel) = snap_bundle_entry {
            book.template_name = snap
                .as_ref()
                .map(|s| s.template.clone())
                .unwrap_or_else(|| "local".to_owned());
            book.template_options = snap.as_ref().map(|s| s.options.clone()).unwrap_or_default();
            book.template_import = Some(format!("/{bundle_rel}"));
            if let Some(s) = &snap
                && !s.font_dirs.is_empty()
            {
                extra_font_key = Some(format!("contest-snap:{cid}"));
                for dir in &s.font_dirs {
                    let rel = format!("contests/{cid}/snapshot/template/{dir}");
                    if let Ok(abs) = ws.resolve(&rel)
                        && abs.is_dir()
                    {
                        extra_font_dirs.push(abs);
                    }
                }
            }
        } else if has_snap_tpl {
            book.template_name = snap
                .as_ref()
                .map(|s| s.template.clone())
                .unwrap_or_else(|| "local".to_owned());
            book.template_options = snap.as_ref().map(|s| s.options.clone()).unwrap_or_default();
            book.template_import = Some(format!("/{snap_tpl_rel}"));
        } else {
            book.template_name = "olymp-classic".to_owned();
            book.template_import = None;
            if let Ok(abs) = ws.resolve("templates/olymp-classic.typ") {
                scope
                    .extra_allowed_paths
                    .push(abs.canonicalize().unwrap_or(abs));
            }
        }
        snapshot_scope = Some(scope);
        book.preamble = ws.load_snapshot_preamble(cid);
    } else if let Some(cid) = prep.contest_id.as_deref()
        && ws.has_contest_template(cid)
    {
        book.template_name = "local".to_owned();
        book.template_import = Some(format!("/contests/{cid}/template.typ"));
        if let Some(meta) = &prep.contest_meta {
            book.show_metadata = meta.show_metadata;
            book.template_options = meta
                .template_options
                .get("local")
                .cloned()
                .unwrap_or_default();
        }
        book.preamble = ws.load_preamble();
    } else {
        if let Some(meta) = &prep.contest_meta {
            book.show_metadata = meta.show_metadata;
        }
        let contest_template = prep
            .contest_meta
            .as_ref()
            .and_then(|m| m.template.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let tpl_name = contest_template
            .map(str::to_owned)
            .or_else(|| ws.default_template())
            .unwrap_or_else(|| "olymp-classic".to_owned());
        let mut merged_opts = ws
            .workspace_template_options()
            .remove(&tpl_name)
            .unwrap_or_default();
        if let Some(c_opts) = prep
            .contest_meta
            .as_ref()
            .and_then(|m| m.template_options.get(&tpl_name))
        {
            for (k, v) in c_opts {
                merged_opts.insert(k.clone(), v.clone());
            }
        }

        if let Some((plugin_id, template_id)) = parse_plugin_template_ref(&tpl_name) {
            if let Some((mount, tpl_entry)) = engine.find_plugin_template(plugin_id, template_id) {
                book.template_name = tpl_name.clone();
                book.template_import =
                    Some(format!("/plugins/{}/{}", mount.plugin_id, tpl_entry.entry));
                book.template_options = merged_opts;
                active_plugin_id = Some(mount.plugin_id.clone());
            } else {
                // Fallback to bundled `/xcpc/olymp-classic.typ` if the plugin template is unavailable.
                book.template_name = "olymp-classic".to_owned();
                book.template_import = None;
            }
        } else if check_id(&tpl_name).is_ok() && ws.has_custom_template(&tpl_name) {
            book.template_name = tpl_name.clone();
            book.template_import = Some(format!("/templates/{tpl_name}.typ"));
            book.template_options = merged_opts;
        } else {
            // Fallback to bundled `/xcpc/olymp-classic.typ` if workspace has no custom template file.
            book.template_name = "olymp-classic".to_owned();
            book.template_import = None;
        }
        book.preamble = ws.load_preamble();
    }

    let entry = match &prep.contest_item {
        Some(item) => Entry {
            item: item.clone(),
            problem: &prep.problem,
        },
        None => Entry::single(&prep.problem),
    };

    let mut doc = xcpc_convert::statements(&book, &[entry]);
    doc.active_plugin_id = active_plugin_id;
    doc.extra_font_key = extra_font_key;
    doc.extra_font_dirs = extra_font_dirs;
    doc.snapshot_scope = snapshot_scope;
    engine.reset_files();
    let compiled = compile_document(engine, &doc, &prep.problem.id)?;

    compiled.pdf().map_err(|errs| {
        let msg = errs
            .iter()
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        PackageError::PdfCompileFailed {
            slug: prep.problem.id.clone(),
            detail: msg,
        }
    })
}

fn format_diag_location(
    file: Option<&str>,
    line: Option<usize>,
    column: Option<usize>,
    message: &str,
) -> String {
    match (file, line, column) {
        (Some(f), Some(l), Some(c)) => format!("{f}:{l}:{c}: {message}"),
        (Some(f), Some(l), None) => format!("{f}:{l}: {message}"),
        (Some(f), None, _) => format!("{f}: {message}"),
        _ => message.to_owned(),
    }
}

fn compile_document(
    engine: &mut Engine,
    doc: &Document,
    slug: &str,
) -> Result<xcpc_engine::Compiled> {
    if let Some(pid) = doc.active_plugin_id.as_deref() {
        engine.activate_plugin_fonts(Some(pid));
    } else if let Some(key) = doc.extra_font_key.as_deref()
        && !doc.extra_font_dirs.is_empty()
    {
        engine.activate_extra_font_dirs(key, &doc.extra_font_dirs);
    } else {
        engine.activate_plugin_fonts(None);
    }
    engine.set_main(&doc.source);
    engine.set_snapshot_scope(doc.snapshot_scope.clone());

    let mut result = engine.compile();
    if let Ok(ref compiled) = result
        && compiled
            .warnings
            .iter()
            .any(|w| w.message.starts_with("unknown font family:"))
        && engine.ensure_full_system_fonts()
    {
        result = engine.compile();
    }
    engine.set_snapshot_scope(None);

    match result {
        Ok(compiled) => Ok(compiled),
        Err(e) => {
            let mut details: Vec<String> = doc
                .diagnostics
                .iter()
                .filter(|d| d.error)
                .map(|d| {
                    format_diag_location(Some(&d.file), Some(d.line), Some(d.column), &d.message)
                })
                .collect();
            for d in &e.errors {
                if !d.error {
                    continue;
                }
                let (file, line, column) = if d.file.as_deref() == Some("/main.typ") {
                    match d.offset.and_then(|o| doc.map.locate(o)) {
                        Some((f, l, c)) => (Some(f), Some(l), Some(c)),
                        None => (None, None, None),
                    }
                } else {
                    (d.file.as_deref(), d.line, d.column)
                };
                details.push(format_diag_location(file, line, column, &d.message));
            }
            let detail = if details.is_empty() {
                "unknown Typst compilation error".to_owned()
            } else {
                details.join("; ")
            };
            Err(PackageError::PdfCompileFailed {
                slug: slug.to_owned(),
                detail,
            })
        }
    }
}

fn read_effective_testlib(testlib_root: &Path, prob_dir: &Path) -> Vec<u8> {
    for candidate in [prob_dir.join("testlib.h"), testlib_root.join("testlib.h")] {
        if candidate.is_file()
            && let Ok(bytes) = fs::read(&candidate)
        {
            return bytes;
        }
    }
    TESTLIB_H.as_bytes().to_vec()
}

// ---------------------------------------------------------------------------
// Hydro OJ Export
// ---------------------------------------------------------------------------

fn write_hydro_zip(
    ws: &Workspace,
    prep: &PreparedExport,
    zip_path: &Path,
    engine: &mut Engine,
) -> Result<u64> {
    let mut zip = AtomicZipWriter::create(zip_path)?;

    // 1. `problem.yaml`
    let mut prob_yaml = format!("title: {}\n", yaml_scalar(&prep.effective_meta.title));
    if !prep.effective_meta.tags.is_empty() {
        prob_yaml.push_str("tag:\n");
        for tag in &prep.effective_meta.tags {
            prob_yaml.push_str(&format!("  - {}\n", yaml_scalar(tag)));
        }
    }
    zip.add_file("problem.yaml", prob_yaml.as_bytes())?;

    // 2. Compiled PDF statement (`additional_file/problem.pdf`) + Hydro PDF embed Markdown
    let pdf_bytes = compile_problem_pdf(ws, engine, prep)?;
    zip.add_file("additional_file/problem.pdf", &pdf_bytes)?;

    let stmt_filename = match prep.language {
        Language::Chinese => "problem_zh.md",
        Language::English => "problem_en.md",
    };
    let stmt_md = "@[pdf](file://problem.pdf?noDisposition=1)\n";
    zip.add_file(stmt_filename, stmt_md.as_bytes())?;

    // 3. `testdata/config.yaml` and optional `testdata/interactor.cpp` or `testdata/checker.cpp`
    let memory_mib = prep.limits.memory_limit_kib.div_ceil(1024).max(1);
    let mut cfg = String::new();
    let grader_header_names: HashSet<&str> = if prep.grader_path.is_some() {
        prep.grader_headers
            .iter()
            .map(|(_, name)| name.as_str())
            .collect()
    } else {
        HashSet::new()
    };
    let mut needs_helper_headers = false;
    if let Some(ref inter_path) = prep.interactor_path {
        cfg.push_str(&format!(
            "type: interactive\ntime: {}ms\nmemory: {memory_mib}m\ninteractor: interactor.cpp\n",
            prep.limits.time_limit_ms
        ));
        let inter_bytes = fs::read(inter_path)
            .map_err(|e| io_err(format!("read interactor {}", inter_path.display()), e))?;
        let testlib_bytes = read_effective_testlib(&prep.testlib_root, &prep.prob_dir);
        zip.add_file("testdata/interactor.cpp", &inter_bytes)?;
        zip.add_file("testdata/testlib.h", &testlib_bytes)?;
        needs_helper_headers = true;
    } else {
        cfg.push_str(&format!(
            "type: default\ntime: {}ms\nmemory: {memory_mib}m\n",
            prep.limits.time_limit_ms
        ));
        match &prep.checker_spec {
            CheckerSpec::Builtin(name) if matches!(name.as_str(), "wcmp" | "ncmp" | "lcmp") => {
                cfg.push_str("checker_type: default\n");
            }
            CheckerSpec::Builtin(name) => {
                cfg.push_str("checker_type: testlib\nchecker: checker.cpp\n");
                let src = standard_checker_source(name).ok_or_else(|| {
                    PackageError::Unsupported(format!("unknown checker {name:?}"))
                })?;
                zip.add_file("testdata/checker.cpp", src.as_bytes())?;
            }
            CheckerSpec::Custom { path, .. } => {
                cfg.push_str("checker_type: testlib\nchecker: checker.cpp\n");
                let bytes = fs::read(path)
                    .map_err(|e| io_err(format!("read custom checker {}", path.display()), e))?;
                zip.add_file("testdata/checker.cpp", &bytes)?;
                needs_helper_headers = true;
            }
        }
    }
    if needs_helper_headers {
        for (hdr_path, hdr_name) in &prep.helper_headers {
            if grader_header_names.contains(hdr_name.as_str()) {
                continue;
            }
            let hdr_bytes = fs::read(hdr_path)
                .map_err(|e| io_err(format!("read helper header {}", hdr_path.display()), e))?;
            zip.add_file(&format!("testdata/{hdr_name}"), &hdr_bytes)?;
        }
    }

    // 3b. Optional functional grader files (`testdata/grader.cpp`, `testdata/*.{h,hpp}`,
    // `user_extra_files` in `config.yaml`, and contestant downloads in `additional_file/`).
    //
    // Standard HydroOJ copies `user_extra_files` into the compile directory without passing
    // extra `.cpp` files to `g++`. Wrapping each `testdata/` header to auto-include
    // `"grader.cpp"` once makes single-file `g++ foo.cc` compilation work out of the box,
    // while `additional_file/` preserves the original unmodified header for local debugging.
    if let Some(ref grader_path) = prep.grader_path {
        let grader_bytes = fs::read(grader_path)
            .map_err(|e| io_err(format!("read grader {}", grader_path.display()), e))?;
        zip.add_file("testdata/grader.cpp", &grader_bytes)?;

        cfg.push_str("user_extra_files:\n  - grader.cpp\n");
        for (hdr_idx, (hdr_path, hdr_name)) in prep.grader_headers.iter().enumerate() {
            let hdr_bytes = fs::read(hdr_path)
                .map_err(|e| io_err(format!("read grader header {}", hdr_path.display()), e))?;
            let judge_hdr_bytes = wrap_hydro_grader_header(&hdr_bytes, hdr_idx);
            zip.add_file(&format!("testdata/{hdr_name}"), &judge_hdr_bytes)?;
            zip.add_file(&format!("additional_file/{hdr_name}"), &hdr_bytes)?;
            cfg.push_str(&format!("  - {}\n", yaml_scalar(hdr_name)));
        }
        if let Some(ref sample_grader_path) = prep.sample_grader_path {
            let sg_bytes = fs::read(sample_grader_path).map_err(|e| {
                io_err(
                    format!("read sample grader {}", sample_grader_path.display()),
                    e,
                )
            })?;
            zip.add_file("additional_file/sample_grader.cpp", &sg_bytes)?;
        }
    }

    // 3c. Configured contestant attachments (`[[attachment]]` in `problem.toml`).
    for att in &prep.attachments {
        zip.add_file(&format!("additional_file/{}", att.export_name), &att.bytes)?;
    }

    let width = prep.tests.len().to_string().len().max(2);
    if !prep.subtasks.is_empty() {
        let id_to_idx: HashMap<&str, usize> = prep
            .subtasks
            .iter()
            .enumerate()
            .map(|(i, st)| (st.id.as_str(), i + 1))
            .collect();
        cfg.push_str("subtasks:\n");
        for st in &prep.subtasks {
            let scoring_str = match st.scoring {
                SubtaskScoring::Min => "min",
                SubtaskScoring::Sum => "sum",
            };
            cfg.push_str(&format!("  - score: {}\n", st.score));
            cfg.push_str(&format!("    type: {scoring_str}\n"));
            let dep_indices: Vec<usize> = st
                .depends
                .iter()
                .filter_map(|d| id_to_idx.get(d.as_str()).copied())
                .collect();
            if !dep_indices.is_empty() {
                cfg.push_str("    if:\n");
                for dep_idx in dep_indices {
                    cfg.push_str(&format!("      - {dep_idx}\n"));
                }
            }
            cfg.push_str("    cases:\n");
            for (i, t) in prep.tests.iter().enumerate() {
                if t.subtask.as_deref() == Some(st.id.as_str()) {
                    let idx = i + 1;
                    cfg.push_str(&format!(
                        "      - input: {idx:0width$}.in\n        output: {idx:0width$}.out\n"
                    ));
                }
            }
        }
    }

    zip.add_file("testdata/config.yaml", cfg.as_bytes())?;

    // 4. `testdata/01.in`, `testdata/01.out`, ... (all built tests: samples + secret)
    for (i, t) in prep.tests.iter().enumerate() {
        let idx = i + 1;
        zip.add_file(&format!("testdata/{idx:0width$}.in"), &t.input_bytes)?;
        zip.add_file(&format!("testdata/{idx:0width$}.out"), &t.answer_bytes)?;
    }

    zip.finish()
}

/// Wraps a `testdata/` header for HydroOJ so that compiling only the contestant's submission
/// (`g++ foo.cc -o foo`) automatically pulls in `grader.cpp` exactly once.
fn wrap_hydro_grader_header(hdr_bytes: &[u8], hdr_idx: usize) -> Vec<u8> {
    let body = hdr_bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(hdr_bytes);
    let mut out = Vec::with_capacity(body.len() + 256);
    let guard = format!("__XCPC_HYDRO_HDR_{hdr_idx}__");
    out.extend_from_slice(format!("#ifndef {guard}\n#define {guard}\n").as_bytes());
    out.extend_from_slice(body);
    if !body.is_empty() && !body.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(
        b"#endif\n\n#ifndef __XCPC_HYDRO_GRADER_INCLUDED__\n#define __XCPC_HYDRO_GRADER_INCLUDED__\n#include \"grader.cpp\"\n#endif\n",
    );
    out
}

/// Formats a YAML scalar safely (double-quoted with proper escaping if it contains special chars).
fn yaml_scalar(s: &str) -> String {
    let needs_quote = s.is_empty()
        || s.starts_with([
            ' ', '-', '?', ':', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`', '{', '}',
            '[', ']',
        ])
        || s.ends_with(' ')
        || s.contains(": ")
        || s.contains(" #")
        || s.contains('\n')
        || s.contains('"')
        || matches!(
            s.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~"
        );
    if !needs_quote {
        return s.to_owned();
    }
    let escaped = s
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs::File;
    use std::io::Read;

    use tempfile::TempDir;
    use xcpc_domain::{
        AttachmentSpec, ContestItem, ContestMeta, ExpectVerdict, Language, Limits, PackageConfig,
        ProblemMeta, SolutionSpec, TemplateKind, TemplateOptionValue, TestSpec,
    };
    use xcpc_engine::{PluginMount, PluginTemplateEntry};
    use xcpc_judge::{BuildMode, BuildOptions, build_package};
    use xcpc_storage::init_workspace;
    use zip::ZipArchive;

    use super::*;

    fn shared_test_cache_dir() -> PathBuf {
        let dir = std::env::var_os("XCPC_CACHE_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn read_zip_entries(path: &Path) -> BTreeMap<String, Vec<u8>> {
        let file = File::open(path).expect("open output zip");
        let mut archive = ZipArchive::new(file).expect("read output zip");
        let mut map = BTreeMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).expect("zip entry");
            let name = entry.name().to_owned();
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).expect("read zip bytes");
            map.insert(name, buf);
        }
        map
    }

    fn write_problem_toml(ws: &Workspace, slug: &str, meta: &ProblemMeta) {
        let text = toml::to_string_pretty(meta).expect("serialize problem.toml");
        ws.write(&format!("problems/{slug}/problem.toml"), text.as_bytes())
            .expect("write problem.toml");
    }

    #[test]
    fn frozen_contest_export_resolves_judge_assets_from_library_and_pdf_from_snapshot() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();

        // Problem A: Interactive problem + problem-local testlib.h
        let inter_slug = "frozen-inter";
        let inter_meta = ProblemMeta {
            title: "Frozen Interactive".to_owned(),
            limits: Limits {
                time: Some("1s".to_owned()),
                memory: Some("256MB".to_owned()),
                ..Default::default()
            },
            package: Some(PackageConfig {
                checker: None,
                runs: None,
            }),
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            solutions: [(
                "std".to_owned(),
                SolutionSpec {
                    main: Some(true),
                    expect: Some(ExpectVerdict::Single("AC".to_owned())),
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        write_problem_toml(&ws, inter_slug, &inter_meta);
        ws.write(
            &format!("problems/{inter_slug}/statement.en.md"),
            b"## Description\n\nFrozen interactive statement.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{inter_slug}/samples/01.in"), b"7\n")
            .unwrap();
        ws.write(&format!("problems/{inter_slug}/samples/01.ans"), b"7\n")
            .unwrap();
        ws.write(&format!("problems/{inter_slug}/tests/01.in"), b"42\n")
            .unwrap();
        let inter_testlib = format!("// LOCAL_TESTLIB_INTER\n{TESTLIB_H}");
        ws.write(
            &format!("problems/{inter_slug}/testlib.h"),
            inter_testlib.as_bytes(),
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/interactor.cpp"),
            br#"#include "testlib.h"
#include <iostream>
int main(int argc, char* argv[]) {
    registerInteraction(argc, argv);
    int x = inf.readInt();
    std::cout << x << std::endl;
    int y = ouf.readInt();
    if (x != y) quitf(_wa, "expected %d got %d", x, y);
    quitf(_ok, "ok");
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/solutions/std.cpp"),
            br#"#include <iostream>
int main() {
    int x;
    if (std::cin >> x) std::cout << x << std::endl;
    return 0;
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/validator.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "x");
    inf.readEoln();
    inf.readEof();
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/tests/validator/valid/01.in"),
            b"10\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/tests/validator/invalid/01.in"),
            b"-1\n",
        )
        .unwrap();

        // Problem B: Custom checker + problem-local testlib.h + Hydro attachment
        let chk_slug = "frozen-chk";
        let chk_meta = ProblemMeta {
            title: "Frozen Checker".to_owned(),
            limits: Limits {
                time: Some("1s".to_owned()),
                memory: Some("256MB".to_owned()),
                ..Default::default()
            },
            package: Some(PackageConfig {
                checker: Some("checker.cpp".to_owned()),
                runs: None,
            }),
            attachment: vec![AttachmentSpec {
                file: "attachments/helper.txt".to_owned(),
                name: None,
            }],
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            solutions: [(
                "std".to_owned(),
                SolutionSpec {
                    main: Some(true),
                    expect: Some(ExpectVerdict::Single("AC".to_owned())),
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        write_problem_toml(&ws, chk_slug, &chk_meta);
        ws.write(
            &format!("problems/{chk_slug}/statement.en.md"),
            b"## Description\n\nFrozen checker statement alpha.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{chk_slug}/samples/01.in"), b"1 2\n")
            .unwrap();
        ws.write(&format!("problems/{chk_slug}/samples/01.ans"), b"3\n")
            .unwrap();
        ws.write(&format!("problems/{chk_slug}/tests/01.in"), b"10 20\n")
            .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/attachments/helper.txt"),
            b"contestant helper payload\n",
        )
        .unwrap();
        let chk_testlib = format!("// LOCAL_TESTLIB_CHK\n{TESTLIB_H}");
        ws.write(
            &format!("problems/{chk_slug}/testlib.h"),
            chk_testlib.as_bytes(),
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/checker.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    int pa = ouf.readInt();
    int ja = ans.readInt();
    if (pa != ja) quitf(_wa, "mismatch");
    quitf(_ok, "ok");
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/solutions/std.cpp"),
            br#"#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/validator.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "a");
    inf.readSpace();
    inf.readInt(1, 100, "b");
    inf.readEoln();
    inf.readEof();
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/validator/valid/01.in"),
            b"1 2\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/validator/invalid/01.in"),
            b"-1 2\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/ok-01/in"),
            b"1 2\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/ok-01/out"),
            b"3\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/ok-01/ans"),
            b"3\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/wa-01/in"),
            b"1 2\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/wa-01/out"),
            b"4\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/wa-01/ans"),
            b"3\n",
        )
        .unwrap();

        // Problem C: Functional grader + header + sample_grader.cpp
        let grader_slug = "frozen-grader";
        let grader_meta = ProblemMeta {
            title: "Frozen Grader".to_owned(),
            limits: Limits {
                time: Some("1s".to_owned()),
                memory: Some("256MB".to_owned()),
                ..Default::default()
            },
            package: Some(PackageConfig {
                checker: Some("ncmp".to_owned()),
                runs: None,
            }),
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            solutions: [(
                "std".to_owned(),
                SolutionSpec {
                    main: Some(true),
                    expect: Some(ExpectVerdict::Single("AC".to_owned())),
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        write_problem_toml(&ws, grader_slug, &grader_meta);
        ws.write(
            &format!("problems/{grader_slug}/statement.en.md"),
            b"## Description\n\nFrozen grader statement.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{grader_slug}/samples/01.in"), b"3 4\n")
            .unwrap();
        ws.write(&format!("problems/{grader_slug}/samples/01.ans"), b"7\n")
            .unwrap();
        ws.write(&format!("problems/{grader_slug}/tests/01.in"), b"5 6\n")
            .unwrap();
        ws.write(
            &format!("problems/{grader_slug}/grader/solve.h"),
            b"int add_nums(int a, int b);\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{grader_slug}/grader/grader.cpp"),
            br#"#include "solve.h"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << add_nums(a, b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        let sample_grader_src = b"#include \"solve.h\"\n#include <iostream>\nint main(){ int a,b; if (std::cin>>a>>b) std::cout<<add_nums(a,b)<<\"\\n\"; return 0; }\n";
        ws.write(
            &format!("problems/{grader_slug}/grader/sample_grader.cpp"),
            sample_grader_src,
        )
        .unwrap();
        ws.write(
            &format!("problems/{grader_slug}/solutions/std.cpp"),
            br#"#include "solve.h"
int add_nums(int a, int b) { return a + b; }
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{grader_slug}/validator.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "a");
    inf.readSpace();
    inf.readInt(1, 100, "b");
    inf.readEoln();
    inf.readEof();
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{grader_slug}/tests/validator/valid/01.in"),
            b"3 4\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{grader_slug}/tests/validator/invalid/01.in"),
            b"-3 4\n",
        )
        .unwrap();

        // Build & strictly verify all three problems.
        let build_opts = BuildOptions {
            mode: BuildMode::Verify,
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        };
        for slug in [inter_slug, chk_slug, grader_slug] {
            let report =
                build_package(&ws, slug, &build_opts, None, None).expect("strict build succeeds");
            assert!(
                report.verified,
                "problem `{slug}` should be verified: {:?}",
                report.gates
            );
        }

        // Create and freeze the contest.
        let contest_id = "frozen-round";
        let contest_meta = ContestMeta {
            name: "Frozen Round".to_owned(),
            language: Language::English,
            show_metadata: true,
            problems: vec![
                ContestItem {
                    id: inter_slug.to_owned(),
                    label: "A".to_owned(),
                    ..Default::default()
                },
                ContestItem {
                    id: chk_slug.to_owned(),
                    label: "B".to_owned(),
                    ..Default::default()
                },
                ContestItem {
                    id: grader_slug.to_owned(),
                    label: "C".to_owned(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        ws.save_contest_meta(contest_id, &contest_meta).unwrap();
        ws.freeze_commit(contest_id, b"%PDF-1.4\n", None).unwrap();

        // Confirm snapshot archives all judge & attachment source files.
        assert!(
            ws.resolve(&format!("contests/{contest_id}/snapshot/A/interactor.cpp"))
                .unwrap()
                .is_file()
        );
        assert!(
            ws.resolve(&format!("contests/{contest_id}/snapshot/B/checker.cpp"))
                .unwrap()
                .is_file()
        );
        assert!(
            ws.resolve(&format!(
                "contests/{contest_id}/snapshot/B/attachments/helper.txt"
            ))
            .unwrap()
            .is_file()
        );
        assert!(
            ws.resolve(&format!(
                "contests/{contest_id}/snapshot/C/grader/grader.cpp"
            ))
            .unwrap()
            .is_file()
        );

        // Build frozen contest packages into `build/contests/<id>/<label>/`.
        let frozen_build_opts = BuildOptions {
            mode: BuildMode::Verify,
            contest: Some(contest_id.to_owned()),
            ..Default::default()
        };
        for slug in [inter_slug, chk_slug, grader_slug] {
            let rep = build_package(&ws, slug, &frozen_build_opts, None, None).unwrap();
            assert!(
                rep.ok && rep.verified,
                "frozen contest build failed for `{slug}`: {rep:?}"
            );
        }

        // Compile reference PDF of the frozen snapshot statement before editing the live statement.
        let contest = ws.load_contest(contest_id).unwrap();
        let contest_probs = ws.contest_problems(&contest).unwrap();
        let (_, ref frozen_chk_prob) = contest_probs[1];
        let mut ref_warnings = Vec::new();
        let ref_prep = prepare_export_item(
            &ws,
            frozen_chk_prob,
            Some(contest_id),
            Some(&contest.meta),
            Some(contest_probs[1].0.clone()),
            Some((
                contest_probs[1].0.apply(&frozen_chk_prob.meta),
                Language::English,
            )),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: tmp.path().join("unused"),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
            &mut ref_warnings,
        )
        .unwrap();
        let mut ref_engine = Engine::new(&FontOptions::from_env(), Some(ws.root().to_path_buf()));
        let expected_frozen_pdf = compile_problem_pdf(&ws, &mut ref_engine, &ref_prep).unwrap();

        // Edit the live statement AFTER freezing — frozen contest export must still render the snapshot!
        ws.write(
            &format!("problems/{chk_slug}/statement.en.md"),
            b"## Description\n\nPost-freeze edited statement beta with much longer text and extra content to ensure a distinct compiled PDF.\n",
        )
        .unwrap();
        let live_chk_prob = ws.load_problem(chk_slug).unwrap();
        let live_prep = prepare_export_item(
            &ws,
            &live_chk_prob,
            None,
            None,
            Some(contest_probs[1].0.clone()),
            Some((
                contest_probs[1].0.apply(&live_chk_prob.meta),
                Language::English,
            )),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: tmp.path().join("unused"),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
            &mut Vec::new(),
        )
        .unwrap();
        let live_edited_pdf = compile_problem_pdf(&ws, &mut ref_engine, &live_prep).unwrap();
        assert_ne!(
            expected_frozen_pdf, live_edited_pdf,
            "sanity check: edited live statement must compile to a different PDF"
        );

        // 1. Export frozen contest to DOMjudge.
        let dj_dir = tmp.path().join("dj-out");
        let dj_res = export_oj_package(
            &ws,
            &ExportTarget::Contest(contest_id.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: dj_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .expect("DOMjudge export of frozen contest succeeds");
        assert_eq!(dj_res.artifacts.len(), 3);

        let dj_a = read_zip_entries(&dj_dir.join(format!("A-{inter_slug}.zip")));
        assert!(dj_a.contains_key("output_validators/interactor/interactor.cpp"));
        assert!(
            String::from_utf8_lossy(&dj_a["output_validators/interactor/testlib.h"])
                .contains("LOCAL_TESTLIB_INTER"),
            "DOMjudge interactive export must package problem-local testlib.h"
        );

        let dj_b = read_zip_entries(&dj_dir.join(format!("B-{chk_slug}.zip")));
        assert!(dj_b.contains_key("output_validators/checker/checker.cpp"));
        assert!(
            String::from_utf8_lossy(&dj_b["output_validators/checker/testlib.h"])
                .contains("LOCAL_TESTLIB_CHK"),
            "DOMjudge custom checker export must package problem-local testlib.h"
        );
        assert_eq!(
            dj_b["problem.pdf"], expected_frozen_pdf,
            "DOMjudge problem.pdf must come from frozen snapshot, not post-freeze live edits"
        );
        assert!(
            dj_res
                .warnings
                .iter()
                .any(|w| w.code == "domjudge_attachments_skipped"
                    && w.message.contains("helper.txt")),
            "DOMjudge export must warn when skipping attachments: {:?}",
            dj_res.warnings
        );

        // 2. Export frozen contest to Hydro.
        let hydro_dir = tmp.path().join("hydro-out");
        let hydro_res = export_oj_package(
            &ws,
            &ExportTarget::Contest(contest_id.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: hydro_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .expect("Hydro export of frozen contest succeeds");
        assert_eq!(hydro_res.artifacts.len(), 3);

        let hydro_a = read_zip_entries(&hydro_dir.join(format!("A-{inter_slug}.zip")));
        assert!(hydro_a.contains_key("testdata/interactor.cpp"));
        assert!(
            String::from_utf8_lossy(&hydro_a["testdata/testlib.h"]).contains("LOCAL_TESTLIB_INTER"),
            "Hydro interactive export must package problem-local testlib.h"
        );

        let hydro_b = read_zip_entries(&hydro_dir.join(format!("B-{chk_slug}.zip")));
        assert!(hydro_b.contains_key("testdata/checker.cpp"));
        assert_eq!(
            hydro_b["additional_file/helper.txt"],
            b"contestant helper payload\n"
        );
        assert_eq!(
            hydro_b["additional_file/problem.pdf"], expected_frozen_pdf,
            "Hydro problem.pdf must come from frozen snapshot"
        );

        let hydro_c = read_zip_entries(&hydro_dir.join(format!("C-{grader_slug}.zip")));
        assert!(hydro_c.contains_key("testdata/grader.cpp"));
        assert!(
            String::from_utf8_lossy(&hydro_c["testdata/solve.h"])
                .contains("#include \"grader.cpp\"")
        );
        assert_eq!(
            hydro_c["additional_file/solve.h"],
            b"int add_nums(int a, int b);\n"
        );
        assert_eq!(
            hydro_c["additional_file/sample_grader.cpp"],
            sample_grader_src
        );
    }

    #[test]
    fn domjudge_export_warns_when_attachments_are_skipped() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let slug = "att-warn-prob";

        let meta = ProblemMeta {
            title: "Attachment Warning".to_owned(),
            limits: Limits {
                time: Some("1s".to_owned()),
                memory: Some("256MB".to_owned()),
                ..Default::default()
            },
            package: Some(PackageConfig {
                checker: Some("ncmp".to_owned()),
                runs: None,
            }),
            attachment: vec![
                AttachmentSpec {
                    file: "attachments/guide.txt".to_owned(),
                    name: None,
                },
                AttachmentSpec {
                    file: "attachments/tools/run.py".to_owned(),
                    name: Some("runner.py".to_owned()),
                },
            ],
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            solutions: [(
                "std".to_owned(),
                SolutionSpec {
                    main: Some(true),
                    expect: Some(ExpectVerdict::Single("AC".to_owned())),
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        write_problem_toml(&ws, slug, &meta);
        ws.write(
            &format!("problems/{slug}/statement.en.md"),
            b"## Description\n\nSimple.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{slug}/samples/01.in"), b"1\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/samples/01.ans"), b"1\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/01.in"), b"2\n")
            .unwrap();
        ws.write(
            &format!("problems/{slug}/attachments/guide.txt"),
            b"readme\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/attachments/tools/run.py"),
            b"print(1)\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/solutions/std.cpp"),
            b"#include <iostream>\nint main(){int x;std::cin>>x;std::cout<<x<<\"\\n\";}\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/validator.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "x");
    inf.readEoln();
    inf.readEof();
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/tests/validator/valid/01.in"),
            b"5\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/tests/validator/invalid/01.in"),
            b"-5\n",
        )
        .unwrap();

        let report = build_package(
            &ws,
            slug,
            &BuildOptions {
                mode: BuildMode::Verify,
                cache_dir: Some(shared_test_cache_dir()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(report.verified, "gates: {:?}", report.gates);

        let dj_zip = tmp.path().join("dj.zip");
        let dj_res = export_oj_package(
            &ws,
            &ExportTarget::Problem(slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: dj_zip,
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();

        let att_warn = dj_res
            .warnings
            .iter()
            .find(|w| w.code == "domjudge_attachments_skipped")
            .expect("expected domjudge_attachments_skipped warning");
        assert!(att_warn.message.contains("guide.txt"));
        assert!(att_warn.message.contains("runner.py"));

        let hydro_zip = tmp.path().join("hydro.zip");
        let hydro_res = export_oj_package(
            &ws,
            &ExportTarget::Problem(slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: hydro_zip.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        assert!(
            !hydro_res
                .warnings
                .iter()
                .any(|w| w.code == "domjudge_attachments_skipped")
        );
        let hydro_entries = read_zip_entries(&hydro_zip);
        assert_eq!(hydro_entries["additional_file/guide.txt"], b"readme\n");
        assert_eq!(hydro_entries["additional_file/runner.py"], b"print(1)\n");
    }

    fn list_zip_entry_names(path: &Path) -> Vec<String> {
        let file = File::open(path).expect("open output zip");
        let mut archive = ZipArchive::new(file).expect("read output zip");
        (0..archive.len())
            .map(|i| archive.by_index(i).expect("zip entry").name().to_owned())
            .collect()
    }

    #[test]
    fn domjudge_dynamic_std_flag_interactor_test_ans_and_helper_headers() {
        // Direct unit assertions on C++ standard flag detection.
        assert_eq!(
            domjudge_cpp_std_flag(Path::new("checker.17.cpp")),
            "-std=c++17"
        );
        assert_eq!(
            domjudge_cpp_std_flag(Path::new("checker.20.cpp")),
            "-std=c++20"
        );
        assert_eq!(
            domjudge_cpp_std_flag(Path::new("checker.23.cpp")),
            "-std=c++23"
        );
        assert_eq!(
            domjudge_cpp_std_flag(Path::new("checker.cpp")),
            "-std=c++20"
        );
        assert_eq!(
            domjudge_cpp_std_flag(Path::new("interactor.23.cpp")),
            "-std=c++23"
        );
        assert_eq!(
            domjudge_cpp_std_flag(Path::new("unknown.txt")),
            "-std=c++20"
        );

        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();

        // Problem A: Interactive problem with `interactor.23.cpp` + problem-root helper headers.
        let inter_slug = "cpp23-inter";
        let inter_meta = ProblemMeta {
            title: "C++23 Interactive".to_owned(),
            limits: Limits {
                time: Some("1s".to_owned()),
                memory: Some("256MB".to_owned()),
                ..Default::default()
            },
            package: Some(PackageConfig {
                checker: None,
                runs: None,
            }),
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            solutions: [(
                "std".to_owned(),
                SolutionSpec {
                    main: Some(true),
                    expect: Some(ExpectVerdict::Single("AC".to_owned())),
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        write_problem_toml(&ws, inter_slug, &inter_meta);
        ws.write(
            &format!("problems/{inter_slug}/statement.en.md"),
            b"## Description\n\nInteractive C++23 problem.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{inter_slug}/samples/01.in"), b"7\n")
            .unwrap();
        ws.write(&format!("problems/{inter_slug}/samples/01.ans"), b"7\n")
            .unwrap();
        ws.write(&format!("problems/{inter_slug}/tests/01.in"), b"42\n")
            .unwrap();
        let inter_testlib = format!("// CUSTOM_INTER_TESTLIB\n{TESTLIB_H}");
        ws.write(
            &format!("problems/{inter_slug}/testlib.h"),
            inter_testlib.as_bytes(),
        )
        .unwrap();
        let helper_h = b"#pragma once\ninline int double_val(int x) { return x * 2; }\n";
        let extra_hpp = b"#pragma once\ninline int half_val(int x) { return x / 2; }\n";
        ws.write(&format!("problems/{inter_slug}/helper.h"), helper_h)
            .unwrap();
        ws.write(&format!("problems/{inter_slug}/extra.hpp"), extra_hpp)
            .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/interactor.23.cpp"),
            br#"#include "testlib.h"
#include "helper.h"
#include "extra.hpp"
#include <iostream>
int main(int argc, char* argv[]) {
    registerInteraction(argc, argv);
    int x = inf.readInt();
    std::cout << half_val(double_val(x)) << std::endl;
    int y = ouf.readInt();
    if (x != y) quitf(_wa, "expected %d got %d", x, y);
    quitf(_ok, "ok");
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/solutions/std.cpp"),
            br#"#include <iostream>
int main() {
    int x;
    if (std::cin >> x) std::cout << x << std::endl;
    return 0;
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/validator.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "x");
    inf.readEoln();
    inf.readEof();
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/tests/validator/valid/01.in"),
            b"10\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{inter_slug}/tests/validator/invalid/01.in"),
            b"-1\n",
        )
        .unwrap();

        // Problem B: Custom `checker.17.cpp` + problem-root headers (`check_util.hh`, `more.hxx`,
        // and `solve.h` colliding with `grader/solve.h`) + functional grader.
        let chk_slug = "cpp17-chk-grader";
        let chk_meta = ProblemMeta {
            title: "C++17 Checker Grader".to_owned(),
            limits: Limits {
                time: Some("1s".to_owned()),
                memory: Some("256MB".to_owned()),
                ..Default::default()
            },
            package: Some(PackageConfig {
                checker: Some("checker.17.cpp".to_owned()),
                runs: None,
            }),
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            solutions: [(
                "std".to_owned(),
                SolutionSpec {
                    main: Some(true),
                    expect: Some(ExpectVerdict::Single("AC".to_owned())),
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        write_problem_toml(&ws, chk_slug, &chk_meta);
        ws.write(
            &format!("problems/{chk_slug}/statement.en.md"),
            b"## Description\n\nChecker with helper headers and grader.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{chk_slug}/samples/01.in"), b"3 4\n")
            .unwrap();
        ws.write(&format!("problems/{chk_slug}/samples/01.ans"), b"7\n")
            .unwrap();
        ws.write(&format!("problems/{chk_slug}/tests/01.in"), b"5 6\n")
            .unwrap();
        let check_util_hh = b"#pragma once\ninline bool eq_int(int a, int b) { return a == b; }\n";
        let more_hxx = b"#pragma once\ninline int id_int(int a) { return a; }\n";
        let root_solve_h =
            b"// problem-root solve.h (must not overwrite wrapped Hydro grader header)\n";
        ws.write(&format!("problems/{chk_slug}/check_util.hh"), check_util_hh)
            .unwrap();
        ws.write(&format!("problems/{chk_slug}/more.hxx"), more_hxx)
            .unwrap();
        ws.write(&format!("problems/{chk_slug}/solve.h"), root_solve_h)
            .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/checker.17.cpp"),
            br#"#include "testlib.h"
#include "check_util.hh"
#include "more.hxx"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    int pa = id_int(ouf.readInt());
    int ja = id_int(ans.readInt());
    if (!eq_int(pa, ja)) quitf(_wa, "mismatch");
    quitf(_ok, "ok");
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/grader/solve.h"),
            b"int add_nums(int a, int b);\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/grader/grader.cpp"),
            br#"#include "solve.h"
#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << add_nums(a, b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/solutions/std.cpp"),
            br#"#include "solve.h"
int add_nums(int a, int b) { return a + b; }
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/validator.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "a");
    inf.readSpace();
    inf.readInt(1, 100, "b");
    inf.readEoln();
    inf.readEof();
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/validator/valid/01.in"),
            b"3 4\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/validator/invalid/01.in"),
            b"-3 4\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/ok-01/in"),
            b"3 4\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/ok-01/out"),
            b"7\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/ok-01/ans"),
            b"7\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/wa-01/in"),
            b"3 4\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/wa-01/out"),
            b"8\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{chk_slug}/tests/checker/wa-01/ans"),
            b"7\n",
        )
        .unwrap();

        let build_opts = BuildOptions {
            mode: BuildMode::Verify,
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        };
        for slug in [inter_slug, chk_slug] {
            let report = build_package(&ws, slug, &build_opts, None, None).unwrap();
            assert!(
                report.verified,
                "problem `{slug}` must be verified: {:?}",
                report.gates
            );
        }

        let assert_inter_domjudge = |zip_path: &Path| {
            let entries = read_zip_entries(zip_path);
            let build_sh = String::from_utf8_lossy(&entries["output_validators/interactor/build"]);
            assert!(
                build_sh.contains("-std=c++23"),
                "expected -std=c++23 in interactor build script, got:\n{build_sh}"
            );
            assert!(!build_sh.contains("-std=c++20"));
            let run_sh = String::from_utf8_lossy(&entries["output_validators/interactor/run"]);
            assert!(
                run_sh.contains("\"$DIR/interactor_bin\" \"$TEST_IN\" \"$TEAM_OUT\" \"$TEST_ANS\""),
                "expected $TEST_ANS in interactor run script, got:\n{run_sh}"
            );
            assert_eq!(entries["output_validators/interactor/helper.h"], helper_h);
            assert_eq!(entries["output_validators/interactor/extra.hpp"], extra_hpp);
            assert!(
                String::from_utf8_lossy(&entries["output_validators/interactor/testlib.h"])
                    .contains("CUSTOM_INTER_TESTLIB")
            );
            let names = list_zip_entry_names(zip_path);
            assert_eq!(
                names
                    .iter()
                    .filter(|n| n.as_str() == "output_validators/interactor/testlib.h")
                    .count(),
                1,
                "testlib.h must not be duplicated"
            );
        };

        let assert_inter_hydro = |zip_path: &Path| {
            let entries = read_zip_entries(zip_path);
            assert_eq!(entries["testdata/helper.h"], helper_h);
            assert_eq!(entries["testdata/extra.hpp"], extra_hpp);
            assert!(
                String::from_utf8_lossy(&entries["testdata/testlib.h"])
                    .contains("CUSTOM_INTER_TESTLIB")
            );
            let names = list_zip_entry_names(zip_path);
            assert_eq!(
                names
                    .iter()
                    .filter(|n| n.as_str() == "testdata/testlib.h")
                    .count(),
                1,
                "testdata/testlib.h must not be duplicated"
            );
        };

        let assert_chk_domjudge = |zip_path: &Path| {
            let entries = read_zip_entries(zip_path);
            let build_sh = String::from_utf8_lossy(&entries["output_validators/checker/build"]);
            assert!(
                build_sh.contains("-std=c++17"),
                "expected -std=c++17 in checker build script, got:\n{build_sh}"
            );
            assert_eq!(
                entries["output_validators/checker/check_util.hh"],
                check_util_hh
            );
            assert_eq!(entries["output_validators/checker/more.hxx"], more_hxx);
            assert_eq!(entries["output_validators/checker/solve.h"], root_solve_h);
        };

        let assert_chk_hydro = |zip_path: &Path| {
            let entries = read_zip_entries(zip_path);
            assert_eq!(entries["testdata/check_util.hh"], check_util_hh);
            assert_eq!(entries["testdata/more.hxx"], more_hxx);
            let wrapped_solve = String::from_utf8_lossy(&entries["testdata/solve.h"]);
            assert!(
                wrapped_solve.contains("#include \"grader.cpp\""),
                "wrapped Hydro grader header must not be overwritten by problem-root solve.h"
            );
            let names = list_zip_entry_names(zip_path);
            assert_eq!(
                names
                    .iter()
                    .filter(|n| n.as_str() == "testdata/solve.h")
                    .count(),
                1,
                "testdata/solve.h must not be duplicated"
            );
        };

        // 1. Single-problem exports (DOMjudge + Hydro).
        let single_inter_dj = tmp.path().join("single-inter-dj.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem(inter_slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: single_inter_dj.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        assert_inter_domjudge(&single_inter_dj);

        let single_inter_hydro = tmp.path().join("single-inter-hydro.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem(inter_slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: single_inter_hydro.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        assert_inter_hydro(&single_inter_hydro);

        let single_chk_dj = tmp.path().join("single-chk-dj.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem(chk_slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: single_chk_dj.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        assert_chk_domjudge(&single_chk_dj);

        let single_chk_hydro = tmp.path().join("single-chk-hydro.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem(chk_slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: single_chk_hydro.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        assert_chk_hydro(&single_chk_hydro);

        // 2. Unfrozen contest exports (DOMjudge + Hydro).
        let contest_id = "unfrozen-validators";
        let contest_meta = ContestMeta {
            name: "Unfrozen Validators".to_owned(),
            language: Language::English,
            show_metadata: true,
            problems: vec![
                ContestItem {
                    id: inter_slug.to_owned(),
                    label: "A".to_owned(),
                    ..Default::default()
                },
                ContestItem {
                    id: chk_slug.to_owned(),
                    label: "B".to_owned(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        ws.save_contest_meta(contest_id, &contest_meta).unwrap();

        for slug in [inter_slug, chk_slug] {
            let report = build_package(
                &ws,
                slug,
                &BuildOptions {
                    mode: BuildMode::Verify,
                    contest: Some(contest_id.to_owned()),
                    cache_dir: Some(shared_test_cache_dir()),
                    ..Default::default()
                },
                None,
                None,
            )
            .unwrap();
            assert!(
                report.verified,
                "contest build failed for {slug}: {:?}",
                report.gates
            );
        }

        let contest_dj_dir = tmp.path().join("contest-dj");
        export_oj_package(
            &ws,
            &ExportTarget::Contest(contest_id.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: contest_dj_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        assert_inter_domjudge(&contest_dj_dir.join(format!("A-{inter_slug}.zip")));
        assert_chk_domjudge(&contest_dj_dir.join(format!("B-{chk_slug}.zip")));

        let contest_hydro_dir = tmp.path().join("contest-hydro");
        export_oj_package(
            &ws,
            &ExportTarget::Contest(contest_id.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: contest_hydro_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        assert_inter_hydro(&contest_hydro_dir.join(format!("A-{inter_slug}.zip")));
        assert_chk_hydro(&contest_hydro_dir.join(format!("B-{chk_slug}.zip")));
    }

    #[test]
    fn unfrozen_contest_and_plugin_templates_used_for_problem_pdf() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let slug = "tpl-prob";

        let meta = ProblemMeta {
            title: "Template PDF Problem".to_owned(),
            limits: Limits {
                time: Some("1s".to_owned()),
                memory: Some("256MB".to_owned()),
                ..Default::default()
            },
            package: Some(PackageConfig {
                checker: Some("ncmp".to_owned()),
                runs: None,
            }),
            test: vec![TestSpec {
                file: Some("tests/01.in".to_owned()),
                ..Default::default()
            }],
            solutions: [(
                "std".to_owned(),
                SolutionSpec {
                    main: Some(true),
                    expect: Some(ExpectVerdict::Single("AC".to_owned())),
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        write_problem_toml(&ws, slug, &meta);
        ws.write(
            &format!("problems/{slug}/statement.en.md"),
            b"## Description\n\nOutput the input integer.\n",
        )
        .unwrap();
        ws.write(&format!("problems/{slug}/samples/01.in"), b"1\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/samples/01.ans"), b"1\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/01.in"), b"2\n")
            .unwrap();
        ws.write(
            &format!("problems/{slug}/solutions/std.cpp"),
            b"#include <iostream>\nint main(){int x;std::cin>>x;std::cout<<x<<\"\\n\";}\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/validator.cpp"),
            br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "x");
    inf.readEoln();
    inf.readEof();
}
"#,
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/tests/validator/valid/01.in"),
            b"5\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/tests/validator/invalid/01.in"),
            b"-5\n",
        )
        .unwrap();

        let report = build_package(
            &ws,
            slug,
            &BuildOptions {
                mode: BuildMode::Verify,
                cache_dir: Some(shared_test_cache_dir()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(report.verified, "gates: {:?}", report.gates);

        // Baseline single-problem PDF with default `olymp-classic`.
        let baseline_zip = tmp.path().join("baseline.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem(slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: baseline_zip.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        let baseline_pdf = read_zip_entries(&baseline_zip)["problem.pdf"].clone();
        assert!(baseline_pdf.starts_with(b"%PDF-"));

        // Install a workspace custom template that renders `doc.options.at("banner")`.
        ws.write(
            "templates/custom-tpl.typ",
            br#"#let render(doc) = {
  let banner = doc.options.at("banner", default: "NONE")
  for p in doc.problems {
    [#metadata((label: p.label)) <xcpc-problem>]
    [= CUSTOM TEMPLATE (#banner) - #p.title]
    p.body
  }
}
"#,
        )
        .unwrap();

        // 1. Unfrozen contest using `contest.meta.template` + `contest.meta.template_options`.
        let cid = "tpl-contest";
        let mut c_meta = ContestMeta {
            name: "Template Contest".to_owned(),
            language: Language::English,
            show_metadata: true,
            template: Some("custom-tpl".to_owned()),
            template_options: [(
                "custom-tpl".to_owned(),
                [(
                    "banner".to_owned(),
                    TemplateOptionValue::String("ALPHA-BANNER".to_owned()),
                )]
                .into_iter()
                .collect(),
            )]
            .into_iter()
            .collect(),
            problems: vec![ContestItem {
                id: slug.to_owned(),
                label: "A".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        };
        ws.save_contest_meta(cid, &c_meta).unwrap();

        let contest_report = build_package(
            &ws,
            slug,
            &BuildOptions {
                mode: BuildMode::Verify,
                contest: Some(cid.to_owned()),
                cache_dir: Some(shared_test_cache_dir()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(contest_report.verified, "gates: {:?}", contest_report.gates);

        let custom_alpha_dir = tmp.path().join("contest-custom-alpha");
        export_oj_package(
            &ws,
            &ExportTarget::Contest(cid.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: custom_alpha_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        let custom_alpha_pdf =
            read_zip_entries(&custom_alpha_dir.join(format!("A-{slug}.zip")))["problem.pdf"]
                .clone();
        assert_ne!(
            custom_alpha_pdf, baseline_pdf,
            "unfrozen contest `contest.meta.template` must not fall back to olymp-classic"
        );

        // Updating `contest.meta.template_options` must change the rendered PDF.
        c_meta.template_options.insert(
            "custom-tpl".to_owned(),
            [(
                "banner".to_owned(),
                TemplateOptionValue::String("BETA-BANNER-EXTRA-LONG-OPTION-VALUE".to_owned()),
            )]
            .into_iter()
            .collect(),
        );
        ws.save_contest_meta(cid, &c_meta).unwrap();

        let custom_beta_dir = tmp.path().join("contest-custom-beta");
        export_oj_package(
            &ws,
            &ExportTarget::Contest(cid.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: custom_beta_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        let custom_beta_pdf = read_zip_entries(&custom_beta_dir.join(format!("A-{slug}.zip")))
            ["additional_file/problem.pdf"]
            .clone();
        assert_ne!(
            custom_beta_pdf, custom_alpha_pdf,
            "changing `contest.meta.template_options` must affect exported problem.pdf"
        );

        // 2. Unfrozen contest with detached `contests/<cid>/template.typ` + `local` options.
        ws.write(
            &format!("contests/{cid}/template.typ"),
            br#"#let render(doc) = {
  let tag = doc.options.at("tag", default: "DETACHED")
  for p in doc.problems {
    [#metadata((label: p.label)) <xcpc-problem>]
    [= DETACHED LOCAL TEMPLATE (#tag) - #p.title]
    p.body
  }
}
"#,
        )
        .unwrap();
        c_meta.template_options.insert(
            "local".to_owned(),
            [(
                "tag".to_owned(),
                TemplateOptionValue::String("LOCAL-ONE".to_owned()),
            )]
            .into_iter()
            .collect(),
        );
        ws.save_contest_meta(cid, &c_meta).unwrap();

        let detached_dir = tmp.path().join("contest-detached");
        export_oj_package(
            &ws,
            &ExportTarget::Contest(cid.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: detached_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();
        let detached_pdf =
            read_zip_entries(&detached_dir.join(format!("A-{slug}.zip")))["problem.pdf"].clone();
        assert_ne!(detached_pdf, baseline_pdf);
        assert_ne!(
            detached_pdf, custom_alpha_pdf,
            "detached `contests/<cid>/template.typ` must take precedence over `contest.meta.template`"
        );

        // Remove detached template before testing plugin template.
        fs::remove_file(ws.resolve(&format!("contests/{cid}/template.typ")).unwrap()).unwrap();

        // 3. Plugin template mounted via `ExportOjOptions.plugin_mounts` (contest + single problem).
        let plugin_root = tmp.path().join("demo-plugin");
        fs::create_dir_all(plugin_root.join("templates")).unwrap();
        fs::write(
            plugin_root.join("templates/modern.typ"),
            br#"#let render(doc) = {
  let edition = doc.options.at("edition", default: "PLUGIN-DEFAULT")
  for p in doc.problems {
    [#metadata((label: p.label)) <xcpc-problem>]
    [= PLUGIN MODERN TEMPLATE (#edition) - #p.title]
    p.body
  }
}
"#,
        )
        .unwrap();
        let mount = PluginMount {
            plugin_id: "demo-pack".to_owned(),
            plugin_name: "Demo Pack".to_owned(),
            version: "1.0.0".to_owned(),
            root: plugin_root,
            font_dirs: Vec::new(),
            templates: vec![PluginTemplateEntry {
                id: "modern".to_owned(),
                entry: "templates/modern.typ".to_owned(),
                kind: Some(TemplateKind::Statement),
                name: Some("Modern".to_owned()),
                description: None,
            }],
        };

        c_meta.template = Some("plugin:demo-pack/modern".to_owned());
        c_meta.template_options.insert(
            "plugin:demo-pack/modern".to_owned(),
            [(
                "edition".to_owned(),
                TemplateOptionValue::String("CONTEST-EDITION".to_owned()),
            )]
            .into_iter()
            .collect(),
        );
        ws.save_contest_meta(cid, &c_meta).unwrap();

        let contest_plugin_dir = tmp.path().join("contest-plugin");
        export_oj_package(
            &ws,
            &ExportTarget::Contest(cid.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Domjudge,
                output_path: contest_plugin_dir.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: vec![mount.clone()],
            },
        )
        .unwrap();
        let contest_plugin_pdf =
            read_zip_entries(&contest_plugin_dir.join(format!("A-{slug}.zip")))["problem.pdf"]
                .clone();
        assert_ne!(
            contest_plugin_pdf, baseline_pdf,
            "unfrozen contest `plugin:` template must render using mounted plugin template"
        );
        assert_ne!(contest_plugin_pdf, custom_alpha_pdf);

        // Single-problem export using workspace default `plugin:` template.
        ws.write(
            "workspace.toml",
            b"template = \"plugin:demo-pack/modern\"\n",
        )
        .unwrap();
        let single_plugin_zip = tmp.path().join("single-plugin.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem(slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: single_plugin_zip.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: vec![mount],
            },
        )
        .unwrap();
        let single_plugin_pdf =
            read_zip_entries(&single_plugin_zip)["additional_file/problem.pdf"].clone();
        assert_ne!(
            single_plugin_pdf, baseline_pdf,
            "single-problem export with workspace `plugin:` template must render using mounted plugin template"
        );
        assert_ne!(
            single_plugin_pdf, contest_plugin_pdf,
            "contest template_options should distinguish contest plugin PDF from single-problem plugin PDF"
        );
    }
}
