//! JavaScript-facing data transfer objects (`#[derive(JsObject)]` and tri-state patch
//! types) for `xcpc-workstation/native`.
//!
//! These types are reflected directly into `.nsh/types/xcpc-workstation/native.d.ts` by
//! `nsh check`.

use std::collections::BTreeMap;

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};
use xcpc_convert::publish::{self, Kind, Target};
use xcpc_domain::{
    BatchItemStatus, BatchReport, ContestMetaPatch, DiffKind, Language, Limits, LimitsPatch,
    OverridePatch, Patch, ProblemMetaPatch, Source, TemplateOptionValue, TemplateOptionsPatch,
};

// ---- Preview & diagnostics -------------------------------------------------------------

/// Pixels to draw over a page.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PreviewLayer {
    /// Its pixels, named by what the page draws, the scale and the tile.
    pub key: String,
    /// Where it goes, as fractions of the page's width and height.
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// One rendered page.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PreviewPage {
    /// Its size in typographic points.
    pub width: f64,
    pub height: f64,
    /// What `PageImage` draws, bottom first: the whole page, then tiles. None for a
    /// page out of view that has no pixels yet.
    pub layers: Vec<PreviewLayer>,
}

/// The part of a page in view, in its points: tiled when the scale asks for more than a
/// whole-page layer has. A page listed with an empty part gets a whole-page layer only.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PreviewView {
    /// The page (0-based).
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A problem or contest of the workspace to typeset, with the file the editor has
/// open as it is there (saved or not).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PreviewRequest {
    /// `"problem"` or `"contest"`.
    pub target: String,
    pub id: String,
    /// `"statements"` or `"editorial"`.
    pub book: String,
    /// The open file, relative to the workspace, and its text; an empty path for none.
    pub path: String,
    pub text: String,
}

impl PreviewRequest {
    pub fn target(&self) -> Target {
        match self.target.as_str() {
            "contest" => Target::Contest(self.id.clone()),
            _ => Target::Problem(self.id.clone()),
        }
    }

    pub fn kind(&self) -> Kind {
        if self.book == "editorial" {
            Kind::Editorial
        } else {
            Kind::Statements
        }
    }

    pub fn unsaved(&self) -> Option<(&str, &str)> {
        (!self.path.is_empty()).then_some((self.path.as_str(), self.text.as_str()))
    }
}

/// A diagnostic from conversion, Typst compilation, overflow checks, or `xcpc-lint`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PreviewDiagnostic {
    /// `"error"` or `"warning"`.
    pub severity: String,
    /// Stable preflight/lint rule code when present (e.g. `"missing_image"`, `"missing_problem"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    pub message: String,
    /// The file (relative to the workspace), and the line and column (1-based).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub file: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub line: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub column: Option<u32>,
    /// The page (0-based) a layout warning is about.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub page: Option<u32>,
}

/// Where a problem sits in the compiled book, for outline navigation and page stats.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PreviewStart {
    pub label: String,
    /// Problem ID (slug).
    pub id: String,
    /// The first page of this problem, 0-based (index into `PreviewResult.pages`).
    pub page: u32,
    /// The first physical page of this problem, 1-based (for outline/stats display).
    pub first: u32,
    /// Number of physical pages occupied by this problem.
    pub count: u32,
}

/// What a compilation gave.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PreviewResult {
    /// The pages; empty when compilation failed.
    pub pages: Vec<PreviewPage>,
    /// The first error, as the user should read it, if any.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    /// Errors and warnings (including `xcpc-lint` preflight findings).
    pub diagnostics: Vec<PreviewDiagnostic>,
    /// Where each problem starts and how many pages it spans.
    pub starts: Vec<PreviewStart>,
    /// Milliseconds spent typesetting and rasterizing, and how many layers were rasterized.
    pub compile_ms: f64,
    pub render_ms: f64,
    pub rendered: u32,
}

// ---- Workspace, files & file watching --------------------------------------------------

/// A problem of the workspace.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceProblem {
    pub id: String,
    pub title: String,
    /// The statement and editorial files, relative to the workspace.
    pub statement: String,
    pub editorial: String,
}

/// A problem of a contest.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceItem {
    pub label: String,
    pub id: String,
    pub title: String,
    /// Its statement (in the contest's language) and editorial files, relative to the
    /// workspace: the library's, or the snapshot's once the contest is frozen.
    pub statement: String,
    pub editorial: String,
}

/// A contest of the workspace.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceContest {
    pub id: String,
    pub name: String,
    pub frozen: bool,
    pub archived: bool,
    pub items: Vec<WorkspaceItem>,
}

/// The open workspace.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceInfo {
    /// Its directory; empty when none is open.
    pub root: String,
    pub read_only: bool,
    /// True when startup tried to reopen the last remembered workspace (`prefs.json` or
    /// legacy `last-workspace`) and its directory no longer exists or lacks `workspace.toml`.
    /// False on a fresh launch with no history or once any workspace is opened/initialized.
    pub last_workspace_missing: bool,
    /// What could not be read, or why the folder picked is no workspace.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    pub problems: Vec<WorkspaceProblem>,
    pub contests: Vec<WorkspaceContest>,
}

/// Freshness state of one exported book PDF (`build/<id>.pdf` or `build/<id>-editorial.pdf`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PdfFreshnessJs {
    /// Default output path relative to the workspace.
    pub rel_path: String,
    /// Absolute path on disk; empty when no workspace is open.
    pub abs_path: String,
    /// True when the PDF file currently exists on disk.
    pub exists: bool,
    /// True when the on-disk PDF matches the current sources and unsaved editor state.
    pub fresh: bool,
}

/// Independent PDF freshness states for statements and editorial books.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExportBookStatusJs {
    pub statements: PdfFreshnessJs,
    pub editorial: PdfFreshnessJs,
}

/// Result of picking a folder via the system dialog (may or may not be inside a workspace).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PickedFolder {
    pub cancelled: bool,
    /// Selected folder path; empty when cancelled or errored.
    pub path: String,
    /// Discovered workspace root (containing `workspace.toml`) when `isWorkspace` is true.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub workspace_root: Option<String>,
    /// True when `path` or an ancestor directory contains `workspace.toml`.
    pub is_workspace: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// A file of the workspace as the editor opens it.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceFile {
    pub path: String,
    /// Its text; empty for a file that does not exist yet.
    pub text: String,
    /// Lowercase SHA-256 hex digest of the file's contents; empty if the file does not exist yet.
    pub hash: String,
    /// Edits cannot be saved (a frozen contest, a read-only workspace, or a read-only solution).
    pub read_only: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of saving a workspace file with optional content-hash conflict detection.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SaveResult {
    pub ok: bool,
    /// New lowercase SHA-256 hex digest after writing; empty on failure.
    pub hash: String,
    /// True when the file on disk was modified externally since `expectedHash`.
    pub conflict: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// External filesystem change notification yielded by `nextChange()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WatchEventJs {
    /// `"changed"` (external files modified in `paths`), `"rescan"` (full workspace rescan
    /// performed), or `"closed"` (watcher stopped due to workspace switch, no workspace open,
    /// or `Preview` disposal).
    pub kind: String,
    /// Workspace-relative `/`-separated paths that changed externally (non-empty for `"changed"`).
    pub paths: Vec<String>,
}

/// Result of a workspace mutation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ActionResult {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    /// Stable Core error code (e.g. `"contest_frozen"`, `"problem_referenced"`, `"invalid_id"`,
    /// `"too_many_problems"`, `"conflict"`, `"read_only"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    /// Referencing unfrozen contest IDs when deleting a problem fails with `"problem_referenced"`.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub referencing_contests: Vec<String>,
}

impl ActionResult {
    pub fn ok() -> Self {
        Self {
            ok: true,
            error: None,
            code: None,
            referencing_contests: Vec::new(),
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            code: Some(code.into()),
            referencing_contests: Vec::new(),
        }
    }

    pub fn from_storage_err(err: xcpc_storage::Error) -> Self {
        let code = err.code().to_owned();
        let message = err.human_message();
        let referencing_contests = match err {
            xcpc_storage::Error::Referenced { contests, .. } => contests,
            _ => Vec::new(),
        };
        Self {
            ok: false,
            error: Some(message),
            code: Some(code),
            referencing_contests,
        }
    }
}

// ---- Problem library & editing ---------------------------------------------------------

/// One external OJ identity (`[[source]]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSourceJs {
    pub platform: String,
    pub id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<String>,
}

/// Time/memory limits and optional file I/O names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct LimitsJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub time: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub memory: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub input: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub output: Option<String>,
}

/// Structured filter + normalized text query for `searchProblems`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSearchQuery {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub text: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    /// Self-rated difficulty range (`1..=5`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_min: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty_max: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub group: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub ungrouped_only: bool,
}

/// Indexed problem summary returned by `searchProblems` (without statement body).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemSummaryJs {
    pub id: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub group: Option<String>,
    /// Difficulty `1..=5` (很简单 .. 很难).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    pub tags: Vec<String>,
    pub sources: Vec<ProblemSourceJs>,
    pub has_editorial: bool,
    pub has_solutions: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub statement_path: Option<String>,
    /// Static package freshness status (`"verified_fresh" | "stale" | "unverified" | "failed"`),
    /// or omitted for pure publishing problems without a package.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub package_status: Option<String>,
    /// Sorted IDs of non-archived contests that include this problem.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub contest_ids: Vec<String>,
}

/// Summary of one persistent problem group for the library sidebar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct GroupSummaryJs {
    pub name: String,
    pub count: u32,
    /// True when declared in `workspace.toml`; false when only referenced by `problem.toml`.
    pub declared: bool,
}

/// Distinct tags, external platforms, and persistent group counts across the workspace problem library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceFacets {
    pub tags: Vec<String>,
    pub platforms: Vec<String>,
    pub groups: Vec<GroupSummaryJs>,
    pub ungrouped_count: u32,
    pub total_count: u32,
}

/// One sample test case pair (`samples/01.in` & `samples/01.ans`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SamplePairJs {
    /// Sample stem (e.g. `"01"`). Ignored on `saveSamples` (re-numbered `"01"..="NN"`).
    #[cfg_attr(feature = "nsh", prop(default))]
    pub name: String,
    pub input: String,
    pub output: String,
}

/// Full details of one problem for the library inspector and studio editor.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemDetailJs {
    pub id: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub group: Option<String>,
    /// Difficulty `1..=5` (很简单 .. 很难).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub author: Option<String>,
    pub limits: LimitsJs,
    pub sources: Vec<ProblemSourceJs>,
    /// Primary statement file (path, text, SHA-256 hash, readOnly).
    pub statement: WorkspaceFile,
    /// All existing statement files (`statement.md`, `statement.zh.md`, `statement.en.md`).
    pub statements: Vec<WorkspaceFile>,
    /// Editorial file (`problems/<id>/editorial.md`; `text` and `hash` empty if absent).
    pub editorial: WorkspaceFile,
    pub has_editorial: bool,
    pub samples: Vec<SamplePairJs>,
    /// Filenames under `problems/<id>/solutions/`, sorted.
    pub solutions: Vec<String>,
    /// Sorted IDs of contests whose `contest.toml` references this problem.
    pub referencing_contests: Vec<String>,
    /// JSON-serialized `[template-options.<tpl>]` map from `problem.toml`.
    pub template_options_json: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

// ---- Contest composition, overrides, stats, freeze & unfreeze --------------------------

/// One problem entry in a contest, with effective values, original library values, and
/// per-field override markers for rendering override indicators and restore buttons.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestItemDetailJs {
    pub label: String,
    pub id: String,
    /// True when the referenced problem directory is missing on disk.
    pub missing: bool,
    /// Effective title (with contest override applied).
    pub title: String,
    /// Original library title.
    pub original_title: String,
    /// Effective limits (with contest override merged).
    pub limits: LimitsJs,
    /// Original library limits.
    pub original_limits: LimitsJs,
    /// Effective `show-metadata` (item override or contest default).
    pub show_metadata: bool,
    /// Contest default `show-metadata`.
    pub default_show_metadata: bool,
    /// Per-field override flags (`false` when frozen because the snapshot is authoritative).
    pub overridden_title: bool,
    pub overridden_time: bool,
    pub overridden_memory: bool,
    pub overridden_input: bool,
    pub overridden_output: bool,
    pub overridden_show_metadata: bool,
    /// Statement path relative to workspace (library, or snapshot when frozen).
    pub statement: String,
    /// Editorial path relative to workspace (library, or snapshot when frozen).
    pub editorial: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<u32>,
    pub tags: Vec<String>,
    /// JSON-serialized effective merged problem-scoped template options.
    pub options_json: String,
    /// JSON-serialized library problem `problem.toml` template options.
    pub original_options_json: String,
    /// JSON-serialized contest item `[problem.options.<tpl>]` overrides.
    pub override_options_json: String,
    /// Static package freshness status (`"verified_fresh" | "stale" | "unverified" | "failed"`),
    /// or omitted for pure publishing problems / frozen snapshots.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub package_status: Option<String>,
}

/// Full contest details for the contest composer and studio inspector.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestDetailJs {
    pub id: String,
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub location: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub date: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub author: Option<String>,
    /// `"chinese"` or `"english"`.
    pub language: String,
    /// Explicit template ID on this contest (`null` means inheriting workspace default).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub template: Option<String>,
    /// Effective resolved template ID (contest override -> workspace default -> `"olymp-classic"`).
    pub effective_template: String,
    /// Explicit editorial template ID on this contest (`null` means inheriting workspace editorial default or statement template).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub editorial_template: Option<String>,
    /// Effective resolved editorial template ID.
    pub effective_editorial_template: String,
    /// True when `contests/<id>/template.typ` exists and takes precedence over `templates/*.typ`.
    pub has_contest_template: bool,
    /// JSON-serialized `TemplateInfo` evaluated from `contests/<id>/template.typ` when present.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest_template_json: Option<String>,
    /// JSON-serialized `[template-options.<tpl>]` map from `contest.toml`.
    pub template_options_json: String,
    pub show_metadata: bool,
    /// Explicit `cover` value (`null` means auto: enabled when `items.length >= 2`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub cover: Option<bool>,
    /// Effective cover flag (`cover ?? items.length >= 2`).
    pub has_cover: bool,
    pub blank_pages: bool,
    pub frozen: bool,
    pub archived: bool,
    pub items: Vec<ContestItemDetailJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Tag frequency entry for `ContestStatsJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TagCountJs {
    pub tag: String,
    pub count: u32,
}

/// Composition statistics for a contest: difficulty distribution and tag counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ContestStatsJs {
    pub problem_count: u32,
    /// Problems per difficulty level (`[很简单, 简单, 中等, 难, 很难]`).
    pub difficulty_levels: Vec<u32>,
    pub unrated_count: u32,
    /// Tags sorted by count descending, then tag name ascending.
    pub tag_counts: Vec<TagCountJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of freezing a contest snapshot (compiling statements + optional editorial PDFs).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct FreezeResultJs {
    pub ok: bool,
    pub frozen: bool,
    /// Snapshot PDF paths written relative to workspace.
    pub outputs: Vec<String>,
    pub diagnostics: Vec<PreviewDiagnostic>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// One problem's differences between a frozen contest snapshot and the live library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct UnfreezeProblemDiffJs {
    pub label: String,
    pub problem_id: String,
    /// Difference kinds: `"statement_changed"`, `"samples_changed"`, `"editorial_changed"`,
    /// `"assets_changed"`, `"meta_changed"`, `"problem_deleted"`.
    pub kinds: Vec<String>,
    /// Relative paths inside the problem directory whose bytes differ, sorted.
    pub changed_files: Vec<String>,
}

/// Diff preview before unfreezing a frozen contest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct UnfreezeDiffResultJs {
    pub ok: bool,
    pub diffs: Vec<UnfreezeProblemDiffJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

// ---- Cmd+K fuzzy jump & persisted preferences ------------------------------------------

/// One ranked jump target returned by `fuzzyJump`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct FuzzyHitJs {
    /// `"problem"`, `"contest"`, or `"contest_item"` (a problem inside `activeContest`).
    pub kind: String,
    /// Problem ID or contest ID (for `"contest_item"`, the problem ID).
    pub id: String,
    /// Display title (with contest overrides applied for `"contest_item"`).
    pub title: String,
    /// Contest ID when `kind === "contest_item"`.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest_id: Option<String>,
    /// Contest label (`"A"`, `"B"`, …) when `kind === "contest_item"`.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub label: Option<String>,
    /// Stable visit key to pass to `recordVisit(key)` (`"problem:<id>"`, `"contest:<id>"`,
    /// or `"contest_item:<contestId>:<label>"`).
    pub visit_key: String,
    /// True when `kind === "contest"` and the contest is archived.
    pub archived: bool,
    pub score: f64,
    /// Last visit timestamp in Unix seconds (when previously visited).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_visited_secs: Option<f64>,
}

/// Persisted desktop application preferences stored in `<dataDir>/prefs.json`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AppPrefsJs {
    /// Recently opened workspace roots, most recent first.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub recent_workspaces: Vec<String>,
    /// Editor/preview split ratio (`0.1..=0.9`, default `0.5`).
    #[cfg_attr(feature = "nsh", prop(default = 0.5))]
    pub split_ratio: f64,
    /// Last active navigation space (`"training"`, `"authoring"`, `"settings"`, …).
    #[cfg_attr(feature = "nsh", prop(default = "problems".to_owned()))]
    pub last_space: String,
    /// Last opened studio target kind (`"problem"` or `"contest"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_target: Option<String>,
    /// Last opened studio target ID.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_id: Option<String>,
    /// Last selected problem label inside a contest (`"A"`, `"B"`, …).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_label: Option<String>,
    /// Last active book (`"statements"` or `"editorial"`).
    #[cfg_attr(feature = "nsh", prop(default = "statements".to_owned()))]
    pub last_book: String,
    /// Whether the right-hand inspector/properties panel is open.
    #[cfg_attr(feature = "nsh", prop(default = true))]
    pub props_open: bool,
    /// UI language preference (`"system"`, `"zh-CN"`, or `"en"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub language: Option<String>,
    /// Optional explicit C++ compiler path override for local Polygon builds.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub cxx_override: Option<String>,
    /// Global default C++ standard (`"c++17"`, `"c++20"`, `"c++23"`; defaults to `"c++20"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub default_cpp_std: Option<String>,
    /// Global default `-DLOCAL` toggle (defaults to `true`).
    #[cfg_attr(feature = "nsh", prop(default = true))]
    pub define_local: bool,
    /// Global extra C++ compile flags (e.g. `["-Wall", "-Wextra"]`).
    #[cfg_attr(feature = "nsh", prop(default))]
    pub extra_compile_flags: Vec<String>,
    /// Views whose left sidebar is collapsed (`"library"`, `"contests"`, …); empty = all open.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub collapsed_sidebars: Vec<String>,
    /// Wiki pages read most recently (`doc_uid`s, newest first, at most 8).
    #[cfg_attr(feature = "nsh", prop(default))]
    pub wiki_recent: Vec<String>,
    /// Library dynamic grouping mode (`"none" | "group" | "difficulty" | "platform" | "contest" | "package_status"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_group_by: Option<String>,
    /// 做题「题目」grouping mode (`"none" | "group" | "platform" | "contest" | "difficulty"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub practice_group_by: Option<String>,
    /// Optional GitHub raw mirror URL prefix for Library Checker snippet verification.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_checker_mirror_url: Option<String>,
    /// Optional local filesystem path to a `library-checker-problems` clone.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_checker_local_repo_path: Option<String>,
    /// User-ordered nav rail spaces (`"training"`, `"info"`, …); empty = default order.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub nav_order: Vec<String>,
    /// Nav rail spaces hidden by the user.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub nav_hidden: Vec<String>,
    /// Last active tab inside the authoring space (`"problems"` or `"contests"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub authoring_tab: Option<String>,
    /// Whether the built-in AI assistant is enabled globally (factory default `true`).
    /// When `false`, all AI top-bar buttons, shortcuts, command palette entries, and background
    /// agent activity are completely disabled.
    #[cfg_attr(feature = "nsh", prop(default = true))]
    pub ai_enabled: bool,
    /// Last active AI execution mode (`"ask"` or `"agent"`, default `"agent"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ai_mode: Option<String>,
    /// Persisted right-side AI companion panel width (`320.0..=560.0`, default `380.0`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ai_panel_width: Option<f64>,
}

impl Default for AppPrefsJs {
    fn default() -> Self {
        Self {
            recent_workspaces: Vec::new(),
            split_ratio: 0.5,
            last_space: "training".to_owned(),
            last_target: None,
            last_id: None,
            last_label: None,
            last_book: "statements".to_owned(),
            props_open: true,
            language: None,
            cxx_override: None,
            default_cpp_std: None,
            define_local: true,
            extra_compile_flags: Vec::new(),
            collapsed_sidebars: Vec::new(),
            wiki_recent: Vec::new(),
            library_group_by: None,
            practice_group_by: None,
            library_checker_mirror_url: None,
            library_checker_local_repo_path: None,
            nav_order: Vec::new(),
            nav_hidden: Vec::new(),
            authoring_tab: None,
            ai_enabled: true,
            ai_mode: None,
            ai_panel_width: None,
        }
    }
}

/// Optional localized labels passed from JS to native file/folder dialogs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct DialogLabelsJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub button_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub filter_label: Option<String>,
}

// ---- Tri-state patch types (omitted/undefined = keep, null = clear, value = set) -------

/// Partial update for `problem.toml` via `toml_edit`.
///
/// For clearable fields (`difficulty`, `author`, `time`, `memory`, `input`, `output`), omitting
/// the key (`undefined`) leaves it untouched, passing `null` removes the key, and passing
/// a value replaces it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProblemMetaPatchJs {
    pub title: Option<String>,
    /// Difficulty `1..=5`.
    pub difficulty: Patch<u32>,
    pub tags: Option<Vec<String>>,
    pub author: Patch<String>,
    pub time: Patch<String>,
    pub memory: Patch<String>,
    pub input: Patch<String>,
    pub output: Patch<String>,
    pub sources: Option<Vec<ProblemSourceJs>>,
    pub template_options_json: Option<String>,
}

impl ProblemMetaPatchJs {
    pub fn into_core(self) -> Result<ProblemMetaPatch, String> {
        let template_options =
            parse_namespaced_options_json(self.template_options_json.as_deref())?;
        Ok(ProblemMetaPatch {
            title: self.title,
            group: Patch::Keep,
            difficulty: match self.difficulty {
                Patch::Keep => Patch::Keep,
                Patch::Clear => Patch::Clear,
                Patch::Set(v) => Patch::Set(
                    difficulty_from_js(Some(v)).ok_or_else(|| format!("invalid difficulty {v}"))?,
                ),
            },
            tags: self.tags,
            author: self.author,
            limits: LimitsPatch {
                time: self.time,
                memory: self.memory,
                input: self.input,
                output: self.output,
            },
            sources: self.sources.map(|list| {
                list.into_iter()
                    .map(|s| Source {
                        platform: s.platform,
                        id: s.id,
                        url: s.url,
                        difficulty: s.difficulty,
                    })
                    .collect()
            }),
            template_options,
        })
    }
}

/// Partial update for `contest.toml` metadata via `toml_edit`.
///
/// Omitting a nullable field (`location`, `date`, `author`, `cover`, `template`) leaves it untouched;
/// passing `null` removes the key (e.g. resetting `cover` to auto or `template` to workspace default).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContestMetaPatchJs {
    pub name: Option<String>,
    pub location: Patch<String>,
    pub date: Patch<String>,
    pub author: Patch<String>,
    pub language: Option<String>,
    pub show_metadata: Option<bool>,
    pub cover: Patch<bool>,
    pub blank_pages: Option<bool>,
    pub template: Patch<String>,
    pub editorial_template: Patch<String>,
    pub template_options_json: Option<String>,
}

impl ContestMetaPatchJs {
    pub fn into_core(self) -> Result<ContestMetaPatch, String> {
        let language =
            match self.language {
                None => None,
                Some(ref s) => Some(Language::parse(s).ok_or_else(|| {
                    format!("invalid language {s:?}: expected chinese or english")
                })?),
            };
        let template_options =
            parse_namespaced_options_json(self.template_options_json.as_deref())?;
        Ok(ContestMetaPatch {
            name: self.name,
            location: self.location,
            date: self.date,
            author: self.author,
            language,
            show_metadata: self.show_metadata,
            cover: self.cover,
            blank_pages: self.blank_pages,
            template: self.template,
            editorial_template: self.editorial_template,
            template_options,
        })
    }
}

/// Partial update for one contest problem's metadata overrides (`setOverride`).
///
/// Omitting a field (`undefined`) leaves it untouched; passing `null` removes that override
/// (restoring the library/contest default); passing a value equal to the library/contest
/// default automatically deletes the override.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverridePatchJs {
    pub title: Patch<String>,
    pub time: Patch<String>,
    pub memory: Patch<String>,
    pub input: Patch<String>,
    pub output: Patch<String>,
    pub show_metadata: Patch<bool>,
    pub options_json: Option<String>,
}

impl OverridePatchJs {
    pub fn into_core(self) -> Result<OverridePatch, String> {
        let options = parse_namespaced_options_json(self.options_json.as_deref())?;
        Ok(OverridePatch {
            title: self.title,
            limits: LimitsPatch {
                time: self.time,
                memory: self.memory,
                input: self.input,
                output: self.output,
            },
            show_metadata: self.show_metadata,
            options,
        })
    }
}

#[cfg(feature = "nsh")]
impl JsValue for ProblemMetaPatchJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("ProblemMetaPatchJs", |types| {
            let source_ty = ProblemSourceJs::ts_type(types);
            format!(
                "/** Partial update for `problem.toml` via `toml_edit`. Omitting a nullable field leaves it untouched; passing `null` clears it. */\n\
export interface ProblemMetaPatchJs {{\n  \
  title?: string;\n  \
  /** Difficulty 1..5 (`null` clears). */\n  \
  difficulty?: number | null;\n  \
  tags?: (string)[];\n  \
  /** Author (`null` clears). */\n  \
  author?: string | null;\n  \
  /** Time limit (`null` clears). */\n  \
  time?: string | null;\n  \
  /** Memory limit (`null` clears). */\n  \
  memory?: string | null;\n  \
  /** Input filename (`null` clears). */\n  \
  input?: string | null;\n  \
  /** Output filename (`null` clears). */\n  \
  output?: string | null;\n  \
  sources?: ({source_ty})[];\n  \
  /** JSON-encoded namespaced template options patch: `{{ [tpl]: {{ [key]: value | null }} }}`. */\n  \
  templateOptionsJson?: string;\n\
}}"
            )
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an object"));
        }
        Ok(Self {
            title: read_opt_field(value, "title")?,
            difficulty: read_patch_field(value, "difficulty")?,
            tags: read_opt_field(value, "tags")?,
            author: read_patch_field(value, "author")?,
            time: read_patch_field(value, "time")?,
            memory: read_patch_field(value, "memory")?,
            input: read_patch_field(value, "input")?,
            output: read_patch_field(value, "output")?,
            sources: read_opt_field(value, "sources")?,
            template_options_json: read_opt_field(value, "templateOptionsJson")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        write_opt_field(host, obj, "title", &self.title)?;
        write_patch_field(host, obj, "difficulty", &self.difficulty)?;
        write_opt_field(host, obj, "tags", &self.tags)?;
        write_patch_field(host, obj, "author", &self.author)?;
        write_patch_field(host, obj, "time", &self.time)?;
        write_patch_field(host, obj, "memory", &self.memory)?;
        write_patch_field(host, obj, "input", &self.input)?;
        write_patch_field(host, obj, "output", &self.output)?;
        write_opt_field(host, obj, "sources", &self.sources)?;
        write_opt_field(
            host,
            obj,
            "templateOptionsJson",
            &self.template_options_json,
        )?;
        Ok(owned)
    }
}

#[cfg(feature = "nsh")]
impl JsValue for ContestMetaPatchJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("ContestMetaPatchJs", |_| {
            "/** Partial update for `contest.toml` metadata via `toml_edit`. Omitting a nullable field leaves it untouched; passing `null` clears it. */\n\
export interface ContestMetaPatchJs {\n  \
  name?: string;\n  \
  /** Location (`null` clears). */\n  \
  location?: string | null;\n  \
  /** Date (`null` clears). */\n  \
  date?: string | null;\n  \
  /** Cover author line (`null` clears). */\n  \
  author?: string | null;\n  \
  /** `\"chinese\"` or `\"english\"`. */\n  \
  language?: string;\n  \
  showMetadata?: boolean;\n  \
  /** Explicit cover toggle (`null` resets to auto: enabled when 2+ problems). */\n  \
  cover?: boolean | null;\n  \
  blankPages?: boolean;\n  \
  /** Template ID (`null` restores workspace default). */\n  \
  template?: string | null;\n  \
  /** Editorial template ID (`null` clears to inherit workspace editorial default or statement template). */\n  \
  editorialTemplate?: string | null;\n  \
  /** JSON-encoded namespaced template options patch: `{ [tpl]: { [key]: value | null } }`. */\n  \
  templateOptionsJson?: string;\n\
}"
            .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an object"));
        }
        Ok(Self {
            name: read_opt_field(value, "name")?,
            location: read_patch_field(value, "location")?,
            date: read_patch_field(value, "date")?,
            author: read_patch_field(value, "author")?,
            language: read_opt_field(value, "language")?,
            show_metadata: read_opt_field(value, "showMetadata")?,
            cover: read_patch_field(value, "cover")?,
            blank_pages: read_opt_field(value, "blankPages")?,
            template: read_patch_field(value, "template")?,
            editorial_template: read_patch_field(value, "editorialTemplate")?,
            template_options_json: read_opt_field(value, "templateOptionsJson")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        write_opt_field(host, obj, "name", &self.name)?;
        write_patch_field(host, obj, "location", &self.location)?;
        write_patch_field(host, obj, "date", &self.date)?;
        write_patch_field(host, obj, "author", &self.author)?;
        write_opt_field(host, obj, "language", &self.language)?;
        write_opt_field(host, obj, "showMetadata", &self.show_metadata)?;
        write_patch_field(host, obj, "cover", &self.cover)?;
        write_opt_field(host, obj, "blankPages", &self.blank_pages)?;
        write_patch_field(host, obj, "template", &self.template)?;
        write_patch_field(host, obj, "editorialTemplate", &self.editorial_template)?;
        write_opt_field(
            host,
            obj,
            "templateOptionsJson",
            &self.template_options_json,
        )?;
        Ok(owned)
    }
}

#[cfg(feature = "nsh")]
impl JsValue for OverridePatchJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("OverridePatchJs", |_| {
            "/** Partial update for one contest item's metadata overrides (`setOverride`). Omitting a field leaves it untouched; passing `null` clears that override; passing the original library/contest value auto-deletes the override. */\n\
export interface OverridePatchJs {\n  \
  title?: string | null;\n  \
  time?: string | null;\n  \
  memory?: string | null;\n  \
  input?: string | null;\n  \
  output?: string | null;\n  \
  showMetadata?: boolean | null;\n  \
  /** JSON-encoded namespaced problem-scope template options patch: `{ [tpl]: { [key]: value | null } }`. */\n  \
  optionsJson?: string;\n\
}"
            .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an object"));
        }
        Ok(Self {
            title: read_patch_field(value, "title")?,
            time: read_patch_field(value, "time")?,
            memory: read_patch_field(value, "memory")?,
            input: read_patch_field(value, "input")?,
            output: read_patch_field(value, "output")?,
            show_metadata: read_patch_field(value, "showMetadata")?,
            options_json: read_opt_field(value, "optionsJson")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        write_patch_field(host, obj, "title", &self.title)?;
        write_patch_field(host, obj, "time", &self.time)?;
        write_patch_field(host, obj, "memory", &self.memory)?;
        write_patch_field(host, obj, "input", &self.input)?;
        write_patch_field(host, obj, "output", &self.output)?;
        write_patch_field(host, obj, "showMetadata", &self.show_metadata)?;
        write_opt_field(host, obj, "optionsJson", &self.options_json)?;
        Ok(owned)
    }
}

#[cfg(feature = "nsh")]
pub(crate) fn read_opt_field<T: JsValue>(obj: JsIn<'_>, key: &str) -> Result<Option<T>, PropError> {
    let field = obj.field(key)?;
    let v = field.get();
    if v.is_nullish() {
        Ok(None)
    } else {
        T::from_js(v)
            .map(Some)
            .map_err(|e| PropError(format!("`{key}`: {e}")))
    }
}

#[cfg(feature = "nsh")]
pub(crate) fn read_patch_field<T: JsValue>(
    obj: JsIn<'_>,
    key: &str,
) -> Result<Patch<T>, PropError> {
    let field = obj.field(key)?;
    let v = field.get();
    match v.kind() {
        JsKind::Undefined => Ok(Patch::Keep),
        JsKind::Null => Ok(Patch::Clear),
        _ => T::from_js(v)
            .map(Patch::Set)
            .map_err(|e| PropError(format!("`{key}`: {e}"))),
    }
}

#[cfg(feature = "nsh")]
pub(crate) fn write_opt_field<T: JsValue>(
    host: &dyn JsHost,
    obj: nsh_core::element::JsRaw,
    key: &str,
    val: &Option<T>,
) -> Result<(), PropError> {
    if let Some(v) = val {
        host.set_field(obj, key, v.to_js(host)?.into_raw())?;
    }
    Ok(())
}

#[cfg(feature = "nsh")]
pub(crate) fn write_patch_field<T: JsValue>(
    host: &dyn JsHost,
    obj: nsh_core::element::JsRaw,
    key: &str,
    val: &Patch<T>,
) -> Result<(), PropError> {
    match val {
        Patch::Keep => {}
        Patch::Clear => host.set_field(obj, key, host.null())?,
        Patch::Set(v) => host.set_field(obj, key, v.to_js(host)?.into_raw())?,
    }
    Ok(())
}

/// Parses a JSON object `{ "<template-id>": { "<key>": <value | null> } }` into Core patches.
pub(crate) fn parse_namespaced_options_json(
    raw: Option<&str>,
) -> Result<BTreeMap<String, TemplateOptionsPatch>, String> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(BTreeMap::new());
    };
    let root: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid template options JSON: {e}"))?;
    let Some(outer) = root.as_object() else {
        return Err("template options JSON must be an object".into());
    };
    let mut out = BTreeMap::new();
    for (tpl, val) in outer {
        let Some(inner) = val.as_object() else {
            return Err(format!("options for template {tpl:?} must be an object"));
        };
        let mut fields = TemplateOptionsPatch::new();
        for (key, fv) in inner {
            if fv.is_null() {
                fields.insert(key.clone(), Patch::Clear);
            } else {
                let parsed = match fv {
                    serde_json::Value::Bool(b) => TemplateOptionValue::Bool(*b),
                    serde_json::Value::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            TemplateOptionValue::Int(i)
                        } else if let Some(f) = n.as_f64() {
                            TemplateOptionValue::Float(f)
                        } else {
                            return Err(format!("invalid numeric value for {key:?}"));
                        }
                    }
                    serde_json::Value::String(s) => TemplateOptionValue::String(s.clone()),
                    serde_json::Value::Array(arr) => {
                        let mut lines = Vec::with_capacity(arr.len());
                        for item in arr {
                            let s = item.as_str().ok_or_else(|| {
                                format!("array option {key:?} must contain strings")
                            })?;
                            lines.push(s.to_owned());
                        }
                        TemplateOptionValue::Lines(lines)
                    }
                    _ => return Err(format!("unsupported option value type for {key:?}")),
                };
                fields.insert(key.clone(), Patch::Set(parsed));
            }
        }
        out.insert(tpl.clone(), fields);
    }
    Ok(out)
}

// ---- Conversion helpers ----------------------------------------------------------------

pub(crate) fn limits_to_js(limits: &Limits) -> LimitsJs {
    LimitsJs {
        time: limits.time.clone(),
        memory: limits.memory.clone(),
        input: limits.input.clone(),
        output: limits.output.clone(),
    }
}

pub(crate) fn source_to_js(source: &Source) -> ProblemSourceJs {
    ProblemSourceJs {
        platform: source.platform.clone(),
        id: source.id.clone(),
        url: source.url.clone(),
        difficulty: source.difficulty.clone(),
    }
}

pub(crate) fn diff_kind_str(kind: DiffKind) -> &'static str {
    match kind {
        DiffKind::StatementChanged => "statement_changed",
        DiffKind::SamplesChanged => "samples_changed",
        DiffKind::EditorialChanged => "editorial_changed",
        DiffKind::AssetsChanged => "assets_changed",
        DiffKind::AttachmentsChanged => "attachments_changed",
        DiffKind::TypstHelpersChanged => "typst_helpers_changed",
        DiffKind::PackageChanged => "package_changed",
        DiffKind::MetaChanged => "meta_changed",
        DiffKind::ProblemDeleted => "problem_deleted",
    }
}

pub(crate) fn extract_report(
    report: &publish::Report,
) -> (Option<String>, Vec<PreviewDiagnostic>, Vec<PreviewStart>) {
    let diagnostics = report
        .diagnostics
        .iter()
        .map(|d| PreviewDiagnostic {
            severity: d.severity.into(),
            code: d.code.clone(),
            message: d.message.clone(),
            file: d.file.clone(),
            line: d.line.map(|l| l as u32),
            column: d.column.map(|c| c as u32),
            page: d.page.map(|p| p.saturating_sub(1) as u32),
        })
        .collect();
    let starts = report
        .problems
        .iter()
        .map(|p| PreviewStart {
            label: p.label.clone(),
            id: p.id.clone(),
            page: p.first.saturating_sub(1) as u32,
            first: p.first as u32,
            count: p.count as u32,
        })
        .collect();
    let error = first_error(report);
    (error, diagnostics, starts)
}

/// The first error, `file:line: message`.
pub(crate) fn first_error(report: &publish::Report) -> Option<String> {
    let d = report.diagnostics.iter().find(|d| d.is_error())?;
    Some(match (&d.file, d.line) {
        (Some(f), Some(l)) => format!("{f}:{l}: {}", d.message),
        _ => d.message.clone(),
    })
}

// ---- Editor styling -----------------------------------------------------------------

/// One styled span of a Markdown source (`markdownSpans`), as editor positions: 0-based
/// lines and UTF-16 columns, `end` not included.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct MarkdownSpanJs {
    /// `heading`, `strong`, `emphasis`, `strikethrough`, `inlineMath`, `displayMath`,
    /// `mathCommand`, `mathOperator`, `code`, `codeBlock`, `codeComment`, `codeString`,
    /// `codeKeyword`, `codeNumber`, `link`, `url`, `table` or `markup`.
    pub kind: String,
    /// A heading's level (1–6); 0 otherwise.
    pub level: u32,
    pub start_line: u32,
    pub start_column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

// ---- Asset library, cold-start snapshot & diagnostics -------------------------------

/// One exact Markdown reference to a problem asset.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AssetReferenceJs {
    /// Workspace-relative file path (e.g. `"problems/a/statement.md"`).
    pub file: String,
    /// 1-based line number.
    pub line: u32,
    /// Optional `{width=NN%}` percentage.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub width_pct: Option<f64>,
}

/// One image/asset file inside a problem's `assets/` directory.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ProblemAssetJs {
    pub name: String,
    /// Path relative to the problem directory, e.g. `"assets/fig.png"`.
    pub rel_path: String,
    /// Absolute path on disk.
    pub abs_path: String,
    /// Absolute path to a cached 336px PNG thumbnail under `.xcpc/thumbs/`, if available.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub thumb_path: Option<String>,
    /// File size in bytes.
    pub bytes: f64,
    /// Image pixel width when readable (PNG/JPEG/WEBP/SVG).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub width: Option<u32>,
    /// Image pixel height when readable (PNG/JPEG/WEBP/SVG).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub height: Option<u32>,
    /// Whether `statement*.md` or `editorial.md` currently references this asset.
    pub referenced: bool,
    /// Exact Markdown reference locations for this asset.
    pub references: Vec<AssetReferenceJs>,
}

/// Result of batch-cleaning unreferenced assets in a problem.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CleanUnusedAssetsResultJs {
    pub ok: bool,
    /// Filenames removed.
    pub removed: Vec<String>,
    /// Total bytes freed.
    pub freed_bytes: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// Restored cold-start preview snapshot from `<dataDir>/snapshots/`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ColdStartSnapshotJs {
    /// Raw JSON metadata string recorded at save time.
    pub meta_json: String,
    pub workspace: String,
    pub target: String,
    pub id: String,
    pub book: String,
    pub zoom: f64,
    pub scroll_y: f64,
    /// Pre-registered `PreviewPage[]` ready for `<PageImage layers={...} />`.
    pub pages: Vec<PreviewPage>,
}

/// Build and environment diagnostics for the About view (`Preview.aboutInfo()`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AboutInfoJs {
    pub version: String,
    pub commit: String,
    pub build_date: String,
    pub is_dev: bool,
    pub os: String,
    pub arch: String,
    pub font_source: String,
}

/// Offline performance trace recorder status (`Preview.traceStatus()`).
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TraceStatusJs {
    pub enabled: bool,
    pub event_count: u32,
    pub dropped_count: u32,
    pub rust_now_us: f64,
}

/// Result of exporting a merged Rust + JS Chrome Trace JSON file.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TraceExportResultJs {
    pub ok: bool,
    pub cancelled: bool,
    pub path: Option<String>,
    pub bytes: u32,
    pub error: Option<String>,
}

// ---- Phase 3A: Local Polygon toolchain & package build ---------------------------------

/// One detected C++ compiler binary on the host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct DetectedCompilerJs {
    pub name: String,
    pub path: String,
    pub version: String,
    /// `"gpp"`, `"clangpp"`, or `"other"`.
    pub kind: String,
}

/// Structured host C++ toolchain detection result for Settings -> Toolchain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ToolchainStatusJs {
    pub compilers: Vec<DetectedCompilerJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub active: Option<DetectedCompilerJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub override_path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub env_override: Option<String>,
    pub install_guide: String,
    /// Copyable install commands for this system only (Settings → Toolchain).
    pub install_commands: Vec<InstallCommandJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// One copyable way to install a C++ compiler on this system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InstallCommandJs {
    pub label: String,
    pub command: String,
}

/// Read-only inspection result for a problem package (`inspectPackage`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PackageInspectionResultJs {
    pub ok: bool,
    pub has_package: bool,
    /// `"not_a_package"`, `"verified_fresh"`, `"stale"`, `"unverified"`, or `"failed"`.
    pub freshness_status: String,
    /// JSON-serialized `xcpc_judge::PackageInspection` payload (empty on error).
    pub inspection_json: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of scaffolding a problem package (`initPackage`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PackageInitResultJs {
    pub ok: bool,
    pub created_files: Vec<String>,
    pub skipped_files: Vec<String>,
    pub updated_problem_toml: bool,
    /// Refreshed JSON-serialized `xcpc_judge::PackageInspection` when `ok` is true.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub inspection_json: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// Snapshot of the background package build runner (`packageBuildStatus`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PackageBuildStatusJs {
    pub seq: u32,
    pub running: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub slug: Option<String>,
    /// `"debug"` or `"verify"`.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub mode: Option<String>,
    pub cancelled: bool,
    /// `"compiling"`, `"self_testing"`, `"generating"`, `"validating"`, `"running"`, or `"finished"`.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub phase: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
    pub completed: u32,
    pub total: u32,
    /// JSON-serialized `xcpc_judge::BuildReport` once finished.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report_json: Option<String>,
    /// JSON-serialized array of `xcpc_judge::MatrixCell` completed so far during an active run.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub live_cells_json: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Safe bounded head/tail preview of a single test case (`inspectTestCase`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TestCasePreviewJs {
    pub ok: bool,
    pub index: u32,
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub tag: Option<String>,
    pub is_sample: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub gen_cmd: Option<String>,
    pub available_on_disk: bool,
    pub size_bytes: f64,
    pub total_lines: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub total_lines_exact: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub omitted_bytes: Option<f64>,
    pub head: String,
    pub tail: String,
    pub truncated: bool,
    pub ans_available: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ans_source: Option<String>,
    pub ans_size_bytes: f64,
    pub ans_head: String,
    pub ans_tail: String,
    pub ans_truncated: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ans_total_lines: Option<u32>,
    pub std_output_available: bool,
    pub std_output_size_bytes: f64,
    pub std_output_head: String,
    pub std_output_tail: String,
    pub std_output_truncated: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rule_index: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub file_rel: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Bounded read result for the lightweight in-app quick-editor (`readPackageFile`, max 256 KiB).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PackageFileContentJs {
    pub ok: bool,
    pub content: String,
    pub content_hash: String,
    pub size_bytes: f64,
    pub too_large: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// Result of conflict-checked atomic save for a package file (`savePackageFile`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SavePackageFileResultJs {
    pub ok: bool,
    pub conflict: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub content_hash: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// Result of creating a new package source file (`createPackageSource`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PackageCreateResultJs {
    pub ok: bool,
    pub rel_path: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// Result of adding a hand-written or generator `[[test]]` rule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AddedTestResultJs {
    pub ok: bool,
    pub rule_index: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub file_rel: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub tag: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// Result of normalizing CRLF / BOM / missing trailing newline across hand-written inputs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NormalizeDirtyResultJs {
    pub ok: bool,
    pub fixed: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

// ---- Phase 3B: Polygon import & OJ package export --------------------------------------

/// Non-fatal warning emitted during Polygon import or OJ package export.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PackageWarningJs {
    pub code: String,
    pub message: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub path: Option<String>,
}

impl From<xcpc_packages::PackageWarning> for PackageWarningJs {
    fn from(w: xcpc_packages::PackageWarning) -> Self {
        Self {
            code: w.code,
            message: w.message,
            path: w.path,
        }
    }
}

/// Result of importing a Polygon single-problem or contest ZIP (`pickAndImportPolygon` / `importPolygon`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PolygonImportResultJs {
    pub ok: bool,
    pub cancelled: bool,
    /// `"problem"` or `"contest"` when `ok` is true; empty otherwise.
    pub kind: String,
    /// Imported problem slug (for single problem) or contest ID (for contest).
    pub id: String,
    /// Imported problem title or contest name.
    pub title: String,
    /// All imported problem slugs.
    pub problem_ids: Vec<String>,
    /// Non-fatal structured warnings (e.g. interactive, non-C++, subtasks).
    pub warnings: Vec<PackageWarningJs>,
    /// Human-readable error message when `ok` is false.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    /// Stable machine-readable error code when `ok` is false.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    /// Raw technical detail for "Copy Details" when `ok` is false.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
}

/// Result of exporting a DOMjudge or Hydro OJ package (`exportOjPackage`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExportOjResultJs {
    pub ok: bool,
    /// `"domjudge"` or `"hydro"`.
    pub format: String,
    /// Absolute paths of exported ZIP files.
    pub paths: Vec<String>,
    /// Primary file or directory path to pass to `revealInFolder`.
    pub reveal_path: String,
    /// Non-fatal structured warnings.
    pub warnings: Vec<PackageWarningJs>,
    /// Human-readable error message when `ok` is false.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    /// Stable machine-readable error code when `ok` is false.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    /// Raw technical detail for "Copy Details" when `ok` is false.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
}

impl From<xcpc_judge::DetectedCompiler> for DetectedCompilerJs {
    fn from(c: xcpc_judge::DetectedCompiler) -> Self {
        let kind = match c.kind {
            xcpc_judge::CompilerKind::Gpp => "gpp",
            xcpc_judge::CompilerKind::Clangpp => "clangpp",
            xcpc_judge::CompilerKind::Other => "other",
        };
        Self {
            name: c.name,
            path: c.path,
            version: c.version,
            kind: kind.to_owned(),
        }
    }
}

impl From<xcpc_judge::ToolchainStatus> for ToolchainStatusJs {
    fn from(s: xcpc_judge::ToolchainStatus) -> Self {
        Self {
            compilers: s.compilers.into_iter().map(Into::into).collect(),
            active: s.active.map(Into::into),
            override_path: s.override_path,
            env_override: s.env_override,
            install_guide: s.install_guide,
            install_commands: s
                .install_commands
                .into_iter()
                .map(|c| InstallCommandJs {
                    label: c.label,
                    command: c.command,
                })
                .collect(),
            error: None,
        }
    }
}

// ---- Phase 3B+: Batch mutations, delete & async batch task streaming -------------------

/// Per-problem outcome in a synchronous batch mutation (`batchSetGroup`, `batchEditTags`,
/// `batchSetRating`, `batchAddToContest`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchItemResultJs {
    pub id: String,
    /// `"ok"`, `"skipped"`, or `"failed"`.
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub message: Option<String>,
}

/// Aggregated result of a synchronous batch mutation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchMutationResultJs {
    pub ok: bool,
    pub total: u32,
    pub succeeded: u32,
    pub skipped: u32,
    pub failed: u32,
    pub items: Vec<BatchItemResultJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BatchMutationResultJs {
    pub fn from_report(report: BatchReport) -> Self {
        let items = report
            .items
            .into_iter()
            .map(|item| BatchItemResultJs {
                id: item.id,
                status: batch_item_status_str(item.status).to_owned(),
                code: item.code,
                message: item.message,
            })
            .collect();
        Self {
            ok: report.ok,
            total: report.total as u32,
            succeeded: report.succeeded as u32,
            skipped: report.skipped as u32,
            failed: report.failed as u32,
            items,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            code: Some(code.into()),
            ..Default::default()
        }
    }

    pub fn from_storage_err(err: xcpc_storage::Error) -> Self {
        Self::err(err.code(), err.human_message())
    }
}

/// Per-problem outcome in `batchDeleteProblems`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchDeleteItemJs {
    pub id: String,
    /// `"ok"`, `"skipped"`, or `"failed"`.
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub message: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub referencing_contests: Vec<String>,
}

/// Aggregated result of `batchDeleteProblems`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchDeleteResultJs {
    pub ok: bool,
    pub total: u32,
    pub deleted: u32,
    pub skipped: u32,
    pub failed: u32,
    pub items: Vec<BatchDeleteItemJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BatchDeleteResultJs {
    pub fn from_report(report: BatchReport) -> Self {
        let items = report
            .items
            .into_iter()
            .map(|item| BatchDeleteItemJs {
                id: item.id,
                status: batch_item_status_str(item.status).to_owned(),
                code: item.code,
                message: item.message,
                referencing_contests: item.referencing_contests,
            })
            .collect();
        Self {
            ok: report.ok,
            total: report.total as u32,
            deleted: report.succeeded as u32,
            skipped: report.skipped as u32,
            failed: report.failed as u32,
            items,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            code: Some(code.into()),
            ..Default::default()
        }
    }

    pub fn from_storage_err(err: xcpc_storage::Error) -> Self {
        Self::err(err.code(), err.human_message())
    }
}

fn batch_item_status_str(status: BatchItemStatus) -> &'static str {
    match status {
        BatchItemStatus::Ok => "ok",
        BatchItemStatus::Skipped => "skipped",
        BatchItemStatus::Failed => "failed",
    }
}

/// Request payload for `startBatchExport`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchExportRequestJs {
    /// `"domjudge"`, `"hydro"`, or `"merged_pdf"`.
    pub format: String,
    pub problem_ids: Vec<String>,
    /// Optional booklet title (used by `"merged_pdf"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    /// Optional language (`"chinese"` / `"zh"` or `"english"` / `"en"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub language: Option<String>,
    /// Optional book kind (`"statements"` or `"editorial"`, used by `"merged_pdf"`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub book: Option<String>,
    /// Optional output path (workspace-relative for in-workspace export, or absolute path
    /// for `"merged_pdf"` external save).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub output_path: Option<String>,
}

/// Result of starting an async background batch task (`startBatchBuild` / `startBatchExport`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchStartResultJs {
    pub ok: bool,
    /// Monotonic task ID to pass to `nextBatchEvent(taskId)`; `0` on failure.
    pub task_id: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BatchStartResultJs {
    pub fn ok(task_id: u32) -> Self {
        Self {
            ok: true,
            task_id,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            task_id: 0,
            error: Some(message.into()),
            code: Some(code.into()),
        }
    }
}

/// Per-problem progress/result entry in an async batch build or export task.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchTaskItemJs {
    pub problem_id: String,
    /// `"pending"`, `"running"`, `"passed"`, `"exported"`, `"failed"`, `"skipped"`,
    /// `"error"`, or `"cancelled"`.
    pub status: String,
    pub verified: bool,
    pub elapsed_ms: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub phase: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub message: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub output_path: Option<String>,
}

/// Snapshot of the active or most recently completed background batch task (`batchTaskStatus`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchTaskSnapshotJs {
    pub task_id: u32,
    pub running: bool,
    /// `"idle"`, `"build_verify"`, `"build_debug"`, `"export_domjudge"`, `"export_hydro"`,
    /// or `"export_merged_pdf"`.
    pub kind: String,
    pub cancelled: bool,
    pub total: u32,
    pub completed: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub skipped: u32,
    pub cancelled_count: u32,
    pub elapsed_ms: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub current_problem_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub current_phase: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub current_detail: Option<String>,
    /// Output directory or PDF file path for `revealInFolder`.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub output_path: Option<String>,
    pub items: Vec<BatchTaskItemJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

/// Streaming event yielded by `nextBatchEvent(taskId)`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BatchTaskEventJs {
    /// `"problem_started"`, `"problem_progress"`, `"problem_finished"`, `"cancelled"`,
    /// `"all_finished"`, `"error"`, or `"closed"`.
    pub kind: String,
    pub task_id: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_id: Option<String>,
    pub index: u32,
    pub total: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub phase: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub item: Option<BatchTaskItemJs>,
    pub snapshot: BatchTaskSnapshotJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BatchTaskEventJs {
    pub fn closed(task_id: u32, snapshot: BatchTaskSnapshotJs) -> Self {
        Self {
            kind: "closed".to_owned(),
            task_id,
            snapshot,
            ..Default::default()
        }
    }
}

// ---- Phase 3D: Sanitizer, external trial run, adopt & contest readiness audit ----------

/// Result of picking one or more files via the native file dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PickedPathsJs {
    pub cancelled: bool,
    pub paths: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Opaque JSON + optional Markdown report payload reserved strictly for the 4 dynamic
/// plugin execution endpoints (`plugin_run_tool`, `plugin_run_command`,
/// `plugin_run_importer`, `plugin_run_exporter`), whose output schemas vary by plugin.
///
/// All fixed-schema Core IPC endpoints MUST use typed `#[derive(JsObject)]` DTOs instead.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct JsonReportResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report_json: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub markdown: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl JsonReportResultJs {
    pub fn ok(report_json: Option<String>, markdown: Option<String>) -> Self {
        Self {
            ok: true,
            report_json,
            markdown,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            report_json: None,
            markdown: None,
            error: Some(message.into()),
            code: Some(code.into()),
        }
    }

    /// Maps a training/sync error. A broken user-editable config file yields code
    /// `invalid_config` with the [`xcpc_sync::ConfigFileIssue`] JSON in `report_json`, so the
    /// GUI can name the file and line and offer to open it.
    pub fn from_sync_error(err: &xcpc_sync::SyncError) -> Self {
        match err {
            xcpc_sync::SyncError::ConfigFile(issue) => Self {
                report_json: serde_json::to_string(issue).ok(),
                ..Self::err("invalid_config", err.to_string())
            },
            _ => Self::err("sync_error", err.to_string()),
        }
    }
}

/// Result of adopting an external `.cpp` solution into `problems/<slug>/solutions/`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AdoptSolutionResultJs {
    pub ok: bool,
    pub problem_id: String,
    pub solution_name: String,
    pub target_rel_path: String,
    pub updated_problem_toml: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl AdoptSolutionResultJs {
    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            code: Some(code.into()),
            ..Default::default()
        }
    }
}

/// Result of saving a Markdown report via the native save dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SaveReportResultJs {
    pub ok: bool,
    pub cancelled: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

// ---- Phase 4A: Plugins, OJ Sync & Training Status --------------------------------------

/// Result of resolving an external OJ problem URL via enabled `oj_source` plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ResolvedProblemUrlJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub platform: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub problem_key: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub suggested_slug: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub existing_problem_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of creating (or deduplicating) a problem from a resolved OJ URL.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CreateProblemFromUrlResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub problem_id: String,
    pub existed: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Credential input specification for a plugin in Settings -> Plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginCredentialFieldJs {
    pub name: String,
    pub label: String,
    pub secret: bool,
    pub has_value: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub placeholder: Option<String>,
}

/// One discovered plugin (built-in, local override, or local install) in Settings -> Plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginSummaryJs {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// `"builtin" | "local_override" | "local"`.
    pub origin: String,
    pub enabled: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub pending_trust: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub overrides_builtin: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub has_network: bool,
    pub capabilities: Vec<String>,
    pub domains: Vec<String>,
    pub workspace_read: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub workspace_write: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub has_ui: bool,
    /// Info segments (`nav` / `feed` / `board`) an `info_source` plugin fills.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub provides: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub is_linked: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub link_target: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_repo: Option<String>,
    pub credentials: Vec<PluginCredentialFieldJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub handle: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_error: Option<String>,
    /// Native `[difficulty]` spec from `manifest.toml` (when declared).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub difficulty: Option<crate::training_types::DifficultySpecJs>,
    /// Effective `[rating]` spec (explicit `[rating]` or projected from `[difficulty]`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rating: Option<crate::training_types::RatingSpecJs>,
    /// Native `[oj]` metadata (`short_name`, `handle_placeholder`, `handle_placeholder_en`, `slug_prefix`, `web_login`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub oj: Option<crate::training_types::OjMetaSpecJs>,
    pub web_logged_in: bool,
}

/// Subscribed decentralized plugin repository entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginRepoConfigJs {
    pub url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub name: Option<String>,
}

/// Full snapshot for the Settings -> Plugins panel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginsOverviewJs {
    pub plugins: Vec<PluginSummaryJs>,
    pub repos: Vec<PluginRepoConfigJs>,
    pub auto_sync_on_startup: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_synced_at: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of exporting a built-in plugin to `<dataDir>/plugins/<id>/`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExportPluginResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of installing a plugin from a local directory, ZIP archive, or remote repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InstallPluginResultJs {
    pub ok: bool,
    pub cancelled: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub plugin_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub overview: Option<PluginsOverviewJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Permission preview for one entry in a decentralized plugin repository catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RepoPluginPermissionJs {
    pub domains: Vec<String>,
    pub workspace_read: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub workspace_write: bool,
}

/// One installable plugin entry from a decentralized `index.json` catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RepoPluginEntryJs {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub download_url: String,
    pub sha256: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub capabilities: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub has_ui: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub official: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub permissions: Option<RepoPluginPermissionJs>,
    /// Info segments (`nav` / `feed` / `board`) an `info_source` entry fills.
    #[cfg_attr(feature = "nsh", prop(default))]
    pub provides: Vec<String>,
}

/// Result of fetching a decentralized repository's `index.json` catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RepoCatalogResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub plugins: Vec<RepoPluginEntryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// One failed repository fetch reported alongside aggregated repo catalog results.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct RepoFetchErrorJs {
    pub repo_url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub repo_name: Option<String>,
    pub error: String,
}

/// One plugin entry inside an aggregated multi-repository catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct AggregatedRepoPluginJs {
    pub repo_url: String,
    pub repo_name: String,
    pub entry: RepoPluginEntryJs,
}

/// Aggregated catalog across all subscribed plugin repositories, including per-repo errors.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginRepoCatalogJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub plugins: Vec<AggregatedRepoPluginJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub errors: Vec<RepoFetchErrorJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of running a plugin's `verify(ctx)` action.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VerifyPluginResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub message: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub handle: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub display_name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub uid: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Per-platform result inside [`SyncReportJs`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PlatformSyncReportJs {
    pub platform: String,
    pub handle: String,
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub needs_login: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub reason: Option<String>,
    pub account_synced: bool,
    pub summary_synced: bool,
    pub submissions_synced: u32,
    pub rating_history_synced: u32,
    pub contests_synced: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Aggregated result of `syncOj(platform, full)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SyncReportJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub synced_at: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub platforms: Vec<PlatformSyncReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

// ---- Phase 4B: Training Dashboard, Contests Calendar, Submissions & Ingest -------------

/// Query parameters for `trainingSubmissions(query)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrainingSubmissionsQueryJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub by_problem: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub platform: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub verdict: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub unsolved_only: bool,
    /// Self-rated difficulty range (`1..=5`).
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub min_difficulty: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub max_difficulty: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub tag: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub search: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub limit: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub offset: Option<u32>,
}

/// Result of `trainingLogRecord(reqJson)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ManualLogResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub library_problem_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

// ---- Phase 4C: Toolbox, Plugin UI SDK, Commands & Importer/Exporter --------------------

/// Loaded pure-Web HTML UI entry for `<PluginWebView>` (`loadPluginUiHtml`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginUiHtmlJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub html: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub plugin_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub workspace_read: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub workspace_write: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error_code: Option<String>,
}

/// Result of a permission-checked plugin workspace read query (`pluginWorkspaceQuery`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginWorkspaceResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data_json: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error_code: Option<String>,
}

/// Result of rendering an SVG string to a PNG image via `resvg` (`pluginRenderSvgPng`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginRenderPngResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub png_base64: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Result of synchronous plugin KV read (`pluginKvGet`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginKvResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub found: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub value_json: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Long-polling notification event emitted when plugin files change on disk (`nextPluginChange`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginWatchEventJs {
    /// `"changed"` or `"closed"`.
    pub kind: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub paths: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub changed_plugin_ids: Vec<String>,
}

/// Result of picking and reading a local file via `pluginPickFileDialog`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginPickFileResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub cancelled: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub text: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub content_base64: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// One picked local file returned by `pluginPickFilesDialog`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginPickedFileJs {
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub text: Option<String>,
    pub content_base64: String,
}

/// Result of picking and reading one or more local files via `pluginPickFilesDialog`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PluginPickFilesResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub cancelled: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub files: Vec<PluginPickedFileJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Base64-encoded workspace or note image asset with optional natural dimensions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceAssetJs {
    pub mime_type: String,
    pub base64: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub width: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub height: Option<u32>,
}

/// Result of `read_workspace_asset` and `notes_read_asset`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WorkspaceAssetResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub asset: Option<WorkspaceAssetJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WorkspaceAssetResultJs {
    pub fn ok(asset: WorkspaceAssetJs) -> Self {
        Self {
            ok: true,
            asset: Some(asset),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            asset: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `eject_plugin_template`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct EjectPluginTemplateResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl EjectPluginTemplateResultJs {
    pub fn ok(name: String, path: String) -> Self {
        Self {
            ok: true,
            name: Some(name),
            path: Some(path),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            name: None,
            path: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Parses a JS difficulty level (`1..=5`); anything else is `None`.
pub fn difficulty_from_js(v: Option<u32>) -> Option<xcpc_domain::Difficulty> {
    v.and_then(|v| xcpc_domain::Difficulty::from_level(i64::from(v)))
}

/// A difficulty as its JS level (`1..=5`).
pub fn difficulty_to_js(d: Option<xcpc_domain::Difficulty>) -> Option<u32> {
    d.map(|d| u32::from(d.level()))
}
