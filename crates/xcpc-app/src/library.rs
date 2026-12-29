//! Headless problem library, group, and contest orchestration workflows shared across
//! CLI and desktop shells.

use std::path::Path;

use xcpc_convert::publish::{self, FreezeOutcome};
use xcpc_domain::{
    AuditFailOn, BatchReport, CheckStage, ContestMeta, ContestMetaPatch, DeleteGroupReport,
    Difficulty, GroupSummary, OverridePatch, Problem, ProblemSource, RenameGroupReport,
    UnfreezeProblemDiff,
};
use xcpc_engine::FontOptions;
use xcpc_judge::{ContestAuditReport, ExternalContestReport, ExternalRunOptions, JudgeError};
use xcpc_storage::{Contest, CreateProblemOptions, Workspace};
use xcpc_sync::{ResolvedProblemUrl, SyncEngine, SyncError};

/// Outcome of [`create_problem_from_url`].
pub struct FromUrlOutcome {
    pub already_exists: bool,
    pub problem: Problem,
    pub resolved: ResolvedProblemUrl,
}

/// Error returned by [`create_problem_from_url`].
#[derive(Debug)]
pub enum FromUrlError {
    Storage(xcpc_storage::Error),
    Sync(SyncError),
    UnsupportedUrl(String),
}

impl From<xcpc_storage::Error> for FromUrlError {
    fn from(e: xcpc_storage::Error) -> Self {
        Self::Storage(e)
    }
}

impl From<SyncError> for FromUrlError {
    fn from(e: SyncError) -> Self {
        Self::Sync(e)
    }
}

// ── Groups ──────────────────────────────────────────────────────────────────

pub fn list_groups(ws: &Workspace) -> Result<(Vec<GroupSummary>, usize), xcpc_storage::Error> {
    ws.list_groups()
}

pub fn create_group(ws: &Workspace, name: &str) -> Result<String, xcpc_storage::Error> {
    ws.create_group(name)
}

pub fn rename_group(
    ws: &Workspace,
    old_name: &str,
    new_name: &str,
) -> Result<RenameGroupReport, xcpc_storage::Error> {
    ws.rename_group(old_name, new_name)
}

pub fn delete_group(ws: &Workspace, name: &str) -> Result<DeleteGroupReport, xcpc_storage::Error> {
    ws.delete_group(name)
}

pub fn reorder_groups(
    ws: &Workspace,
    order: &[String],
) -> Result<Vec<String>, xcpc_storage::Error> {
    ws.reorder_groups(order)
}

// ── Problems ────────────────────────────────────────────────────────────────

pub fn duplicate_problem(
    ws: &Workspace,
    source_id: &str,
    new_id: &str,
    title: Option<&str>,
) -> Result<Problem, xcpc_storage::Error> {
    ws.duplicate_problem(source_id, new_id, title)
}

pub fn batch_set_group(
    ws: &Workspace,
    ids: &[String],
    group: Option<&str>,
) -> Result<BatchReport, xcpc_storage::Error> {
    ws.batch_set_group(ids, group)
}

pub fn batch_edit_tags(
    ws: &Workspace,
    ids: &[String],
    add: &[String],
    remove: &[String],
) -> Result<BatchReport, xcpc_storage::Error> {
    ws.batch_edit_tags(ids, add, remove)
}

pub fn batch_set_difficulty(
    ws: &Workspace,
    ids: &[String],
    difficulty: Option<Difficulty>,
) -> Result<BatchReport, xcpc_storage::Error> {
    ws.batch_set_difficulty(ids, difficulty)
}

pub fn batch_delete_problems(
    ws: &Workspace,
    ids: &[String],
) -> Result<BatchReport, xcpc_storage::Error> {
    ws.batch_delete_problems(ids)
}

/// Resolves an OJ problem URL via enabled `oj_source` plugins and either returns the
/// existing library problem matching that source or creates a new one.
pub fn create_problem_from_url(
    ws: &Workspace,
    data_dir: &Path,
    url: &str,
    id: Option<&str>,
    title: Option<&str>,
) -> Result<FromUrlOutcome, FromUrlError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let engine = SyncEngine::default_for_data_dir(data_dir.to_path_buf());
    let Some(resolved) = engine.resolve_problem_url(url)? else {
        return Err(FromUrlError::UnsupportedUrl(url.to_owned()));
    };

    if let Some(existing_id) =
        ws.find_problem_by_source(&resolved.platform, &resolved.problem_key)?
    {
        let existing = ws.load_problem(&existing_id)?;
        return Ok(FromUrlOutcome {
            already_exists: true,
            problem: existing,
            resolved,
        });
    }

    let slug = id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&resolved.suggested_slug);
    let final_title = title
        .or(resolved.title.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{} {}", resolved.platform, resolved.problem_key));
    let opts = CreateProblemOptions {
        sources: vec![ProblemSource {
            platform: resolved.platform.clone(),
            id: resolved.problem_key.clone(),
            url: Some(resolved.url.clone()),
            difficulty: resolved.raw_rating.map(|r| r.to_string()),
        }],
        tags: resolved.tags.clone(),
        difficulty: None,
    };
    let created = ws.create_problem_with_options(slug, &final_title, &opts)?;
    Ok(FromUrlOutcome {
        already_exists: false,
        problem: created,
        resolved,
    })
}

// ── Contests ────────────────────────────────────────────────────────────────

pub fn compose_contest(
    ws: &Workspace,
    id: &str,
    problems: &[String],
    patch: Option<&ContestMetaPatch>,
) -> Result<Contest, xcpc_storage::Error> {
    ws.compose_contest(id, problems, patch)
}

pub fn set_contest_override(
    ws: &Workspace,
    contest: &str,
    label: &str,
    patch: &OverridePatch,
) -> Result<Contest, xcpc_storage::Error> {
    ws.set_override(contest, label, patch)
}

pub fn freeze_contest(
    ws: &Workspace,
    font_opts: &FontOptions,
    id: &str,
    stage: CheckStage,
) -> Result<FreezeOutcome, xcpc_storage::Error> {
    let mut engine = crate::publish::engine_with_plugins(ws, font_opts);
    publish::freeze_contest_with_stage(ws, &mut engine, id, stage)
}

pub fn unfreeze_diff(
    ws: &Workspace,
    id: &str,
) -> Result<Vec<UnfreezeProblemDiff>, xcpc_storage::Error> {
    ws.unfreeze_diff(id)
}

pub fn unfreeze_contest(ws: &Workspace, id: &str) -> Result<Contest, xcpc_storage::Error> {
    ws.unfreeze_contest(id)
}

pub fn set_contest_archived(
    ws: &Workspace,
    id: &str,
    archived: bool,
) -> Result<ContestMeta, xcpc_storage::Error> {
    ws.set_contest_archived(id, archived)
}

pub fn audit_contest(
    ws: &Workspace,
    id: &str,
    fail_on_override: Option<AuditFailOn>,
) -> Result<ContestAuditReport, JudgeError> {
    crate::views::audit_contest_with_lint(ws, id, fail_on_override)
}

pub fn render_contest_audit_markdown(report: &ContestAuditReport) -> String {
    xcpc_judge::render_contest_audit_markdown(report)
}

pub fn verify_external_contest(
    ws: &Workspace,
    id: &str,
    path: &Path,
    opts: &ExternalRunOptions,
) -> Result<ExternalContestReport, JudgeError> {
    if opts.auto_build && ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_judge::run_external_solutions_for_contest(ws, id, path, opts, None)
}

pub fn render_external_contest_markdown(report: &ExternalContestReport) -> String {
    xcpc_judge::render_external_contest_markdown(report)
}
