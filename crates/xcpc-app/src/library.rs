//! Headless problem library, group, and contest orchestration workflows shared across
//! CLI and desktop shells.

use std::collections::BTreeMap;
use std::path::Path;

use crate::types::{CreateProblemFromUrlResultJs, ResolvedProblemUrlJs, difficulty_from_js};

use xcpc_convert::publish::{self, FreezeOutcome};
use xcpc_domain::{
    AuditFailOn, BatchReport, CheckStage, ContestMeta, ContestMetaPatch, DeleteGroupReport,
    Difficulty, GroupSummary, OverridePatch, Patch, Problem, ProblemMeta, ProblemMetaPatch,
    ProblemSource, RenameGroupReport, TemplateOptionsPatch, UnfreezeProblemDiff,
};
use xcpc_engine::{Engine, FontOptions};
use xcpc_judge::{ContestAuditReport, ExternalContestReport, ExternalRunOptions, JudgeError};
use xcpc_storage::{Contest, CreateProblemOptions, Workspace};
use xcpc_sync::{
    IngestProblemRequest, IngestProblemResult, ResolvedProblemUrl, SyncEngine, SyncError,
};

/// Outcome of [`write_problem_files`], including optional draft-stage lint findings.
pub struct WriteProblemOutcome {
    pub hashes: BTreeMap<String, String>,
    pub warnings: Vec<xcpc_lint::Finding>,
}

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

pub fn batch_update_problems(
    ws: &Workspace,
    ids: &[String],
    group: &Patch<String>,
    tags_add: &[String],
    tags_remove: &[String],
    difficulty: &Patch<Difficulty>,
) -> Result<BatchReport, xcpc_storage::Error> {
    ws.batch_update_problems(ids, group, tags_add, tags_remove, difficulty)
}

/// Atomically writes problem files and runs draft-stage preflight linting when statement,
/// metadata, editorial, or sample files were modified.
pub fn write_problem_files(
    ws: &Workspace,
    id: &str,
    files: &BTreeMap<String, String>,
    expected_hash: Option<&str>,
) -> Result<WriteProblemOutcome, xcpc_storage::Error> {
    let hashes = ws.write_problem_files(id, files, expected_hash)?;
    let touches_statement_or_meta = files.keys().any(|k| {
        k == "problem.toml"
            || k == "editorial.md"
            || (k.starts_with("statement") && k.ends_with(".md"))
            || k.starts_with("samples/")
    });
    let warnings = if touches_statement_or_meta {
        let lint_opts = xcpc_lint::LintOptions {
            stage: CheckStage::Draft,
            ..xcpc_lint::LintOptions::default()
        };
        xcpc_lint::lint_problem(ws, id, &lint_opts).unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(WriteProblemOutcome { hashes, warnings })
}

pub fn update_workspace_templates(
    ws: &Workspace,
    template: &Patch<String>,
    editorial_template: &Patch<String>,
    options: &BTreeMap<String, TemplateOptionsPatch>,
) -> Result<(), xcpc_storage::Error> {
    ws.update_workspace_templates(template, editorial_template, options)
}

pub fn update_contest_meta(
    ws: &Workspace,
    id: &str,
    patch: &ContestMetaPatch,
) -> Result<ContestMeta, xcpc_storage::Error> {
    ws.update_contest_meta(id, patch)
}

pub fn update_problem_meta(
    ws: &Workspace,
    id: &str,
    patch: &ProblemMetaPatch,
) -> Result<ProblemMeta, xcpc_storage::Error> {
    ws.update_problem_meta(id, patch)
}

/// Ingests an external OJ problem by URL or `(platform, problem_key)` into the workspace.
pub fn ingest_problem(
    ws: &Workspace,
    data_dir: &Path,
    req: &IngestProblemRequest,
) -> Result<IngestProblemResult, SyncError> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    xcpc_sync::ingest_problem(ws, data_dir, None, req)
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

/// Freezes a contest using a caller-owned warm [`Engine`].
pub fn freeze_contest_with_engine(
    ws: &Workspace,
    engine: &mut Engine,
    id: &str,
) -> Result<FreezeOutcome, xcpc_storage::Error> {
    publish::freeze_contest(ws, engine, id)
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

// ── Desktop State: URL Problem Resolution & Creation ───────────────────────

impl crate::state::State {
    // ---- Resolve & Create Problem from URL ---------------------------------------------

    pub fn resolve_problem_url(&self, url: &str) -> ResolvedProblemUrlJs {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return ResolvedProblemUrlJs {
                ok: false,
                error: Some("URL cannot be empty".to_owned()),
                ..Default::default()
            };
        }

        let engine = match self.sync_engine() {
            Ok(e) => e,
            Err(err) => {
                return ResolvedProblemUrlJs {
                    ok: false,
                    error: Some(err),
                    ..Default::default()
                };
            }
        };

        let resolved = match engine.resolve_problem_url(trimmed) {
            Ok(Some(r)) => r,
            Ok(None) => {
                return ResolvedProblemUrlJs {
                    ok: false,
                    error: Some("unsupported problem URL".to_owned()),
                    ..Default::default()
                };
            }
            Err(err) => {
                return ResolvedProblemUrlJs {
                    ok: false,
                    error: Some(err.to_string()),
                    ..Default::default()
                };
            }
        };

        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let existing_problem_id = ws.as_ref().and_then(|w| {
            w.find_problem_by_source(&resolved.platform, &resolved.problem_key)
                .ok()
                .flatten()
        });

        ResolvedProblemUrlJs {
            ok: true,
            platform: resolved.platform,
            problem_key: resolved.problem_key,
            suggested_slug: resolved.suggested_slug,
            title: resolved.title,
            tags: resolved.tags,
            url: resolved.url,
            existing_problem_id,
            error: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_problem_from_url(
        &self,
        id: &str,
        title: &str,
        platform: &str,
        source_id: &str,
        url: &str,
        tags: Vec<String>,
        difficulty: Option<u32>,
    ) -> CreateProblemFromUrlResultJs {
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return CreateProblemFromUrlResultJs {
                ok: false,
                code: Some("no_workspace".to_owned()),
                error: Some("no workspace is open".to_owned()),
                ..Default::default()
            };
        };

        let plat = platform.trim();
        let src_id = source_id.trim();
        if !plat.is_empty()
            && !src_id.is_empty()
            && let Ok(Some(existing)) = ws.find_problem_by_source(plat, src_id)
        {
            return CreateProblemFromUrlResultJs {
                ok: true,
                problem_id: existing,
                existed: true,
                code: None,
                error: None,
            };
        }

        let mut sources = Vec::new();
        if !plat.is_empty() && !src_id.is_empty() {
            sources.push(ProblemSource {
                platform: plat.to_owned(),
                id: src_id.to_owned(),
                url: (!url.trim().is_empty()).then(|| url.trim().to_owned()),
                difficulty: None,
            });
        }

        let options = CreateProblemOptions {
            sources,
            tags,
            difficulty: difficulty_from_js(difficulty),
        };
        let pid = id.trim();
        let clean_title = if title.trim().is_empty() {
            pid
        } else {
            title.trim()
        };

        match ws.create_problem_with_options(pid, clean_title, &options) {
            Ok(_) => {
                // Best-effort: fetch full statement_md and samples from the OJ plugin and
                // persist them atomically into `statement.md` and `samples/`.
                let trimmed_url = url.trim();
                if !trimmed_url.is_empty()
                    && let Ok(dir) = self.effective_data_dir()
                {
                    let engine = SyncEngine::default_for_data_dir(dir);
                    if let Ok(Some(resolved)) =
                        engine.resolve_problem_url_with_statement(trimmed_url)
                    {
                        let _ = xcpc_sync::persist_resolved_statement_and_samples(
                            &ws,
                            pid,
                            resolved.statement_md.as_deref(),
                            &resolved.samples,
                        );
                    }
                }
                let _ = self
                    .session
                    .core
                    .lock()
                    .unwrap()
                    .index
                    .refresh_problem(&ws, pid);
                self.invalidate_cache();
                CreateProblemFromUrlResultJs {
                    ok: true,
                    problem_id: pid.to_owned(),
                    existed: false,
                    code: None,
                    error: None,
                }
            }
            Err(e) => CreateProblemFromUrlResultJs {
                ok: false,
                problem_id: String::new(),
                existed: false,
                code: Some(e.code().to_owned()),
                error: Some(e.to_string()),
            },
        }
    }
}
