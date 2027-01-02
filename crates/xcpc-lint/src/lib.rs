//! Minimal preflight linter for XCPC problems and contests (docs/roadmap.md Phase 2 §5).
//!
//! Only catches defects that would break a published booklet or freeze archive — no
//! style checks, no rule switches, and no ignore comments:
//!
//! - **Errors** (block freezing):
//!   - [`code::MISSING_PROBLEM`]: a contest references a problem that does not exist on
//!     disk (`problems/<id>` when unfrozen, `contests/<cid>/snapshot/<label>` when frozen).
//!   - [`code::MISSING_IMAGE`]: a local image referenced in `statement*.md` or
//!     `editorial.md` does not exist on disk, is an external URL, or leaves the problem
//!     directory (with exact `file`, `line`, `column`).
//! - **Warnings** (do not block freezing):
//!   - [`code::SAMPLE_UNPAIRED`]: orphan `.in` or `.ans`/`.out` file in `samples/`.
//!   - [`code::SAMPLE_NON_CONTIGUOUS`]: paired samples are not contiguously numbered
//!     starting from `01`.
//!   - [`code::MISSING_IO_SECTION`]: a statement without an `interaction` section lacks
//!     an `input` section or lacks an `output` section.
//!   - [`code::MISSING_EDITORIAL`]: when [`LintOptions::check_editorial`] is `true`, a
//!     problem has no `editorial.md`.

use std::collections::{BTreeMap, HashSet};
use std::fs;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use xcpc_domain::{AttachmentSpec, CheckStage, Language, SectionKind, recognize_section};
use xcpc_judge::{AuditLintFinding, PackageFreshness, ProblemLintSummary};
use xcpc_storage::{Contest, Error, Workspace};

/// Stable machine-readable lint rule codes.
pub mod code {
    pub const MISSING_PROBLEM: &str = "missing_problem";
    pub const MISSING_IMAGE: &str = "missing_image";
    pub const MISSING_ATTACHMENT: &str = "missing_attachment";
    pub const INVALID_ATTACHMENT: &str = "invalid_attachment";
    pub const SAMPLE_UNPAIRED: &str = "sample_unpaired";
    pub const SAMPLE_NON_CONTIGUOUS: &str = "sample_non_contiguous";
    pub const MISSING_IO_SECTION: &str = "missing_io_section";
    pub const MISSING_INTERACTION_SECTION: &str = "missing_interaction_section";
    pub const MISSING_SUBTASKS_SECTION: &str = "missing_subtasks_section";
    pub const MISSING_EDITORIAL: &str = "missing_editorial";
    pub const PACKAGE_UNVERIFIED: &str = "package_unverified";
    pub const PACKAGE_STALE: &str = "package_stale";
    pub const PACKAGE_FAILED: &str = "package_failed";
    pub const MISSING_GRADER_HEADER: &str = "missing_grader_header";
    pub const STATEMENT_H1_HEADING: &str = "statement_h1_heading";
    pub const STATEMENT_INLINE_SAMPLES: &str = "statement_inline_samples";
}

/// Diagnostic severity for a lint [`Finding`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// One lint finding pointing into the workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
}

impl Finding {
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// Options controlling a lint pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct LintOptions<'a> {
    /// Preferred language context (reserved for caller alignment; all existing
    /// `statement*.md` files of a problem are checked).
    pub language: Option<Language>,
    /// Whether to warn (`missing_editorial`) when a problem has no `editorial.md`.
    /// Enabled when checking/exporting editorial books or freezing a contest.
    pub check_editorial: bool,
    /// Optional unsaved editor buffer `(workspace_relative_path, text)` overlaying disk.
    pub unsaved: Option<(&'a str, &'a str)>,
    /// Quality gate stage controlling package freshness severity (`Draft` downgrades
    /// `package_unverified` and `package_stale` to warnings; `Ready`/`Release` keep them
    /// as blocking errors).
    pub stage: CheckStage,
}

/// Validates and normalizes an image URL referenced inside `problem_dir` into a
/// workspace-relative `/`-separated path (without a leading `/`).
///
/// Rejects empty paths, external/data URLs, absolute paths, backslashes, `..` escaping
/// `problem_dir`, and paths pointing to `problem_dir` itself.
pub fn resolve_image_path(problem_dir: &str, url: &str) -> Result<String, String> {
    if url.trim().is_empty() {
        return Err("picture path is empty".to_owned());
    }
    if url.contains("://") || url.starts_with("data:") {
        return Err(format!(
            "picture {url:?}: only files of the problem can be shown"
        ));
    }
    if url.starts_with('/') {
        return Err(format!(
            "picture {url:?}: write a path relative to the problem"
        ));
    }
    if url.contains('\\') {
        return Err(format!(
            "picture {url:?}: use '/' in relative picture paths"
        ));
    }
    let mut parts: Vec<&str> = problem_dir.split('/').filter(|p| !p.is_empty()).collect();
    let base = parts.len();
    for part in url.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.len() > base => {
                parts.pop();
            }
            ".." => {
                return Err(format!(
                    "picture {url:?} is outside the problem's directory"
                ));
            }
            p => parts.push(p),
        }
    }
    if parts.len() == base {
        return Err(format!(
            "picture {url:?}: write a file path inside the problem"
        ));
    }
    Ok(parts.join("/"))
}

/// Runs all problem-level lint rules on `problems/<id>`.
///
/// Returns `Err(Error::NotFound)` if the problem itself does not exist.
pub fn lint_problem(
    ws: &Workspace,
    id: &str,
    opts: &LintOptions<'_>,
) -> Result<Vec<Finding>, Error> {
    let meta = ws.load_problem_meta(id)?;
    let dir = format!("problems/{id}");
    let mut findings = Vec::new();
    lint_problem_dir(
        ws,
        None,
        id,
        None,
        &dir,
        !meta.subtask.is_empty(),
        &meta.attachment,
        opts,
        &mut findings,
    )?;
    Ok(findings)
}

/// Collects per-problem lint summaries for all problems in a contest, configured for
/// contest readiness auditing (`check_editorial: true`, `language: Some(contest.meta.language)`,
/// `stage: CheckStage::Draft`, and `package_*` findings filtered out because
/// `xcpc_judge::audit_contest` audits package freshness directly with richer context).
pub fn collect_contest_audit_lint(
    ws: &Workspace,
    contest: &Contest,
) -> BTreeMap<String, ProblemLintSummary> {
    let lint_opts = LintOptions {
        language: Some(contest.meta.language),
        check_editorial: true,
        unsaved: None,
        stage: CheckStage::Draft,
    };
    let contest_toml = format!("{}/contest.toml", contest.dir);

    let mut lint_by_problem: BTreeMap<String, ProblemLintSummary> = BTreeMap::new();
    for item in &contest.meta.problems {
        if lint_by_problem.contains_key(&item.id) {
            continue;
        }
        let mut findings = Vec::new();
        let lint_ok = if contest.meta.frozen {
            let snap_dir = format!("{}/snapshot/{}", contest.dir, item.label);
            match ws.load_problem_at(&item.id, &snap_dir) {
                Ok(prob) => lint_problem_dir(
                    ws,
                    Some(&contest.id),
                    &item.id,
                    Some(&item.label),
                    &snap_dir,
                    !prob.meta.subtask.is_empty(),
                    &prob.meta.attachment,
                    &lint_opts,
                    &mut findings,
                )
                .is_ok(),
                Err(Error::NotFound(_)) => {
                    findings.push(Finding {
                        severity: Severity::Error,
                        code: code::MISSING_PROBLEM.to_owned(),
                        message: format!(
                            "problem {} ({:?}) not found in snapshot ({snap_dir})",
                            item.label, item.id
                        ),
                        file: Some(contest_toml.clone()),
                        line: None,
                        column: None,
                    });
                    true
                }
                Err(_) => false,
            }
        } else {
            match ws.load_problem_meta(&item.id) {
                Ok(meta) => {
                    let dir = format!("problems/{}", item.id);
                    lint_problem_dir(
                        ws,
                        Some(&contest.id),
                        &item.id,
                        Some(&item.label),
                        &dir,
                        !meta.subtask.is_empty(),
                        &meta.attachment,
                        &lint_opts,
                        &mut findings,
                    )
                    .is_ok()
                }
                Err(Error::NotFound(_)) => {
                    findings.push(Finding {
                        severity: Severity::Error,
                        code: code::MISSING_PROBLEM.to_owned(),
                        message: format!(
                            "problem {} ({:?}) not found in problems/{}",
                            item.label, item.id, item.id
                        ),
                        file: Some(contest_toml.clone()),
                        line: None,
                        column: None,
                    });
                    true
                }
                Err(_) => false,
            }
        };

        if lint_ok {
            let mut summary = ProblemLintSummary::default();
            for f in findings {
                // Package freshness/status is audited directly by `audit_contest` with richer context.
                if f.code.starts_with("package_") {
                    continue;
                }
                match f.severity {
                    Severity::Error => summary.error_count += 1,
                    Severity::Warning => summary.warning_count += 1,
                }
                summary.findings.push(AuditLintFinding {
                    severity: f.severity.as_str().to_owned(),
                    code: f.code,
                    message: f.message,
                    file: f.file,
                });
            }
            lint_by_problem.insert(item.id.clone(), summary);
        }
    }
    lint_by_problem
}

const STATEMENT_FILENAMES: [&str; 3] = ["statement.md", "statement.zh.md", "statement.en.md"];

/// Cached disk-state lint findings for one problem inside a contest at a fixed workspace revision.
#[derive(Debug, Clone)]
struct ProblemLintBaseline {
    dir: String,
    problem_id: String,
    label: String,
    has_interactor: bool,
    has_grader: bool,
    has_subtasks: bool,
    pre_markdown_findings: Vec<Finding>,
    /// `(workspace_rel_path, exists_on_disk, disk_findings)` for `statement.md`,
    /// `statement.zh.md`, `statement.en.md` in exact lint order.
    statement_files: [(String, bool, Vec<Finding>); 3],
    /// `(workspace_rel_path, exists_on_disk, disk_findings)` for `editorial.md`.
    editorial_file: (String, bool, Vec<Finding>),
    package_findings: Vec<Finding>,
}

#[derive(Debug, Clone)]
enum ContestLintEntry {
    Missing(Finding),
    Problem(Box<ProblemLintBaseline>),
}

/// Revision-scoped contest lint baseline enabling O(1) re-linting of a single unsaved
/// problem Markdown file while reusing cached samples, attachments, untouched problems,
/// and `lint_package_freshness` findings.
#[derive(Debug, Clone)]
pub struct ContestLintBaseline {
    check_editorial: bool,
    entries: Vec<ContestLintEntry>,
}

impl ContestLintBaseline {
    /// Returns `true` if any problem referenced by `contest.toml` was missing on disk.
    pub fn has_missing_problem(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(e, ContestLintEntry::Missing(_)))
    }

    /// Computes contest lint findings with an optional unsaved editor buffer overlay.
    ///
    /// - When `unsaved` is `None`, returns all cached disk-state findings in exact order.
    /// - When `unsaved` matches one problem's `statement*.md` or `editorial.md`, re-lints
    ///   only that single Markdown file and reuses all cached findings for everything else.
    /// - When `unsaved` does not map to any problem's Markdown file in this contest,
    ///   returns `Ok(None)` so the caller falls back to full [`lint_contest`].
    pub fn lint_with_unsaved(
        &self,
        ws: &Workspace,
        unsaved: Option<(&str, &str)>,
    ) -> Result<Option<Vec<Finding>>, Error> {
        let target = if let Some((u_path, _)) = unsaved {
            let mut found = None;
            for (idx, entry) in self.entries.iter().enumerate() {
                if let ContestLintEntry::Problem(p) = entry {
                    if let Some(stmt_idx) = p
                        .statement_files
                        .iter()
                        .position(|(rel, _, _)| rel == u_path)
                    {
                        found = Some((idx, stmt_idx));
                        break;
                    }
                    if p.editorial_file.0 == u_path {
                        found = Some((idx, STATEMENT_FILENAMES.len()));
                        break;
                    }
                }
            }
            match found {
                Some(hit) => Some(hit),
                None => return Ok(None),
            }
        } else {
            None
        };

        let mut findings = Vec::new();
        for (idx, entry) in self.entries.iter().enumerate() {
            match entry {
                ContestLintEntry::Missing(f) => findings.push(f.clone()),
                ContestLintEntry::Problem(p) => {
                    findings.extend(p.pre_markdown_findings.iter().cloned());
                    for (stmt_idx, (rel, exists_on_disk, cached)) in
                        p.statement_files.iter().enumerate()
                    {
                        if target == Some((idx, stmt_idx))
                            && let Some((_, u_text)) = unsaved
                        {
                            if !u_text.is_empty() || *exists_on_disk {
                                lint_markdown_file(
                                    ws,
                                    &p.dir,
                                    rel,
                                    u_text,
                                    true,
                                    p.has_interactor,
                                    p.has_grader,
                                    p.has_subtasks,
                                    &mut findings,
                                )?;
                            }
                        } else {
                            findings.extend(cached.iter().cloned());
                        }
                    }
                    let (ed_rel, ed_exists_on_disk, ed_cached) = &p.editorial_file;
                    if target == Some((idx, STATEMENT_FILENAMES.len()))
                        && let Some((_, u_text)) = unsaved
                    {
                        if !u_text.is_empty() || *ed_exists_on_disk {
                            lint_markdown_file(
                                ws,
                                &p.dir,
                                ed_rel,
                                u_text,
                                false,
                                false,
                                false,
                                false,
                                &mut findings,
                            )?;
                        } else if self.check_editorial {
                            findings.push(Finding {
                                severity: Severity::Warning,
                                code: code::MISSING_EDITORIAL.to_owned(),
                                message: format!(
                                    "problem {} ({}) has no editorial",
                                    p.label, p.problem_id
                                ),
                                file: Some(ed_rel.clone()),
                                line: None,
                                column: None,
                            });
                        }
                    } else {
                        findings.extend(ed_cached.iter().cloned());
                    }
                    findings.extend(p.package_findings.iter().cloned());
                }
            }
        }
        Ok(Some(findings))
    }
}

/// Builds a revision-scoped [`ContestLintBaseline`] from disk state for `contest`.
///
/// Mirrors [`lint_contest`] in exact problem ordering, directory deduplication, frozen
/// snapshot handling, and package freshness checks.
pub fn lint_contest_baseline(
    ws: &Workspace,
    contest: &Contest,
    check_editorial: bool,
    stage: CheckStage,
) -> Result<ContestLintBaseline, Error> {
    let contest_toml = format!("{}/contest.toml", contest.dir);
    let mut entries = Vec::new();
    let mut seen_dirs: HashSet<String> = HashSet::new();

    for item in &contest.meta.problems {
        if contest.meta.frozen {
            let snap_dir = format!("{}/snapshot/{}", contest.dir, item.label);
            match ws.load_problem_at(&item.id, &snap_dir) {
                Ok(prob) => {
                    if seen_dirs.insert(snap_dir.clone()) {
                        entries.push(ContestLintEntry::Problem(Box::new(
                            lint_problem_dir_baseline(
                                ws,
                                &contest.id,
                                &item.id,
                                &item.label,
                                &snap_dir,
                                !prob.meta.subtask.is_empty(),
                                &prob.meta.attachment,
                                check_editorial,
                                stage,
                            )?,
                        )));
                    }
                }
                Err(Error::NotFound(_)) => {
                    entries.push(ContestLintEntry::Missing(Finding {
                        severity: Severity::Error,
                        code: code::MISSING_PROBLEM.to_owned(),
                        message: format!(
                            "problem {} ({:?}) not found in snapshot ({snap_dir})",
                            item.label, item.id
                        ),
                        file: Some(contest_toml.clone()),
                        line: None,
                        column: None,
                    }));
                }
                Err(other) => return Err(other),
            }
        } else {
            match ws.load_problem_meta(&item.id) {
                Ok(meta) => {
                    let dir = format!("problems/{}", item.id);
                    if seen_dirs.insert(dir.clone()) {
                        entries.push(ContestLintEntry::Problem(Box::new(
                            lint_problem_dir_baseline(
                                ws,
                                &contest.id,
                                &item.id,
                                &item.label,
                                &dir,
                                !meta.subtask.is_empty(),
                                &meta.attachment,
                                check_editorial,
                                stage,
                            )?,
                        )));
                    }
                }
                Err(Error::NotFound(_)) => {
                    entries.push(ContestLintEntry::Missing(Finding {
                        severity: Severity::Error,
                        code: code::MISSING_PROBLEM.to_owned(),
                        message: format!(
                            "problem {} ({:?}) not found in problems/{}",
                            item.label, item.id, item.id
                        ),
                        file: Some(contest_toml.clone()),
                        line: None,
                        column: None,
                    }));
                }
                Err(other) => return Err(other),
            }
        }
    }

    Ok(ContestLintBaseline {
        check_editorial,
        entries,
    })
}

#[allow(clippy::too_many_arguments)]
fn lint_problem_dir_baseline(
    ws: &Workspace,
    contest_id: &str,
    problem_id: &str,
    label: &str,
    dir: &str,
    has_subtasks: bool,
    attachments: &[AttachmentSpec],
    check_editorial: bool,
    stage: CheckStage,
) -> Result<ProblemLintBaseline, Error> {
    let mut pre_markdown_findings = Vec::new();
    lint_samples(ws, dir, &mut pre_markdown_findings)?;

    let resolved_dir = ws.resolve(dir).ok();
    let has_interactor = resolved_dir
        .as_ref()
        .is_some_and(|p| xcpc_judge::find_interactor_source(p).is_some());
    let has_grader = resolved_dir
        .as_ref()
        .is_some_and(|p| xcpc_judge::find_grader_source(p).is_some());
    let has_grader_headers = resolved_dir
        .as_ref()
        .is_some_and(|p| !xcpc_judge::find_grader_headers(p).is_empty());

    if has_grader && !has_grader_headers {
        pre_markdown_findings.push(Finding {
            severity: Severity::Warning,
            code: code::MISSING_GRADER_HEADER.to_owned(),
            message: "functional grader (grader/grader.cpp) has no header files (*.h / *.hpp) in grader/ for contestants to #include".to_owned(),
            file: Some(format!("{dir}/grader")),
            line: None,
            column: None,
        });
    }

    if let Some(ref prob_dir) = resolved_dir
        && !attachments.is_empty()
    {
        lint_attachments(
            dir,
            prob_dir,
            attachments,
            has_grader,
            &mut pre_markdown_findings,
        );
    }

    let mut stmt_vec = Vec::with_capacity(STATEMENT_FILENAMES.len());
    for name in STATEMENT_FILENAMES {
        let rel = format!("{dir}/{name}");
        let mut file_findings = Vec::new();
        let on_disk = read_with_unsaved(ws, &rel, None)?;
        let exists_on_disk = on_disk.is_some();
        if let Some(text) = on_disk {
            lint_markdown_file(
                ws,
                dir,
                &rel,
                &text,
                true,
                has_interactor,
                has_grader,
                has_subtasks,
                &mut file_findings,
            )?;
        }
        stmt_vec.push((rel, exists_on_disk, file_findings));
    }
    let statement_files: [(String, bool, Vec<Finding>); 3] = stmt_vec
        .try_into()
        .expect("STATEMENT_FILENAMES has exactly 3 entries");

    let editorial_rel = format!("{dir}/editorial.md");
    let mut ed_findings = Vec::new();
    let ed_on_disk = read_with_unsaved(ws, &editorial_rel, None)?;
    let ed_exists_on_disk = ed_on_disk.is_some();
    match ed_on_disk {
        Some(text) => {
            lint_markdown_file(
                ws,
                dir,
                &editorial_rel,
                &text,
                false,
                false,
                false,
                false,
                &mut ed_findings,
            )?;
        }
        None if check_editorial => {
            ed_findings.push(Finding {
                severity: Severity::Warning,
                code: code::MISSING_EDITORIAL.to_owned(),
                message: format!("problem {label} ({problem_id}) has no editorial"),
                file: Some(editorial_rel.clone()),
                line: None,
                column: None,
            });
        }
        None => {}
    }

    let mut package_findings = Vec::new();
    lint_package_freshness(
        ws,
        Some(contest_id),
        problem_id,
        Some(label),
        dir,
        stage,
        &mut package_findings,
    );

    Ok(ProblemLintBaseline {
        dir: dir.to_owned(),
        problem_id: problem_id.to_owned(),
        label: label.to_owned(),
        has_interactor,
        has_grader,
        has_subtasks,
        pre_markdown_findings,
        statement_files,
        editorial_file: (editorial_rel, ed_exists_on_disk, ed_findings),
        package_findings,
    })
}

/// Runs all contest-level and per-problem lint rules on `contests/<id>`.
///
/// Returns `Err(Error::NotFound)` if the contest itself does not exist. If one or more
/// problems referenced by `contest.toml` are missing, records [`code::MISSING_PROBLEM`]
/// errors instead of failing with `NotFound`, and still lints every remaining problem
/// that exists.
pub fn lint_contest(
    ws: &Workspace,
    id: &str,
    opts: &LintOptions<'_>,
) -> Result<Vec<Finding>, Error> {
    let contest = ws.load_contest(id)?;
    let contest_toml = format!("{}/contest.toml", contest.dir);
    let mut findings = Vec::new();
    let mut seen_dirs: HashSet<String> = HashSet::new();

    for item in &contest.meta.problems {
        if contest.meta.frozen {
            let snap_dir = format!("{}/snapshot/{}", contest.dir, item.label);
            match ws.load_problem_at(&item.id, &snap_dir) {
                Ok(prob) => {
                    if seen_dirs.insert(snap_dir.clone()) {
                        lint_problem_dir(
                            ws,
                            Some(&contest.id),
                            &item.id,
                            Some(&item.label),
                            &snap_dir,
                            !prob.meta.subtask.is_empty(),
                            &prob.meta.attachment,
                            opts,
                            &mut findings,
                        )?;
                    }
                }
                Err(Error::NotFound(_)) => {
                    findings.push(Finding {
                        severity: Severity::Error,
                        code: code::MISSING_PROBLEM.to_owned(),
                        message: format!(
                            "problem {} ({:?}) not found in snapshot ({snap_dir})",
                            item.label, item.id
                        ),
                        file: Some(contest_toml.clone()),
                        line: None,
                        column: None,
                    });
                }
                Err(other) => return Err(other),
            }
        } else {
            match ws.load_problem_meta(&item.id) {
                Ok(meta) => {
                    let dir = format!("problems/{}", item.id);
                    if seen_dirs.insert(dir.clone()) {
                        lint_problem_dir(
                            ws,
                            Some(&contest.id),
                            &item.id,
                            Some(&item.label),
                            &dir,
                            !meta.subtask.is_empty(),
                            &meta.attachment,
                            opts,
                            &mut findings,
                        )?;
                    }
                }
                Err(Error::NotFound(_)) => {
                    findings.push(Finding {
                        severity: Severity::Error,
                        code: code::MISSING_PROBLEM.to_owned(),
                        message: format!(
                            "problem {} ({:?}) not found in problems/{}",
                            item.label, item.id, item.id
                        ),
                        file: Some(contest_toml.clone()),
                        line: None,
                        column: None,
                    });
                }
                Err(other) => return Err(other),
            }
        }
    }

    Ok(findings)
}

#[allow(clippy::too_many_arguments)]
fn lint_problem_dir(
    ws: &Workspace,
    contest_id: Option<&str>,
    problem_id: &str,
    label: Option<&str>,
    dir: &str,
    has_subtasks: bool,
    attachments: &[AttachmentSpec],
    opts: &LintOptions<'_>,
    findings: &mut Vec<Finding>,
) -> Result<(), Error> {
    // 1. Samples: unpaired files and non-contiguous numbering.
    lint_samples(ws, dir, findings)?;

    // Detect Phase 3C / functional grader package features (`interactor.cpp`, `grader/grader.*`,
    // and `[[subtask]]`) for non-blocking statement section & header hints.
    let resolved_dir = ws.resolve(dir).ok();
    let has_interactor = resolved_dir
        .as_ref()
        .is_some_and(|p| xcpc_judge::find_interactor_source(p).is_some());
    let has_grader = resolved_dir
        .as_ref()
        .is_some_and(|p| xcpc_judge::find_grader_source(p).is_some());
    let has_grader_headers = resolved_dir
        .as_ref()
        .is_some_and(|p| !xcpc_judge::find_grader_headers(p).is_empty());

    if has_grader && !has_grader_headers {
        findings.push(Finding {
            severity: Severity::Warning,
            code: code::MISSING_GRADER_HEADER.to_owned(),
            message: "functional grader (grader/grader.cpp) has no header files (*.h / *.hpp) in grader/ for contestants to #include".to_owned(),
            file: Some(format!("{dir}/grader")),
            line: None,
            column: None,
        });
    }

    if let Some(ref prob_dir) = resolved_dir
        && !attachments.is_empty()
    {
        lint_attachments(dir, prob_dir, attachments, has_grader, findings);
    }

    // 2. Statements (`statement.md`, `statement.zh.md`, `statement.en.md`):
    //    check images (`missing_image`), I/O sections (`missing_io_section`),
    //    interactive/implementation section (`missing_interaction_section`), and subtasks section
    //    (`missing_subtasks_section`).
    for name in ["statement.md", "statement.zh.md", "statement.en.md"] {
        let rel = format!("{dir}/{name}");
        if let Some(text) = read_with_unsaved(ws, &rel, opts.unsaved)? {
            lint_markdown_file(
                ws,
                dir,
                &rel,
                &text,
                true,
                has_interactor,
                has_grader,
                has_subtasks,
                findings,
            )?;
        }
    }

    // 3. Editorial (`editorial.md`):
    //    check images (`missing_image`) when present; warn `missing_editorial` when
    //    absent and `opts.check_editorial` is enabled.
    let editorial_rel = format!("{dir}/editorial.md");
    match read_with_unsaved(ws, &editorial_rel, opts.unsaved)? {
        Some(text) => {
            lint_markdown_file(
                ws,
                dir,
                &editorial_rel,
                &text,
                false,
                false,
                false,
                false,
                findings,
            )?;
        }
        None if opts.check_editorial => {
            let message = match label {
                Some(lbl) => format!("problem {lbl} ({problem_id}) has no editorial"),
                None => format!("problem {problem_id:?} has no editorial"),
            };
            findings.push(Finding {
                severity: Severity::Warning,
                code: code::MISSING_EDITORIAL.to_owned(),
                message,
                file: Some(editorial_rel),
                line: None,
                column: None,
            });
        }
        None => {}
    }

    // 4. Static package freshness check (never compiles or executes anything).
    lint_package_freshness(ws, contest_id, problem_id, label, dir, opts.stage, findings);

    Ok(())
}

fn lint_attachments(
    dir: &str,
    prob_dir: &std::path::Path,
    attachments: &[AttachmentSpec],
    has_grader: bool,
    findings: &mut Vec<Finding>,
) {
    let meta_rel = format!("{dir}/problem.toml");
    let mut reserved: HashSet<String> = HashSet::new();
    reserved.insert("problem.pdf".to_owned());
    if has_grader {
        for (abs, _) in xcpc_judge::find_grader_headers(prob_dir) {
            if let Some(fname) = abs.file_name().and_then(|n| n.to_str()) {
                reserved.insert(fname.to_owned());
            }
        }
        if xcpc_judge::find_sample_grader_source(prob_dir).is_some() {
            reserved.insert("sample_grader.cpp".to_owned());
        }
    }

    let mut seen_export_names: HashSet<String> = HashSet::new();
    for spec in attachments {
        let norm_file = match spec.normalized_file() {
            Ok(f) => Some(f),
            Err(err) => {
                findings.push(Finding {
                    severity: Severity::Error,
                    code: code::INVALID_ATTACHMENT.to_owned(),
                    message: err,
                    file: Some(meta_rel.clone()),
                    line: None,
                    column: None,
                });
                None
            }
        };

        match spec.resolved_export_name() {
            Ok(export_name) => {
                if reserved.contains(&export_name) {
                    findings.push(Finding {
                        severity: Severity::Error,
                        code: code::INVALID_ATTACHMENT.to_owned(),
                        message: format!(
                            "attachment target name {export_name:?} collides with auto-generated additional_file/{export_name}"
                        ),
                        file: Some(meta_rel.clone()),
                        line: None,
                        column: None,
                    });
                } else if !seen_export_names.insert(export_name.clone()) {
                    findings.push(Finding {
                        severity: Severity::Error,
                        code: code::INVALID_ATTACHMENT.to_owned(),
                        message: format!("duplicate attachment target name {export_name:?}"),
                        file: Some(meta_rel.clone()),
                        line: None,
                        column: None,
                    });
                }
            }
            Err(err) => {
                // Avoid double-reporting when `name` is omitted and `file` already failed above.
                if norm_file.is_some() || spec.name.as_deref().is_some_and(|n| !n.trim().is_empty())
                {
                    findings.push(Finding {
                        severity: Severity::Error,
                        code: code::INVALID_ATTACHMENT.to_owned(),
                        message: err,
                        file: Some(meta_rel.clone()),
                        line: None,
                        column: None,
                    });
                }
            }
        }

        if let Some(norm) = norm_file {
            let mut cur = prob_dir.to_path_buf();
            let mut symlink_found = false;
            let mut missing = false;
            for seg in norm.split('/') {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            symlink_found = true;
                            break;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        missing = true;
                        break;
                    }
                    Err(_) => {
                        missing = true;
                        break;
                    }
                }
            }

            if symlink_found {
                findings.push(Finding {
                    severity: Severity::Error,
                    code: code::INVALID_ATTACHMENT.to_owned(),
                    message: format!("attachment {norm:?} must not be a symlink"),
                    file: Some(format!("{dir}/{norm}")),
                    line: None,
                    column: None,
                });
            } else if missing {
                findings.push(Finding {
                    severity: Severity::Error,
                    code: code::MISSING_ATTACHMENT.to_owned(),
                    message: format!("attachment file {norm:?} not found"),
                    file: Some(format!("{dir}/{norm}")),
                    line: None,
                    column: None,
                });
            } else if let Ok(meta) = fs::symlink_metadata(&cur)
                && !meta.file_type().is_file()
            {
                findings.push(Finding {
                    severity: Severity::Error,
                    code: code::INVALID_ATTACHMENT.to_owned(),
                    message: format!("attachment {norm:?} is not a regular file"),
                    file: Some(format!("{dir}/{norm}")),
                    line: None,
                    column: None,
                });
            }
        }
    }
}

fn lint_package_freshness(
    ws: &Workspace,
    contest_id: Option<&str>,
    problem_id: &str,
    label: Option<&str>,
    dir: &str,
    stage: CheckStage,
    findings: &mut Vec<Finding>,
) {
    let prefix = match label {
        Some(lbl) => format!("题目 {lbl}（{problem_id}）"),
        None => format!("题目「{problem_id}」"),
    };
    let freshness_severity = match stage {
        CheckStage::Draft => Severity::Warning,
        CheckStage::Ready | CheckStage::Release => Severity::Error,
    };
    let meta_rel = format!("{dir}/problem.toml");
    match xcpc_judge::check_package_freshness_in(ws, problem_id, contest_id) {
        Ok(PackageFreshness::NotAPackage | PackageFreshness::VerifiedFresh { .. }) => {}
        Ok(PackageFreshness::Unverified { .. }) => {
            findings.push(Finding {
                severity: freshness_severity,
                code: code::PACKAGE_UNVERIFIED.to_owned(),
                message: format!("{prefix}的测试数据还没检查，请先检查"),
                file: Some(meta_rel),
                line: None,
                column: None,
            });
        }
        Ok(PackageFreshness::Stale { .. }) => {
            findings.push(Finding {
                severity: freshness_severity,
                code: code::PACKAGE_STALE.to_owned(),
                message: format!("{prefix}改动后还没重新检查，请重新检查"),
                file: Some(meta_rel),
                line: None,
                column: None,
            });
        }
        Ok(PackageFreshness::Failed { summary, .. }) => {
            findings.push(Finding {
                severity: Severity::Error,
                code: code::PACKAGE_FAILED.to_owned(),
                message: format!("{prefix}检查有问题（{summary}），请修复后重新检查"),
                file: Some(meta_rel),
                line: None,
                column: None,
            });
        }
        Err(err) => {
            findings.push(Finding {
                severity: Severity::Error,
                code: code::PACKAGE_FAILED.to_owned(),
                message: format!("{prefix}的题目包状态检查失败：{err}"),
                file: Some(meta_rel),
                line: None,
                column: None,
            });
        }
    }
}

/// Reads `rel` from disk, applying `unsaved` if it matches `rel`.
///
/// If the file exists on disk, `unsaved` always replaces its text (even if empty). If
/// the file does not exist on disk yet, `unsaved` activates it only when non-empty so
/// an untouched empty editor tab for a missing `editorial.md` still reports missing.
fn read_with_unsaved(
    ws: &Workspace,
    rel: &str,
    unsaved: Option<(&str, &str)>,
) -> Result<Option<String>, Error> {
    if let Some((u_path, u_text)) = unsaved
        && u_path == rel
        && !u_text.is_empty()
    {
        return Ok(Some(u_text.to_owned()));
    }
    let on_disk = match ws.read_text(rel) {
        Ok(text) => Some(text),
        Err(Error::NotFound(_)) => None,
        Err(e) => return Err(e),
    };
    if let Some((u_path, u_text)) = unsaved
        && u_path == rel
    {
        if on_disk.is_some() {
            return Ok(Some(u_text.to_owned()));
        }
        return Ok(None);
    }
    Ok(on_disk)
}

fn lint_samples(ws: &Workspace, dir: &str, findings: &mut Vec<Finding>) -> Result<(), Error> {
    let samples_dir = format!("{dir}/samples");
    let inv = ws.inspect_samples(&samples_dir)?;

    for file in inv.orphan_inputs {
        findings.push(Finding {
            severity: Severity::Warning,
            code: code::SAMPLE_UNPAIRED.to_owned(),
            message: format!("sample input {file:?} has no matching .ans/.out file"),
            file: Some(format!("{samples_dir}/{file}")),
            line: None,
            column: None,
        });
    }
    for file in inv.orphan_outputs {
        findings.push(Finding {
            severity: Severity::Warning,
            code: code::SAMPLE_UNPAIRED.to_owned(),
            message: format!("sample output {file:?} has no matching .in file"),
            file: Some(format!("{samples_dir}/{file}")),
            line: None,
            column: None,
        });
    }
    if inv.non_contiguous {
        findings.push(Finding {
            severity: Severity::Warning,
            code: code::SAMPLE_NON_CONTIGUOUS.to_owned(),
            message: format!(
                "sample numbering in {samples_dir} is not contiguous from 01 (found: {})",
                inv.pairs.join(", ")
            ),
            file: Some(samples_dir),
            line: None,
            column: None,
        });
    }

    Ok(())
}

fn markdown_options() -> Options {
    let mut options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
        | Options::ENABLE_SUPERSCRIPT
        | Options::ENABLE_SUBSCRIPT;
    options.remove(Options::ENABLE_SMART_PUNCTUATION);
    options
}

#[allow(clippy::too_many_arguments)]
fn is_implementation_or_interaction_heading(title: &str) -> bool {
    if recognize_section(title) == Some(SectionKind::Known("interaction")) {
        return true;
    }
    let norm = title.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "实现细节"
            | "交互方式"
            | "交互协议"
            | "函数接口"
            | "接口说明"
            | "implementation details"
            | "implementation"
            | "interaction"
            | "interaction protocol"
            | "function interface"
    )
}

fn is_inline_sample_io_heading(title: &str) -> bool {
    let trimmed = title
        .trim()
        .trim_end_matches([':', '：'])
        .trim()
        .to_ascii_lowercase();
    // Strip trailing sample numbering like "样例输入 1", "Sample Input #1", "样例输出2".
    let base = trimmed
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '#' || c.is_whitespace())
        .trim();
    matches!(
        base,
        "样例输入"
            | "样例输出"
            | "输入样例"
            | "输出样例"
            | "标准输入"
            | "标准输出"
            | "sample input"
            | "sample output"
            | "example input"
            | "example output"
    )
}

#[allow(clippy::too_many_arguments)]
fn lint_markdown_file(
    ws: &Workspace,
    problem_dir: &str,
    file_rel: &str,
    text: &str,
    check_io_sections: bool,
    has_interactor: bool,
    has_grader: bool,
    has_subtasks: bool,
    findings: &mut Vec<Finding>,
) -> Result<(), Error> {
    let mut active_heading: Option<(HeadingLevel, usize, String)> = None;
    let mut has_input = false;
    let mut has_output = false;
    let mut has_interaction = false;
    let mut has_subtasks_section = false;
    let mut in_samples_section = false;
    let mut warned_h1 = false;
    let mut warned_inline_samples = false;

    for (event, range) in Parser::new_ext(text, markdown_options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) if check_io_sections => {
                if level == HeadingLevel::H1 && !warned_h1 {
                    warned_h1 = true;
                    let (line, column) = line_column(text, range.start);
                    findings.push(Finding {
                        severity: Severity::Warning,
                        code: code::STATEMENT_H1_HEADING.to_owned(),
                        message: "statement contains an H1 heading (# ...); the problem title is rendered automatically from problem.toml — remove the H1 heading and use H2 (##) for sections".to_owned(),
                        file: Some(file_rel.to_owned()),
                        line: Some(line),
                        column: Some(column),
                    });
                }
                active_heading = Some((level, range.start, String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, offset, title)) = active_heading.take() {
                    if level <= HeadingLevel::H2 {
                        if is_implementation_or_interaction_heading(&title) {
                            has_interaction = true;
                        }
                        let kind = recognize_section(&title);
                        in_samples_section = matches!(kind, Some(SectionKind::Samples));
                        match kind {
                            Some(SectionKind::Known("input")) => has_input = true,
                            Some(SectionKind::Known("output")) => has_output = true,
                            Some(SectionKind::Known("interaction")) => has_interaction = true,
                            Some(SectionKind::Known("subtasks")) => has_subtasks_section = true,
                            _ => {}
                        }
                    }
                    if is_inline_sample_io_heading(&title) && !warned_inline_samples {
                        warned_inline_samples = true;
                        let (line, column) = line_column(text, offset);
                        findings.push(Finding {
                            severity: Severity::Warning,
                            code: code::STATEMENT_INLINE_SAMPLES.to_owned(),
                            message: "statement appears to contain inline sample I/O; put sample data in samples/01.in and samples/01.ans instead of writing it in statement.md (samples are rendered automatically as a formatted table)".to_owned(),
                            file: Some(file_rel.to_owned()),
                            line: Some(line),
                            column: Some(column),
                        });
                    }
                }
            }
            Event::Start(Tag::CodeBlock(_))
                if check_io_sections && in_samples_section && !warned_inline_samples =>
            {
                warned_inline_samples = true;
                let (line, column) = line_column(text, range.start);
                findings.push(Finding {
                    severity: Severity::Warning,
                    code: code::STATEMENT_INLINE_SAMPLES.to_owned(),
                    message: "statement has a code block under the Samples section (## 样例 / ## Examples); put sample data in samples/01.in and samples/01.ans instead of writing it in statement.md (samples are rendered automatically as a formatted table)".to_owned(),
                    file: Some(file_rel.to_owned()),
                    line: Some(line),
                    column: Some(column),
                });
            }
            Event::Text(chunk) => {
                if let Some((_, _, heading)) = active_heading.as_mut() {
                    heading.push_str(&chunk);
                }
            }
            Event::SoftBreak => {
                if let Some((_, _, heading)) = active_heading.as_mut() {
                    heading.push(' ');
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                check_image(
                    ws,
                    problem_dir,
                    file_rel,
                    text,
                    range.start,
                    &dest_url,
                    findings,
                )?;
            }
            _ => {}
        }
    }

    if check_io_sections {
        if !has_interaction {
            if has_interactor && has_grader {
                findings.push(Finding {
                    severity: Severity::Warning,
                    code: code::MISSING_INTERACTION_SECTION.to_owned(),
                    message: "functional interactive problem (grader/ + interactor.cpp) is missing an implementation or interaction section (e.g. ## 实现细节 / ## 交互方式 / ## Implementation Details / ## Interaction)".to_owned(),
                    file: Some(file_rel.to_owned()),
                    line: None,
                    column: None,
                });
            } else if has_grader {
                findings.push(Finding {
                    severity: Severity::Warning,
                    code: code::MISSING_INTERACTION_SECTION.to_owned(),
                    message: "functional interactive problem (grader/grader.cpp) is missing an implementation or interaction section (e.g. ## 实现细节 / ## 函数接口 / ## Implementation Details)".to_owned(),
                    file: Some(file_rel.to_owned()),
                    line: None,
                    column: None,
                });
            } else if has_interactor {
                findings.push(Finding {
                    severity: Severity::Warning,
                    code: code::MISSING_INTERACTION_SECTION.to_owned(),
                    message: "interactive problem (interactor.cpp) is missing an interaction section (e.g. ## 交互方式 / ## Interaction)".to_owned(),
                    file: Some(file_rel.to_owned()),
                    line: None,
                    column: None,
                });
            } else {
                if !has_input {
                    findings.push(Finding {
                        severity: Severity::Warning,
                        code: code::MISSING_IO_SECTION.to_owned(),
                        message:
                            "statement is missing an input section (e.g. ## 输入格式 / ## Input)"
                                .to_owned(),
                        file: Some(file_rel.to_owned()),
                        line: None,
                        column: None,
                    });
                }
                if !has_output {
                    findings.push(Finding {
                        severity: Severity::Warning,
                        code: code::MISSING_IO_SECTION.to_owned(),
                        message:
                            "statement is missing an output section (e.g. ## 输出格式 / ## Output)"
                                .to_owned(),
                        file: Some(file_rel.to_owned()),
                        line: None,
                        column: None,
                    });
                }
            }
        }
        if has_subtasks && !has_subtasks_section {
            findings.push(Finding {
                severity: Severity::Warning,
                code: code::MISSING_SUBTASKS_SECTION.to_owned(),
                message: "problem declares [[subtask]] but statement is missing a subtasks section (e.g. ## 子任务 / ## Subtasks)".to_owned(),
                file: Some(file_rel.to_owned()),
                line: None,
                column: None,
            });
        }
    }

    Ok(())
}

fn check_image(
    ws: &Workspace,
    problem_dir: &str,
    source_file: &str,
    source_text: &str,
    offset: usize,
    url: &str,
    findings: &mut Vec<Finding>,
) -> Result<(), Error> {
    let (line, column) = line_column(source_text, offset);
    let ws_rel = match resolve_image_path(problem_dir, url) {
        Ok(rel) => rel,
        Err(message) => {
            findings.push(Finding {
                severity: Severity::Error,
                code: code::MISSING_IMAGE.to_owned(),
                message,
                file: Some(source_file.to_owned()),
                line: Some(line),
                column: Some(column),
            });
            return Ok(());
        }
    };

    let resolved = match ws.resolve(&ws_rel) {
        Ok(path) => path,
        Err(Error::PathEscape(_)) => {
            findings.push(Finding {
                severity: Severity::Error,
                code: code::MISSING_IMAGE.to_owned(),
                message: format!("picture {url:?} is outside the workspace"),
                file: Some(source_file.to_owned()),
                line: Some(line),
                column: Some(column),
            });
            return Ok(());
        }
        Err(e) => return Err(e),
    };

    if !resolved.is_file() {
        findings.push(Finding {
            severity: Severity::Error,
            code: code::MISSING_IMAGE.to_owned(),
            message: format!("picture {url:?} not found ({ws_rel})"),
            file: Some(source_file.to_owned()),
            line: Some(line),
            column: Some(column),
        });
        return Ok(());
    }

    // Also guard against symlinks inside the problem directory targeting another directory
    // inside the workspace.
    if let (Ok(real_file), Ok(dir_path)) = (fs::canonicalize(&resolved), ws.resolve(problem_dir))
        && let Ok(real_dir) = fs::canonicalize(&dir_path)
        && !real_file.starts_with(&real_dir)
    {
        findings.push(Finding {
            severity: Severity::Error,
            code: code::MISSING_IMAGE.to_owned(),
            message: format!("picture {url:?} is outside the problem's directory"),
            file: Some(source_file.to_owned()),
            line: Some(line),
            column: Some(column),
        });
    }

    Ok(())
}

fn line_column(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let before = &text[..text.floor_char_boundary(offset)];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_ws() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("workspace.toml"), "").unwrap();
        let ws = Workspace::open(dir.path(), false).unwrap();
        (dir, ws)
    }

    fn write_problem(dir: &std::path::Path, id: &str, statement: &str, editorial: Option<&str>) {
        let p = dir.join("problems").join(id);
        fs::create_dir_all(p.join("samples")).unwrap();
        fs::write(p.join("problem.toml"), format!("title = \"{id}\"\n")).unwrap();
        fs::write(p.join("statement.md"), statement).unwrap();
        if let Some(ed) = editorial {
            fs::write(p.join("editorial.md"), ed).unwrap();
        }
    }

    #[test]
    fn clean_problem_has_no_findings() {
        let (dir, ws) = scratch_ws();
        write_problem(
            dir.path(),
            "p",
            "描述。\n\n## 输入格式\n\n一个数。\n\n## 输出格式\n\n答案。\n",
            Some("## 做法\n\n直接做。\n"),
        );
        fs::write(dir.path().join("problems/p/samples/01.in"), "1\n").unwrap();
        fs::write(dir.path().join("problems/p/samples/01.ans"), "1\n").unwrap();

        let findings = lint_problem(
            &ws,
            "p",
            &LintOptions {
                check_editorial: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn missing_target_returns_not_found() {
        let (_dir, ws) = scratch_ws();
        assert!(matches!(
            lint_problem(&ws, "nope", &LintOptions::default()),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            lint_contest(&ws, "nope", &LintOptions::default()),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn missing_image_checks_disk_external_escape_and_editorial_with_exact_position() {
        let (dir, ws) = scratch_ws();
        let stmt = "第一行。\n\n## 输入\n\n图1：![ok](assets/ok.png) ![miss](assets/miss.png)\n![url](https://example.com/a.png)\n![esc](../other/x.png)\n![abs](/etc/passwd)\n\n```md\n![in-code](assets/ignored.png)\n```\n\n## 输出\n\n一个数。\n";
        let ed = "## 做法\n\n![ed-miss](assets/ed-miss.png)\n";
        write_problem(dir.path(), "p", stmt, Some(ed));
        fs::create_dir_all(dir.path().join("problems/p/assets")).unwrap();
        fs::write(dir.path().join("problems/p/assets/ok.png"), b"png").unwrap();

        let findings = lint_problem(&ws, "p", &LintOptions::default()).unwrap();
        assert_eq!(findings.len(), 5, "{findings:#?}");
        assert!(
            findings
                .iter()
                .all(|f| f.is_error() && f.code == code::MISSING_IMAGE)
        );

        // Verify exact line and column for each image.
        let locs: Vec<_> = findings
            .iter()
            .map(|f| (f.file.as_deref(), f.line, f.column))
            .collect();
        assert_eq!(
            locs,
            vec![
                (Some("problems/p/statement.md"), Some(5), Some(25)),
                (Some("problems/p/statement.md"), Some(6), Some(1)),
                (Some("problems/p/statement.md"), Some(7), Some(1)),
                (Some("problems/p/statement.md"), Some(8), Some(1)),
                (Some("problems/p/editorial.md"), Some(3), Some(1)),
            ]
        );
    }

    #[test]
    fn resolve_image_path_edge_cases() {
        assert_eq!(
            resolve_image_path("problems/a", "assets/fig.png").unwrap(),
            "problems/a/assets/fig.png"
        );
        assert_eq!(
            resolve_image_path("problems/a", "./assets/../sub/fig.svg").unwrap(),
            "problems/a/sub/fig.svg"
        );
        for bad in [
            "",
            "   ",
            ".",
            "./",
            "assets/..",
            "../other/a.png",
            "assets/../../other/a.png",
            "/etc/passwd",
            r"assets\a.png",
            "https://example.com/a.png",
            "data:image/png;base64,AAA",
        ] {
            assert!(resolve_image_path("problems/a", bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn bilingual_statements_and_reference_images_are_checked() {
        let (dir, ws) = scratch_ws();
        let p = dir.path().join("problems/bi");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("problem.toml"), "title = \"Bi\"\n").unwrap();
        fs::write(
            p.join("statement.zh.md"),
            "## **输入格式**\n\n见图 ![图][r1]。\n\n## 输出格式\n\n无。\n\n[r1]: assets/ref-miss.png\n",
        )
        .unwrap();
        fs::write(p.join("statement.en.md"), "## Input\n\nMissing output.\n").unwrap();

        let findings = lint_problem(&ws, "bi", &LintOptions::default()).unwrap();
        assert_eq!(findings.len(), 2, "{findings:#?}");
        assert!(findings.iter().any(|f| {
            f.is_error()
                && f.code == code::MISSING_IMAGE
                && f.file.as_deref() == Some("problems/bi/statement.zh.md")
                && f.line == Some(3)
                && f.column == Some(4)
        }));
        assert!(findings.iter().any(|f| {
            !f.is_error()
                && f.code == code::MISSING_IO_SECTION
                && f.file.as_deref() == Some("problems/bi/statement.en.md")
        }));
    }

    #[test]
    fn missing_image_catches_symlink_escaping_problem_dir() {
        #[cfg_attr(not(unix), allow(unused_variables))]
        let (dir, ws) = scratch_ws();
        write_problem(dir.path(), "other", "## Input\nx\n## Output\ny\n", None);
        fs::create_dir_all(dir.path().join("problems/other/assets")).unwrap();
        fs::write(dir.path().join("problems/other/assets/secret.png"), b"png").unwrap();

        write_problem(
            dir.path(),
            "p",
            "![link](assets/link.png)\n\n## Input\nx\n## Output\ny\n",
            None,
        );
        fs::create_dir_all(dir.path().join("problems/p/assets")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                dir.path().join("problems/other/assets/secret.png"),
                dir.path().join("problems/p/assets/link.png"),
            )
            .unwrap();
            let findings = lint_problem(&ws, "p", &LintOptions::default()).unwrap();
            assert_eq!(findings.len(), 1, "{findings:?}");
            assert_eq!(findings[0].code, code::MISSING_IMAGE);
            assert!(findings[0].is_error());
        }
    }

    #[test]
    fn sample_unpaired_and_non_contiguous_warnings() {
        let (dir, ws) = scratch_ws();
        write_problem(dir.path(), "p", "## Input\nx\n## Output\ny\n", None);
        let s = dir.path().join("problems/p/samples");
        fs::write(s.join("01.in"), "1\n").unwrap();
        fs::write(s.join("01.ans"), "1\n").unwrap();
        fs::write(s.join("03.in"), "3\n").unwrap();
        fs::write(s.join("03.out"), "3\n").unwrap();
        fs::write(s.join("04.in"), "4\n").unwrap();
        fs::write(s.join("05.ans"), "5\n").unwrap();

        let findings = lint_problem(&ws, "p", &LintOptions::default()).unwrap();
        assert_eq!(findings.len(), 3, "{findings:#?}");
        assert!(findings.iter().all(|f| !f.is_error()));

        let unpaired: Vec<_> = findings
            .iter()
            .filter(|f| f.code == code::SAMPLE_UNPAIRED)
            .collect();
        assert_eq!(unpaired.len(), 2);
        assert_eq!(
            unpaired[0].file.as_deref(),
            Some("problems/p/samples/04.in")
        );
        assert_eq!(
            unpaired[1].file.as_deref(),
            Some("problems/p/samples/05.ans")
        );

        let non_contig: Vec<_> = findings
            .iter()
            .filter(|f| f.code == code::SAMPLE_NON_CONTIGUOUS)
            .collect();
        assert_eq!(non_contig.len(), 1);
        assert_eq!(non_contig[0].file.as_deref(), Some("problems/p/samples"));
    }

    #[test]
    fn missing_io_section_and_interaction_exemption() {
        let (dir, ws) = scratch_ws();
        // Missing both input and output -> 2 warnings.
        write_problem(
            dir.path(),
            "both",
            "只有描述。\n\n### 输入\n\n三级标题不算。\n",
            None,
        );
        let findings = lint_problem(&ws, "both", &LintOptions::default()).unwrap();
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings
                .iter()
                .all(|f| !f.is_error() && f.code == code::MISSING_IO_SECTION)
        );

        // Missing output only -> 1 warning.
        write_problem(dir.path(), "no-out", "## 输入格式：\n\nx\n", None);
        let findings = lint_problem(&ws, "no-out", &LintOptions::default()).unwrap();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].message.contains("output"));

        // H1 heading still recognized for I/O sections, while emitting `statement_h1_heading`.
        write_problem(dir.path(), "h1", "# Input\nx\n# Output\ny\n", None);
        let h1_findings = lint_problem(&ws, "h1", &LintOptions::default()).unwrap();
        assert!(
            !h1_findings
                .iter()
                .any(|f| f.code == code::MISSING_IO_SECTION),
            "{h1_findings:?}"
        );
        assert!(
            h1_findings
                .iter()
                .any(|f| f.code == code::STATEMENT_H1_HEADING),
            "{h1_findings:?}"
        );

        // Interactive problem is exempt from missing input/output warnings.
        write_problem(
            dir.path(),
            "interactive",
            "交互题。\n\n## 交互协议\n\n询问。\n",
            None,
        );
        assert!(
            lint_problem(&ws, "interactive", &LintOptions::default())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn missing_editorial_only_when_enabled() {
        let (dir, ws) = scratch_ws();
        write_problem(dir.path(), "p", "## Input\nx\n## Output\ny\n", None);

        let off = lint_problem(&ws, "p", &LintOptions::default()).unwrap();
        assert!(off.is_empty(), "{off:?}");

        let on = lint_problem(
            &ws,
            "p",
            &LintOptions {
                check_editorial: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(on.len(), 1, "{on:?}");
        assert!(!on[0].is_error());
        assert_eq!(on[0].code, code::MISSING_EDITORIAL);
        assert_eq!(on[0].file.as_deref(), Some("problems/p/editorial.md"));
    }

    #[test]
    fn unsaved_overlay_updates_image_and_io_diagnostics_live() {
        let (dir, ws) = scratch_ws();
        write_problem(dir.path(), "p", "## Input\nx\n## Output\ny\n", None);

        // Unsaved introduces a missing image and drops Output section.
        let findings = lint_problem(
            &ws,
            "p",
            &LintOptions {
                unsaved: Some((
                    "problems/p/statement.md",
                    "## Input\n\n![live](assets/live-miss.png)\n",
                )),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(findings.len(), 2, "{findings:#?}");
        assert!(
            findings
                .iter()
                .any(|f| f.is_error() && f.code == code::MISSING_IMAGE && f.line == Some(3))
        );
        assert!(
            findings
                .iter()
                .any(|f| !f.is_error() && f.code == code::MISSING_IO_SECTION)
        );

        // Unsaved new editorial suppresses missing_editorial and checks its images.
        let ed_findings = lint_problem(
            &ws,
            "p",
            &LintOptions {
                check_editorial: true,
                unsaved: Some(("problems/p/editorial.md", "## 做法\n![x](assets/no.png)\n")),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(ed_findings.len(), 1, "{ed_findings:?}");
        assert_eq!(ed_findings[0].code, code::MISSING_IMAGE);
        assert_eq!(
            ed_findings[0].file.as_deref(),
            Some("problems/p/editorial.md")
        );
    }

    #[test]
    fn contest_missing_problem_unfrozen_and_frozen_still_lints_other_problems() {
        let (dir, ws) = scratch_ws();
        write_problem(dir.path(), "a", "## Input\nx\n", None); // missing output
        write_problem(
            dir.path(),
            "c",
            "## Input\n![m](assets/nope.png)\n## Output\ny\n",
            None,
        );

        let cdir = dir.path().join("contests/c1");
        fs::create_dir_all(&cdir).unwrap();
        fs::write(
            cdir.join("contest.toml"),
            "name = \"C1\"\n\
             [[problem]]\nid = \"a\"\nlabel = \"A\"\n\
             [[problem]]\nid = \"ghost\"\nlabel = \"B\"\n\
             [[problem]]\nid = \"c\"\nlabel = \"C\"\n",
        )
        .unwrap();

        let findings = lint_contest(
            &ws,
            "c1",
            &LintOptions {
                check_editorial: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert!(
            findings.iter().any(|f| f.is_error()
                && f.code == code::MISSING_PROBLEM
                && f.message.contains("ghost")),
            "{findings:#?}"
        );
        assert!(
            findings.iter().any(|f| !f.is_error()
                && f.code == code::MISSING_IO_SECTION
                && f.file.as_deref() == Some("problems/a/statement.md")),
            "{findings:#?}"
        );
        assert!(
            findings.iter().any(|f| f.is_error()
                && f.code == code::MISSING_IMAGE
                && f.file.as_deref() == Some("problems/c/statement.md")),
            "{findings:#?}"
        );
        // Both existing problems lack editorial.md.
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.code == code::MISSING_EDITORIAL)
                .count(),
            2
        );

        // Frozen contest checks snapshot/<label>, NOT problems/<id>.
        let fdir = dir.path().join("contests/c2");
        fs::create_dir_all(fdir.join("snapshot/A")).unwrap();
        fs::write(fdir.join("snapshot/A/problem.toml"), "title = \"A\"\n").unwrap();
        fs::write(
            fdir.join("snapshot/A/statement.md"),
            "## Input\nx\n## Output\ny\n",
        )
        .unwrap();
        fs::write(
            fdir.join("contest.toml"),
            "name = \"C2\"\nfrozen = true\n\
             [[problem]]\nid = \"deleted-from-lib\"\nlabel = \"A\"\n\
             [[problem]]\nid = \"a\"\nlabel = \"B\"\n",
        )
        .unwrap();

        let frozen_findings = lint_contest(&ws, "c2", &LintOptions::default()).unwrap();
        // A exists in snapshot (even though deleted from library) -> ok.
        // B exists in library (`problems/a`) but is missing in `snapshot/B` -> missing_problem!
        assert_eq!(frozen_findings.len(), 1, "{frozen_findings:#?}");
        assert!(frozen_findings[0].is_error());
        assert_eq!(frozen_findings[0].code, code::MISSING_PROBLEM);
        assert!(frozen_findings[0].message.contains("snapshot/B"));
    }

    fn write_synthetic_report(
        ws: &Workspace,
        slug: &str,
        package_hash: &str,
        ok: bool,
        verified: bool,
        filename: &str,
    ) {
        let dir = xcpc_judge::build_dir_for(ws, slug);
        fs::create_dir_all(&dir).unwrap();
        let test_outputs = if verified {
            let tests_dir = dir.join("tests");
            fs::create_dir_all(&tests_dir).unwrap();
            let sample = b"1 2\n";
            fs::write(tests_dir.join("001.in"), sample).unwrap();
            vec![xcpc_judge::TestOutputEntry {
                relative_name: "001.in".to_owned(),
                size_bytes: sample.len() as u64,
                sha256: xcpc_storage::content_hash(sample),
            }]
        } else {
            Vec::new()
        };
        let report = xcpc_judge::BuildReport {
            problem_id: slug.to_owned(),
            package_hash: package_hash.to_owned(),
            mode: if verified {
                xcpc_judge::BuildMode::Verify
            } else {
                xcpc_judge::BuildMode::Debug
            },
            verified,
            ok,
            subset: false,
            built_at_epoch_secs: 1_700_000_000,
            compiler: None,
            checker: "wcmp".to_owned(),
            interactive: false,
            grader: None,
            sample_grader: None,
            grader_headers: Vec::new(),
            runs: 1,
            subtasks: Vec::new(),
            total_score: None,
            compile_failures: Vec::new(),
            dirty_inputs: Vec::new(),
            self_tests: Vec::new(),
            tests: Vec::new(),
            test_outputs,
            compiled_deps: Some(Vec::new()),
            solutions: Vec::new(),
            matrix: Vec::new(),
            gates: Vec::new(),
            safety_margin: xcpc_judge::SafetyMargin::default(),
            diagnostics: Vec::new(),
            repro_commands: Vec::new(),
            next_steps: Vec::new(),
        };
        fs::write(
            dir.join(filename),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn static_package_freshness_diagnostics_for_problem_and_contest() {
        let (dir, ws) = scratch_ws();
        // Pure publishing problem -> NotAPackage -> no findings.
        write_problem(dir.path(), "pure", "## Input\nx\n## Output\ny\n", None);
        assert!(
            lint_problem(&ws, "pure", &LintOptions::default())
                .unwrap()
                .is_empty()
        );

        // Package problem without verified report -> PACKAGE_UNVERIFIED error.
        write_problem(dir.path(), "pkg", "## Input\nx\n## Output\ny\n", None);
        fs::create_dir_all(dir.path().join("problems/pkg/solutions")).unwrap();
        fs::write(
            dir.path().join("problems/pkg/solutions/std.cpp"),
            "int main() { return 0; }\n",
        )
        .unwrap();

        let unverified = lint_problem(&ws, "pkg", &LintOptions::default()).unwrap();
        assert_eq!(unverified.len(), 1, "{unverified:#?}");
        assert!(unverified[0].is_error());
        assert_eq!(unverified[0].code, code::PACKAGE_UNVERIFIED);
        assert_eq!(
            unverified[0].file.as_deref(),
            Some("problems/pkg/problem.toml")
        );
        assert!(unverified[0].message.contains("题目「pkg」"));
        assert!(unverified[0].message.contains("还没检查"));

        // Contest referencing unverified package problem also gets PACKAGE_UNVERIFIED.
        let cdir = dir.path().join("contests/c-pkg");
        fs::create_dir_all(&cdir).unwrap();
        fs::write(
            cdir.join("contest.toml"),
            "name = \"C\"\n[[problem]]\nid = \"pure\"\nlabel = \"A\"\n[[problem]]\nid = \"pkg\"\nlabel = \"B\"\n",
        )
        .unwrap();
        let contest_unverified = lint_contest(&ws, "c-pkg", &LintOptions::default()).unwrap();
        assert_eq!(contest_unverified.len(), 1, "{contest_unverified:#?}");
        assert_eq!(contest_unverified[0].code, code::PACKAGE_UNVERIFIED);
        assert_eq!(
            contest_unverified[0].file.as_deref(),
            Some("problems/pkg/problem.toml")
        );
        assert!(contest_unverified[0].message.contains("题目 B（pkg）"));

        // Latest failed build report for current hash -> PACKAGE_FAILED error.
        let hash1 = xcpc_judge::compute_package_hash(&ws, "pkg").unwrap();
        write_synthetic_report(&ws, "pkg", &hash1, false, false, "report.json");
        let failed = lint_problem(&ws, "pkg", &LintOptions::default()).unwrap();
        assert_eq!(failed.len(), 1, "{failed:#?}");
        assert_eq!(failed[0].code, code::PACKAGE_FAILED);

        // Fresh verified report matching current hash -> clean!
        write_synthetic_report(&ws, "pkg", &hash1, true, true, "verified_report.json");
        write_synthetic_report(&ws, "pkg", &hash1, true, true, "report.json");
        assert!(
            lint_problem(&ws, "pkg", &LintOptions::default())
                .unwrap()
                .is_empty()
        );
        // Contest-scoped verification lives under `build/contests/c-pkg/B/`.
        let src_bdir = xcpc_judge::package::build_dir_for(&ws, "pkg");
        let dst_bdir = dir.path().join("build/contests/c-pkg/B");
        fs::create_dir_all(dst_bdir.join("tests")).unwrap();
        fs::copy(src_bdir.join("tests/001.in"), dst_bdir.join("tests/001.in")).unwrap();
        fs::copy(
            src_bdir.join("verified_report.json"),
            dst_bdir.join("verified_report.json"),
        )
        .unwrap();
        fs::copy(src_bdir.join("report.json"), dst_bdir.join("report.json")).unwrap();
        assert!(
            lint_contest(&ws, "c-pkg", &LintOptions::default())
                .unwrap()
                .is_empty()
        );

        // Modifying a package file makes verified report stale -> PACKAGE_STALE error.
        fs::write(
            dir.path().join("problems/pkg/solutions/std.cpp"),
            "int main() { return 1; }\n",
        )
        .unwrap();
        let stale = lint_problem(&ws, "pkg", &LintOptions::default()).unwrap();
        assert_eq!(stale.len(), 1, "{stale:#?}");
        assert!(stale[0].is_error());
        assert_eq!(stale[0].code, code::PACKAGE_STALE);
        assert_eq!(stale[0].file.as_deref(), Some("problems/pkg/problem.toml"));
        assert!(stale[0].message.contains("题目「pkg」"));
        assert!(stale[0].message.contains("重新检查"));
    }

    #[test]
    fn phase_3c_interactive_and_subtask_section_warnings() {
        let (dir, ws) = scratch_ws();

        // 1. Interactive problem missing `## 交互方式` -> non-blocking warning.
        write_problem(
            dir.path(),
            "inter",
            "描述。\n\n## 输入格式\n\n无。\n\n## 输出格式\n\n无。\n",
            None,
        );
        fs::write(
            dir.path().join("problems/inter/interactor.cpp"),
            "int main() { return 0; }\n",
        )
        .unwrap();
        let f1 = lint_problem(&ws, "inter", &LintOptions::default()).unwrap();
        assert!(
            f1.iter()
                .any(|f| !f.is_error() && f.code == code::MISSING_INTERACTION_SECTION),
            "{f1:#?}"
        );

        // Adding `## 交互方式` clears the warning.
        fs::write(
            dir.path().join("problems/inter/statement.md"),
            "描述。\n\n## 交互方式\n\n按行交互。\n",
        )
        .unwrap();
        let f2 = lint_problem(&ws, "inter", &LintOptions::default()).unwrap();
        assert!(
            !f2.iter()
                .any(|f| f.code == code::MISSING_INTERACTION_SECTION),
            "{f2:#?}"
        );

        // 2. OI subtask problem missing `## 子任务` -> non-blocking warning.
        write_problem(
            dir.path(),
            "oi",
            "描述。\n\n## 输入格式\n\n整数。\n\n## 输出格式\n\n答案。\n",
            None,
        );
        fs::write(
            dir.path().join("problems/oi/problem.toml"),
            "title = \"OI\"\n\n[[subtask]]\nid = \"1\"\nscore = 100\n",
        )
        .unwrap();
        let f3 = lint_problem(&ws, "oi", &LintOptions::default()).unwrap();
        assert!(
            f3.iter()
                .any(|f| !f.is_error() && f.code == code::MISSING_SUBTASKS_SECTION),
            "{f3:#?}"
        );

        // Adding `## 子任务` clears the warning.
        fs::write(
            dir.path().join("problems/oi/statement.md"),
            "描述。\n\n## 输入格式\n\n整数。\n\n## 输出格式\n\n答案。\n\n## 子任务\n\n子任务 1：100 分。\n",
        )
        .unwrap();
        let f4 = lint_problem(&ws, "oi", &LintOptions::default()).unwrap();
        assert!(
            !f4.iter().any(|f| f.code == code::MISSING_SUBTASKS_SECTION),
            "{f4:#?}"
        );
    }

    #[test]
    fn lint_problem_draft_stage_downgrades_unverified_and_stale_to_warnings() {
        let (dir, ws) = scratch_ws();
        write_problem(dir.path(), "pkg", "## Input\nx\n## Output\ny\n", None);
        fs::create_dir_all(dir.path().join("problems/pkg/solutions")).unwrap();
        fs::write(
            dir.path().join("problems/pkg/solutions/std.cpp"),
            "int main() { return 0; }\n",
        )
        .unwrap();

        // Ready (default): package_unverified is an Error.
        let ready = lint_problem(&ws, "pkg", &LintOptions::default()).unwrap();
        assert!(
            ready
                .iter()
                .any(|f| f.code == code::PACKAGE_UNVERIFIED && f.severity == Severity::Error),
            "{ready:#?}"
        );

        // Draft: package_unverified is downgraded to a Warning (non-blocking).
        let draft_opts = LintOptions {
            stage: CheckStage::Draft,
            ..LintOptions::default()
        };
        let draft = lint_problem(&ws, "pkg", &draft_opts).unwrap();
        assert!(
            draft
                .iter()
                .any(|f| f.code == code::PACKAGE_UNVERIFIED && f.severity == Severity::Warning),
            "Draft stage should downgrade package_unverified to warning: {draft:#?}"
        );
        assert!(
            !draft.iter().any(Finding::is_error),
            "Draft stage should have no blocking errors for unverified package: {draft:#?}"
        );

        // Seed a stale verified report -> Ready emits Error, Draft emits Warning.
        let verified_path = xcpc_judge::verified_report_path_for(&ws, "pkg");
        fs::create_dir_all(verified_path.parent().unwrap()).unwrap();
        let stale_report = xcpc_judge::BuildReport {
            problem_id: "pkg".to_owned(),
            package_hash: "outdated-hash".to_owned(),
            mode: xcpc_judge::BuildMode::Verify,
            verified: true,
            ok: true,
            subset: false,
            built_at_epoch_secs: 1_700_000_000,
            compiler: None,
            checker: "wcmp".to_owned(),
            interactive: false,
            grader: None,
            sample_grader: None,
            grader_headers: Vec::new(),
            runs: 1,
            subtasks: Vec::new(),
            total_score: None,
            compile_failures: Vec::new(),
            dirty_inputs: Vec::new(),
            self_tests: Vec::new(),
            tests: Vec::new(),
            test_outputs: Vec::new(),
            compiled_deps: Some(Vec::new()),
            solutions: Vec::new(),
            matrix: Vec::new(),
            gates: Vec::new(),
            safety_margin: xcpc_judge::SafetyMargin::default(),
            diagnostics: Vec::new(),
            repro_commands: Vec::new(),
            next_steps: Vec::new(),
        };
        fs::write(
            &verified_path,
            serde_json::to_vec_pretty(&stale_report).unwrap(),
        )
        .unwrap();

        let ready_stale = lint_problem(&ws, "pkg", &LintOptions::default()).unwrap();
        assert!(
            ready_stale
                .iter()
                .any(|f| f.code == code::PACKAGE_STALE && f.severity == Severity::Error),
            "{ready_stale:#?}"
        );
        let draft_stale = lint_problem(&ws, "pkg", &draft_opts).unwrap();
        assert!(
            draft_stale
                .iter()
                .any(|f| f.code == code::PACKAGE_STALE && f.severity == Severity::Warning),
            "{draft_stale:#?}"
        );
        assert!(!draft_stale.iter().any(Finding::is_error));

        // Missing image still blocks in Draft stage.
        write_problem(
            dir.path(),
            "pkg",
            "## Input\n![missing](nope.png)\n## Output\ny\n",
            None,
        );
        let draft_broken = lint_problem(&ws, "pkg", &draft_opts).unwrap();
        assert!(
            draft_broken
                .iter()
                .any(|f| f.code == code::MISSING_IMAGE && f.severity == Severity::Error),
            "{draft_broken:#?}"
        );
    }

    #[test]
    fn functional_grader_section_and_header_warnings() {
        let (dir, ws) = scratch_ws();

        // 1. Functional grader without headers and without implementation section ->
        //    emits both `missing_grader_header` and `missing_interaction_section` (non-blocking),
        //    and does NOT emit `missing_io_section`.
        write_problem(dir.path(), "func", "实现一个函数。\n", None);
        fs::create_dir_all(dir.path().join("problems/func/grader")).unwrap();
        fs::write(
            dir.path().join("problems/func/grader/grader.cpp"),
            "int main() { return 0; }\n",
        )
        .unwrap();

        let f1 = lint_problem(&ws, "func", &LintOptions::default()).unwrap();
        assert!(
            f1.iter()
                .any(|f| !f.is_error() && f.code == code::MISSING_GRADER_HEADER),
            "{f1:#?}"
        );
        assert!(
            f1.iter()
                .any(|f| !f.is_error() && f.code == code::MISSING_INTERACTION_SECTION),
            "{f1:#?}"
        );
        assert!(
            !f1.iter().any(|f| f.code == code::MISSING_IO_SECTION),
            "{f1:#?}"
        );

        // 2. Dual-process (`grader/grader.cpp` + `interactor.cpp`) missing section ->
        //    emits EXACTLY ONE merged `missing_interaction_section` warning (no duplicates).
        fs::write(
            dir.path().join("problems/func/interactor.cpp"),
            "int main() { return 0; }\n",
        )
        .unwrap();
        let f_dual = lint_problem(&ws, "func", &LintOptions::default()).unwrap();
        let inter_count = f_dual
            .iter()
            .filter(|f| f.code == code::MISSING_INTERACTION_SECTION)
            .count();
        assert_eq!(
            inter_count, 1,
            "expected exactly 1 merged warning: {f_dual:#?}"
        );

        // 3. Adding `grader/func.h` and `## 实现细节` clears both warnings.
        fs::write(
            dir.path().join("problems/func/grader/func.h"),
            "#pragma once\nint solve();\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("problems/func/statement.md"),
            "描述。\n\n## 实现细节\n\n实现 `solve()`。\n",
        )
        .unwrap();
        let f_clean = lint_problem(&ws, "func", &LintOptions::default()).unwrap();
        assert!(
            !f_clean.iter().any(|f| f.code == code::MISSING_GRADER_HEADER
                || f.code == code::MISSING_INTERACTION_SECTION),
            "{f_clean:#?}"
        );

        // 4. English `## Implementation Details` also clears the warning.
        fs::write(
            dir.path().join("problems/func/statement.md"),
            "Statement.\n\n## Implementation Details\n\nImplement `solve()`.\n",
        )
        .unwrap();
        let f_en = lint_problem(&ws, "func", &LintOptions::default()).unwrap();
        assert!(
            !f_en
                .iter()
                .any(|f| f.code == code::MISSING_INTERACTION_SECTION),
            "{f_en:#?}"
        );
    }

    #[test]
    fn statement_h1_and_inline_samples_warnings() {
        let dir = tempfile::tempdir().unwrap();
        write_problem(
            dir.path(),
            "bad-stmt",
            "# 量子素数判定\n\n描述。\n\n## 输入格式\n\n一个数。\n\n## 输出格式\n\n答案。\n\n## 样例\n\n### 样例输入\n\n```text\n1\n```\n\n### 样例输出\n\n```text\n2\n```\n",
            Some("# 题解标题\n\n正文中写一级标题在题解里不应触发题面 H1 告警。\n"),
        );
        let ws = Workspace::open(dir.path(), false).unwrap();
        let findings = lint_problem(
            &ws,
            "bad-stmt",
            &LintOptions {
                check_editorial: true,
                ..LintOptions::default()
            },
        )
        .unwrap();

        let h1: Vec<_> = findings
            .iter()
            .filter(|f| f.code == code::STATEMENT_H1_HEADING)
            .collect();
        assert_eq!(h1.len(), 1, "{findings:#?}");
        assert_eq!(h1[0].severity, Severity::Warning);
        assert_eq!(h1[0].line, Some(1));

        let inline: Vec<_> = findings
            .iter()
            .filter(|f| f.code == code::STATEMENT_INLINE_SAMPLES)
            .collect();
        assert_eq!(inline.len(), 1, "{findings:#?}");
        assert_eq!(inline[0].severity, Severity::Warning);

        // A clean statement with `## 样例` containing only prose explanation (no code block / sample I/O headings) should not warn.
        write_problem(
            dir.path(),
            "good-stmt",
            "描述。\n\n## 输入格式\n\n一个数。\n\n## 输出格式\n\n答案。\n\n## 样例\n\n样例 1 中答案为 2。\n\n## 提示\n\n```cpp\n// code in note is fine\n```\n",
            None,
        );
        let clean = lint_problem(&ws, "good-stmt", &LintOptions::default()).unwrap();
        assert!(
            !clean.iter().any(|f| f.code == code::STATEMENT_H1_HEADING
                || f.code == code::STATEMENT_INLINE_SAMPLES),
            "{clean:#?}"
        );
    }

    #[test]
    fn lint_problem_validates_attachments() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("workspace.toml"), "").unwrap();
        let ws = Workspace::open(dir.path(), false).unwrap();
        write_problem(
            dir.path(),
            "att-prob",
            "描述。\n\n## 输入\n\n整数。\n\n## 输出\n\n整数。\n",
            None,
        );
        let prob_dir = dir.path().join("problems/att-prob");
        fs::create_dir_all(prob_dir.join("attachments/subdir")).unwrap();
        fs::write(prob_dir.join("attachments/helper.py"), b"print(1)\n").unwrap();
        fs::write(prob_dir.join("attachments/other.py"), b"print(2)\n").unwrap();

        // Valid attachment passes cleanly.
        fs::write(
            prob_dir.join("problem.toml"),
            "title = \"Att\"\n\n[[attachment]]\nfile = \"attachments/helper.py\"\nname = \"run.py\"\n",
        )
        .unwrap();
        let ok = lint_problem(&ws, "att-prob", &LintOptions::default()).unwrap();
        assert!(
            !ok.iter()
                .any(|f| f.code == code::MISSING_ATTACHMENT || f.code == code::INVALID_ATTACHMENT),
            "{ok:#?}"
        );

        // Broken attachments: missing, escaping, non-flat name, duplicate target, problem.pdf collision, directory.
        fs::write(
            prob_dir.join("problem.toml"),
            r#"title = "Att"

[[attachment]]
file = "attachments/missing.cpp"

[[attachment]]
file = "../escape.txt"

[[attachment]]
file = "attachments/helper.py"
name = "nested/bad.py"

[[attachment]]
file = "attachments/helper.py"
name = "problem.pdf"

[[attachment]]
file = "attachments/helper.py"
name = "dup.py"

[[attachment]]
file = "attachments/other.py"
name = "dup.py"

[[attachment]]
file = "attachments/subdir"
"#,
        )
        .unwrap();
        let bad = lint_problem(&ws, "att-prob", &LintOptions::default()).unwrap();
        assert!(
            bad.iter()
                .any(|f| f.code == code::MISSING_ATTACHMENT && f.is_error()),
            "{bad:#?}"
        );
        let invalid_msgs: Vec<&str> = bad
            .iter()
            .filter(|f| f.code == code::INVALID_ATTACHMENT && f.is_error())
            .map(|f| f.message.as_str())
            .collect();
        assert!(
            invalid_msgs.iter().any(|m| m.contains("..")),
            "{invalid_msgs:#?}"
        );
        assert!(
            invalid_msgs.iter().any(|m| m.contains("flat filename")),
            "{invalid_msgs:#?}"
        );
        assert!(
            invalid_msgs.iter().any(|m| m.contains("problem.pdf")),
            "{invalid_msgs:#?}"
        );
        assert!(
            invalid_msgs.iter().any(|m| m.contains("duplicate")),
            "{invalid_msgs:#?}"
        );
        assert!(
            invalid_msgs
                .iter()
                .any(|m| m.contains("not a regular file")),
            "{invalid_msgs:#?}"
        );
    }

    #[test]
    fn collect_contest_audit_lint_uses_frozen_snapshot_and_reports_missing_problems() {
        let (dir, ws) = scratch_ws();
        // Create a frozen contest with snapshot A (clean) and B (missing snapshot).
        let snap_a = dir.path().join("contests/c-frozen/snapshot/A");
        fs::create_dir_all(snap_a.join("samples")).unwrap();
        fs::write(snap_a.join("problem.toml"), "title = \"Snap A\"\n").unwrap();
        fs::write(
            snap_a.join("statement.md"),
            "## Input\n\nx\n\n## Output\n\ny\n",
        )
        .unwrap();
        fs::write(snap_a.join("editorial.md"), "## Editorial\n\nOK.\n").unwrap();
        fs::write(snap_a.join("samples/01.in"), "1\n").unwrap();
        fs::write(snap_a.join("samples/01.ans"), "1\n").unwrap();

        fs::write(
            dir.path().join("contests/c-frozen/contest.toml"),
            "name = \"Frozen\"\nfrozen = true\n\
             [[problem]]\nid = \"prob-a\"\nlabel = \"A\"\n\
             [[problem]]\nid = \"prob-missing\"\nlabel = \"B\"\n",
        )
        .unwrap();

        // Live `problems/prob-a` is intentionally broken (missing image + missing output section).
        write_problem(
            dir.path(),
            "prob-a",
            "## Input\n![broken](assets/missing.png)\n",
            None,
        );

        let contest = ws.load_contest("c-frozen").unwrap();
        let audit_lint = collect_contest_audit_lint(&ws, &contest);

        // Frozen snapshot A must be linted cleanly, unaffected by the broken live problem.
        let sum_a = audit_lint.get("prob-a").expect("snapshot A must be linted");
        assert_eq!(sum_a.error_count, 0, "{sum_a:#?}");
        assert_eq!(sum_a.warning_count, 0, "{sum_a:#?}");

        // Missing snapshot B must record a MISSING_PROBLEM error rather than being ignored.
        let sum_b = audit_lint
            .get("prob-missing")
            .expect("missing snapshot B must produce a lint summary");
        assert_eq!(sum_b.error_count, 1, "{sum_b:#?}");
        assert!(
            sum_b
                .findings
                .iter()
                .any(|f| f.code == code::MISSING_PROBLEM),
            "{sum_b:#?}"
        );

        // Removing live `problems/prob-a` completely must still lint frozen snapshot A cleanly.
        fs::remove_dir_all(dir.path().join("problems/prob-a")).unwrap();
        let audit_lint_after_delete = collect_contest_audit_lint(&ws, &contest);
        let sum_a_after = audit_lint_after_delete
            .get("prob-a")
            .expect("snapshot A must still be linted after live removal");
        assert_eq!(sum_a_after.error_count, 0, "{sum_a_after:#?}");

        // Unfrozen contest with a missing live problem must also record MISSING_PROBLEM.
        let c_live = dir.path().join("contests/c-live");
        fs::create_dir_all(&c_live).unwrap();
        fs::write(
            c_live.join("contest.toml"),
            "name = \"Live\"\n[[problem]]\nid = \"ghost\"\nlabel = \"A\"\n",
        )
        .unwrap();
        let live_contest = ws.load_contest("c-live").unwrap();
        let live_lint = collect_contest_audit_lint(&ws, &live_contest);
        let ghost_sum = live_lint
            .get("ghost")
            .expect("missing live problem must produce a lint summary");
        assert_eq!(ghost_sum.error_count, 1, "{ghost_sum:#?}");
        assert!(
            ghost_sum
                .findings
                .iter()
                .any(|f| f.code == code::MISSING_PROBLEM),
            "{ghost_sum:#?}"
        );
    }

    #[test]
    fn frozen_contest_lint_checks_grader_attachments_subtasks_and_package_freshness() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();

        // Build a frozen contest snapshot containing:
        // - grader/grader.cpp with NO header -> MISSING_GRADER_HEADER
        // - invalid attachment pointing to nonexistent file -> INVALID_ATTACHMENT
        // - [[subtask]] with statement lacking a subtasks section -> MISSING_SUBTASKS_SECTION
        // - unverified package -> PACKAGE_UNVERIFIED in Release stage
        let c_dir = dir.path().join("contests/c-frozen-pkg");
        let snap_a = c_dir.join("snapshot/A");
        fs::create_dir_all(snap_a.join("grader")).unwrap();
        fs::create_dir_all(snap_a.join("solutions")).unwrap();
        fs::create_dir_all(snap_a.join("samples")).unwrap();
        fs::create_dir_all(snap_a.join("tests")).unwrap();
        fs::write(
            c_dir.join("contest.toml"),
            "name = \"Frozen Package\"\nfrozen = true\nlanguage = \"english\"\n\n[[problem]]\nid = \"prob-pkg\"\nlabel = \"A\"\n",
        )
        .unwrap();
        fs::write(
            snap_a.join("problem.toml"),
            r#"title = "Frozen Pkg"

[[attachment]]
file = "../escape.zip"

[[subtask]]
id = "1"
score = 100

[[test]]
file = "tests/01.in"
subtask = "1"
"#,
        )
        .unwrap();
        fs::write(snap_a.join("tests/01.in"), "1\n").unwrap();
        fs::write(
            snap_a.join("statement.md"),
            "## Problem Statement\nSolve it.\n\n## Implementation\nImplement `solve()`.\n",
        )
        .unwrap();
        fs::write(snap_a.join("editorial.md"), "Editorial.\n").unwrap();
        fs::write(
            snap_a.join("grader/grader.cpp"),
            "int main() { return 0; }\n",
        )
        .unwrap();
        fs::write(
            snap_a.join("solutions/std.cpp"),
            "int solve() { return 0; }\n",
        )
        .unwrap();

        let opts = LintOptions {
            check_editorial: false,
            stage: CheckStage::Release,
            ..Default::default()
        };
        let findings = lint_contest(&ws, "c-frozen-pkg", &opts).unwrap();
        let codes: Vec<&str> = findings.iter().map(|f| f.code.as_str()).collect();
        assert!(
            codes.contains(&code::MISSING_GRADER_HEADER),
            "expected MISSING_GRADER_HEADER in frozen contest lint: {codes:?}"
        );
        assert!(
            codes.contains(&code::INVALID_ATTACHMENT),
            "expected INVALID_ATTACHMENT in frozen contest lint: {codes:?}"
        );
        assert!(
            codes.contains(&code::MISSING_SUBTASKS_SECTION),
            "expected MISSING_SUBTASKS_SECTION in frozen contest lint: {codes:?}"
        );
        assert!(
            codes.contains(&code::PACKAGE_UNVERIFIED),
            "expected PACKAGE_UNVERIFIED in frozen contest release lint: {codes:?}"
        );

        // ContestLintBaseline must match lint_contest identically.
        let contest = ws.load_contest("c-frozen-pkg").unwrap();
        let baseline = lint_contest_baseline(&ws, &contest, false, CheckStage::Release).unwrap();
        let baseline_findings = baseline.lint_with_unsaved(&ws, None).unwrap().unwrap();
        assert_eq!(baseline_findings, findings);

        // collect_contest_audit_lint must also report grader/attachment/subtask findings (excluding package_*).
        let audit_lint = collect_contest_audit_lint(&ws, &contest);
        let sum = audit_lint.get("prob-pkg").expect("prob-pkg summary");
        let audit_codes: Vec<&str> = sum.findings.iter().map(|f| f.code.as_str()).collect();
        assert!(
            audit_codes.contains(&code::MISSING_GRADER_HEADER),
            "{audit_codes:?}"
        );
        assert!(
            audit_codes.contains(&code::INVALID_ATTACHMENT),
            "{audit_codes:?}"
        );
        assert!(
            audit_codes.contains(&code::MISSING_SUBTASKS_SECTION),
            "{audit_codes:?}"
        );
    }
}
