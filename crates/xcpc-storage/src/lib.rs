//! The workspace directory: the single source of truth (docs/architecture.md §5).
//!
//! Every file access goes through a [`Workspace`], which enforces the safety
//! boundary for the GUI, the CLI and MCP alike (§7.3):
//!
//! - paths are relative to the workspace and may not leave it, through `..` or a
//!   symbolic link;
//! - writes are atomic: a temporary file in the same directory, then a rename;
//! - a frozen contest's directory, its snapshot included, is read-only;
//! - a workspace opened read-only refuses every write.
//!
//! Errors carry a stable [`Error::code`] for `--json` and MCP.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
pub use xcpc_domain::EditorialSummary;
use xcpc_domain::{
    AuditConfig, ContestItem, ContestMeta, Difficulty, Language, MAX_CONTEST_PROBLEMS,
    MAX_GROUP_NAME_CHARS, PracticeGroups, Problem, ProblemMeta, ProblemSource, Sample,
    SampleInventory, Statement, SyncedProblemStatus, TemplateOptionValue, TemplateOptionsMap,
    TextFile, TrainingBindings, TrainingLogEntry, TrainingStatus, check_id, derive_training_status,
    normalize_group_name, normalize_training_key, resolve_manual_status,
};

pub mod assets;
pub mod bundler;
pub mod code_hash;
pub mod edit;
pub mod example;
mod example_en;
mod example_packages;
mod example_snippets;
pub mod index;
pub mod notes;
pub mod practice;
pub mod profile;
pub mod snippets;
pub mod vp;
pub mod watcher;

pub use assets::{
    ASSET_MARKDOWN_DOCS, AssetEntry, AssetRef, CleanUnusedFailure, CleanUnusedResult,
    RenameAssetResult, ScannedAssetRef, is_existing_asset_name, is_safe_asset_name,
    is_windows_reserved_name, read_image_dimensions,
};
pub use bundler::{
    ParsedInclude, SnippetDag, bundle_local_file, bundle_local_source, bundle_snippet,
    bundle_workspace_code, parse_local_includes, parse_snippet_deps_from_code,
    snippet_declared_names, used_snippets,
};
pub use code_hash::{
    compute_cpp_hash_6, extract_snippet_slug_from_include, md5_digest, md5_hex_6,
    preprocess_printed_code, strip_cpp_comments,
};
pub use edit::CreateProblemOptions;
pub use example::{
    init_example_workspace, init_example_workspace_with_options,
    init_example_workspace_with_template,
};
pub use index::{IndexedFrozenItem, WorkspaceIndex};
pub use notes::{
    MAX_NOTE_ASSET_BYTES, NOTE_LINK_KINDS, NOTES_ASSETS_DIR, NOTES_DIR, Note, NoteAssetImport,
    NoteLinks, NotesIndex, check_note_id, extract_note_tags, is_link_kind_alias, is_note_image_ext,
};
pub use practice::{
    CompanionBatch, CompanionListener, CompanionTask, CompanionTest, DEFAULT_COMPANION_PORT,
    DEFAULT_PRACTICE_CHECKER, DEFAULT_PRACTICE_MEMORY_LIMIT_MB, DEFAULT_PRACTICE_SKELETON,
    DEFAULT_PRACTICE_SOURCE_FILE, DEFAULT_PRACTICE_TIME_LIMIT_MS, PRACTICE_META_FILE,
    ParsedPracticeTarget, PracticeConfig, PracticeMeta, PracticeProblemEntry, PracticeProblemSpec,
    PracticeTargetKind, PracticeTemplateSource, ResolvedPracticeTemplate, default_platform_aliases,
    detect_practice_dir, expand_tilde, find_existing_practice_problem,
    global_practice_template_path, ingest_companion_task, is_safe_source_filename,
    listen_companion_once, listen_companion_with_callback, open_or_create_practice_problem,
    parse_practice_target, read_practice_meta, render_practice_rel_path,
    render_practice_rel_path_titled, render_practice_rel_path_with, render_practice_source_file,
    render_practice_source_file_now, resolve_practice_template, save_hack_to_samples,
    scan_practice_problems, validate_practice_path_template, workspace_practice_template_path,
    write_practice_meta,
};
pub use profile::{
    STARTER_WORKSPACE_INFO_TOML, STARTER_WORKSPACE_PROFILE_TOML, WORKSPACE_CACHE_DIR,
    WORKSPACE_CONFIG_SCHEMA_VERSION, WORKSPACE_INFO_REL_PATH, WORKSPACE_PROFILE_REL_PATH,
    WORKSPACE_THEME_REL_PATH, WorkspaceAppearanceProfile, WorkspaceCustomNavEntry,
    WorkspaceExtensionPlugin, WorkspaceExtensionRepo, WorkspaceExtensionsProfile,
    WorkspaceInfoConfig, WorkspaceInfoSource, WorkspaceInfoSourceFilter, WorkspacePracticeProfile,
    WorkspaceProfile, gitignore_ignores_whole_xcpc, gitignore_text_ignores_whole_xcpc,
    parse_workspace_info_config, parse_workspace_profile, write_workspace_info_toml,
    write_workspace_profile_toml,
};
pub use snippets::{
    DEFAULT_HASH_INTERVAL, SNIPPETS_HEADER_REL_PATH, snippets_header_text,
    snippets_header_text_with_skipped,
};
pub use vp::{
    TRAINING_VP_DIR, VP_SCHEMA_VERSION, WorkspaceVpRun, WorkspaceVpSessionFile,
    check_vp_session_id, sanitize_vp_session_id,
};
pub use watcher::{SelfWriteTracker, WatchEvent, WorkspaceWatcher};

/// The file that marks a workspace's root.
pub const WORKSPACE_FILE: &str = "workspace.toml";

/// Workspace-relative path of the append-only training status log (`training/logs.jsonl`).
pub const TRAINING_LOGS_REL_PATH: &str = "training/logs.jsonl";

/// Workspace-relative path of the board-contest → OJ contest bindings (`training/bindings.json`).
pub const TRAINING_BINDINGS_REL_PATH: &str = "training/bindings.json";

/// Workspace-relative path of the self-rated training difficulties (`training/difficulty.toml`).
pub const TRAINING_DIFFICULTY_REL_PATH: &str = "training/difficulty.toml";

/// Workspace-relative path of the custom 做题 groups (`training/practice-groups.json`).
pub const PRACTICE_GROUPS_REL_PATH: &str = "training/practice-groups.json";

/// Workspace-relative directory storing local advisory lock files (`.xcpc/cache/locks/`).
/// Covered by `.gitignore` and ignored by the workspace file watcher.
pub const WORKSPACE_LOCKS_DIR: &str = ".xcpc/cache/locks";

/// Workspace-relative directory storing temporary staging trees (`.xcpc/cache/tmp/`).
/// Covered by `.gitignore` and ignored by the workspace file watcher.
pub const WORKSPACE_TMP_DIR: &str = ".xcpc/cache/tmp";

/// Target entity kind for [`Workspace::commit_staged_import`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImportEntityKind {
    Problem,
    Contest,
}

impl ImportEntityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportEntityKind::Problem => "problem",
            ImportEntityKind::Contest => "contest",
        }
    }

    pub fn dir_prefix(self) -> &'static str {
        match self {
            ImportEntityKind::Problem => "problems",
            ImportEntityKind::Contest => "contests",
        }
    }
}

/// One entity directory (`problems/<id>` or `contests/<id>`) staged in memory for
/// transactional commit via [`Workspace::commit_staged_import`].
#[derive(Debug, Clone)]
pub struct StagedImportEntity {
    pub kind: ImportEntityKind,
    pub id: String,
    /// Relative paths inside `problems/<id>/` or `contests/<id>/` mapped to file bytes.
    pub files: BTreeMap<String, Vec<u8>>,
}

/// RAII guard holding an exclusive OS advisory lock on a file under `.xcpc/cache/locks/`.
///
/// The lock file is intentionally left in place when unlocked to avoid inode-unlink races
/// between concurrent callers.
#[derive(Debug)]
pub struct WorkspaceLock {
    file: fs::File,
}

impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn lock_file_name(scope: &str) -> String {
    if !scope.is_empty()
        && scope.len() <= 64
        && scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return format!("{scope}.lock");
    }
    let prefix: String = scope
        .chars()
        .take(48)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let hash = &content_hash(scope.as_bytes())[..12];
    if prefix.is_empty() {
        format!("lock-{hash}.lock")
    } else {
        format!("{prefix}-{hash}.lock")
    }
}

/// Static workspace-level `AGENTS.md` written by [`init_workspace`] when absent.
/// Once created, it belongs to the user and is never overwritten.
pub const WORKSPACE_AGENTS_MD: &str = r#"# XCPC Workspace Guide

This directory is an **XCPC Workstation** workspace (`workspace.toml` marks the root).

## Directory Layout

```text
workspace.toml           # Workspace root marker & settings
problems/<slug>/         # One directory per problem (slug = immutable ID)
  problem.toml           # Metadata, [limits], [[source]], [package], [[test]], [solutions.*]
  statement.md           # Or statement.zh.md / statement.en.md (Markdown + $LaTeX$)
  editorial.md           # Optional A4 editorial
  samples/               # 01.in, 01.ans, ... (single source of truth; auto-included as leading tests)
  assets/                # Figures referenced by relative path: ![](assets/fig.png)
  validator.cpp          # Input validator (required for strict verify)
  checker.cpp            # Optional custom checker (default: wcmp, or builtin ncmp/fcmp/lcmp/rcmp4/rcmp6/rcmp9/yesno/nyesno)
  generators/<name>.cpp  # Deterministic testlib.h generators
  solutions/<name>.cpp   # std (main = true), brute/alt solutions, targeted wrong solutions
  tests/
    *.in                 # Hand-written tests & stress counterexamples (stress-<n>.in)
    validator/valid/*.in # Validator self-tests that must pass
    validator/invalid/*.in # Validator self-tests that must fail
    checker/{ok,wa,pe}-*/{in,out,ans} # Custom checker self-tests
contests/<id>/
  contest.toml           # Contest metadata, ordered [[problem]] live refs + metadata overrides
  snapshot/              # Created when frozen (read-only archive, committed to Git)
templates/               # Workspace Typst templates (committed to Git)
  preamble.typ           # Optional workspace-level Typst preamble injected after template show rule
training/
  logs.jsonl             # Append-only training status log
  bindings.json          # VP contest -> OJ contest bindings
  difficulty.toml        # Self-rated problem difficulty
  skill-states.toml      # Manual algorithm skill-tree states
  practice-groups.json   # Custom practice groups
  sheets/*.toml          # Custom problem sheets
  vp/<session_id>.json   # Virtual participation sessions & runs (committed to Git)
practice/
  template.cpp           # Optional workspace C++ skeleton template (overrides global template)
notes/                   # Markdown notes & image assets
snippets/                # Verified algorithm snippet library
trds/                    # Team Reference Document (TRD) definitions
build/                   # Generated PDFs & package build reports (gitignored)
.xcpc/                   # Optional portable personal workspace config (profile.toml, info.toml, theme.toml)
  cache/                 # Strictly local derived caches (thumbs/; gitignored)
.agents/skills/          # Optional project skills for external assistants
```

## Optional Skills for External Assistants

From the workspace root, run `npx skills add lihaoze123/xcpc-workstation --skill "*"` and choose the target agents and project scope. Review local changes before reinstalling. The desktop assistant already includes the official skills.

## Authoring Rules

- **Problem IDs**: lowercase ASCII letters, digits, `-`, `_`, starting with a letter or digit (`<= 64` chars). Never rename a problem directory after creation.
- **Statements**: use level-2 Markdown headings (`## 输入格式` / `## Input`, `## 输出格式` / `## Output`, `## 交互` / `## Interaction`, `## 提示` / `## Note`). Samples are rendered automatically from `samples/`.
- **Contests**: live references with metadata-only overrides (`title`, `[problem.limits]`, `show-metadata`). Labels `A`–`Z` (max 26 problems) follow the order in `contest.toml`.
- **Frozen contests**: strictly read-only (including `snapshot/`). Unfreezing requires human confirmation via the GUI or `xcpc contest unfreeze` and is not available over MCP.
- **Static/dynamic separation**: `xcpc check` and `xcpc contest freeze` never compile or execute C++ silently. Problems with packages must pass `xcpc package build <slug> --strict` (producing a fresh verified report) before checking or freezing succeeds.

## Local Polygon Workflow & Anti-Cheating Discipline

Use the **`xcpc-problem-creator`** skill when available for end-to-end problem authoring: statement & samples → `validator.cpp` + self-tests → `std.cpp` + independent `brute.cpp` + `stress_package` → adversarial generators & wrong solutions → `build_package(mode: "verify")` → editorial & PDF visual self-check.

**Non-negotiable discipline** (when verification fails, fix the root cause — never bypass the gate):
1. **Never relax `[limits]`** (`time` / `memory`) without explicit user approval just to make `std` pass the `<= 50%` time-limit margin or avoid TLE/MLE.
2. **Never delete or skip failing test cases** from `[[test]]` to make the build green.
3. **Never loosen `expect`** (e.g. changing `expect = "WA"` to `["AC", "WA"]`, or allowing a reference AC solution to fail).
4. **Never write an empty `validator.cpp` or fake `checker.cpp`**: both must have genuine passing and failing self-tests.
5. **Never silently overwrite manual `samples/NN.ans`**; manual sample answers are validated alongside `std` output.
6. **Never treat `mode: "debug"` as acceptance**: only a full `build_package(mode: "verify")` / `xcpc package build <id> --strict` issues `verified = true`.

## Post-Contest Review & Training Planning

Use the **`xcpc-training-review`** skill when available (paired with MCP resource `xcpc://guides/training-and-vp`) for post-contest VP review, weakness diagnosis & weekly planning (`training/sheets/*.toml`, `training/difficulty.toml`, `training/skill-states.toml`, `training/vp/*.json`), and crystallizing solved notes into `notes/` & `snippets/`.

**Discipline**: `xcpc-training-review` focuses on post-contest review, weakness diagnosis, planning, and knowledge crystallization without proactively writing solutions or spoiling problems; when the user explicitly requests local sample testing or stress testing during daily practice, the shared tool core exposes `run_practice` and `stress_practice` (blocked under `--read-only`).

## CLI & MCP

- Publishing & Contests:
  - `xcpc init [dir] [--example]`
  - `xcpc check <problem|contest> <id> [--editorial] [--json]`
  - `xcpc build <problem|contest> <id> [--editorial]`
  - `xcpc render <problem|contest> <id> [--page N]`
  - `xcpc search` / `xcpc show` / `xcpc contest compose|override|freeze|unfreeze`
- Local Polygon Packages:
  - `xcpc package init <id> [--json]`
  - `xcpc package build <id> [--strict] [--tests <list>] [--solutions <list>] [--jobs N] [--json]`
  - `xcpc package stress <id> --gen <name> --args "<args>" [--solutions <list>] [--max-iter N] [--timeout S] [--json]`
- MCP Server (`xcpc mcp [--read-only]`):
  - Package tools: `inspect_package`, `inspect_test_case` (read-only); `init_package` (write); `build_package`, `stress_package` (exec, blocked under `--read-only`).
  - Publishing tools: `compile_and_diagnose`, `render_page_png`, `export_pdf`, `search_problems`, `get_problem`, `get_contest`, `write_problem`, `duplicate_problem`, `compose_contest`, `set_override`, `freeze_contest`.
  - Training, Practice & VP tools (see `xcpc://guides/training-and-vp`): `info_list_vp_sessions`, `info_get_vp_detail`, `get_practice_view`, `get_training_dashboard`, `get_training_progression`, `list_training_submissions`, `list_upcoming_contests`, `list_notes`, `read_note` (read-only); `bind_practice`, `add_problem_sheet_item`, `set_domain_skill_status`, `set_training_difficulty`, `write_note` (write, blocked under `--read-only`); `run_practice`, `stress_practice` (exec, blocked under `--read-only`).
"#;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} not found")]
    NotFound(String),
    #[error(transparent)]
    InvalidId(#[from] xcpc_domain::InvalidId),
    #[error("path {0:?} is outside the workspace")]
    PathEscape(String),
    #[error("contest {0:?} is frozen: it and its snapshot are read-only")]
    Frozen(String),
    #[error("contest {0:?} is archived: it is read-only until unarchived")]
    Archived(String),
    #[error("the workspace is open read-only")]
    ReadOnly,
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("{path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: modified on disk (expected {expected}, actual {actual})")]
    Conflict {
        path: String,
        expected: String,
        actual: String,
    },
    #[error("contest has {0} problems (maximum is {MAX_CONTEST_PROBLEMS})")]
    TooManyProblems(usize),
    #[error("problem {id:?} is referenced by unfrozen contest(s): {}", contests.join(", "))]
    Referenced { id: String, contests: Vec<String> },
    #[error("contest {0:?} is already frozen")]
    AlreadyFrozen(String),
    #[error("contest {0:?} is not frozen")]
    NotFrozen(String),
    #[error("path {0:?} is not allowed")]
    DisallowedPath(String),
    #[error("invalid group name {0:?}")]
    InvalidGroupName(String),
    #[error("group {0:?} already exists")]
    GroupAlreadyExists(String),
    #[error("snippet {0:?} already exists")]
    SnippetAlreadyExists(String),
    #[error("TRD {0:?} is frozen: it and its snapshot are read-only")]
    TrdFrozen(String),
    #[error("TRD {0:?} is archived: it is read-only until unarchived")]
    TrdArchived(String),
    #[error("TRD {0:?} is already frozen")]
    TrdAlreadyFrozen(String),
    #[error("TRD {0:?} is not frozen")]
    TrdNotFrozen(String),
    #[error("dependency cycle at {file}:{line}: {}", cycle.join(" -> "))]
    DependencyCycle {
        file: String,
        line: usize,
        cycle: Vec<String>,
    },
    #[error("missing local include {include:?} at {file}:{line}")]
    MissingInclude {
        file: String,
        line: usize,
        include: String,
    },
    #[error("cannot freeze TRD {id:?}: {}", issues.join("; "))]
    TrdFreezeBlocked { id: String, issues: Vec<String> },
    #[error("{kind} {id:?} already exists in workspace")]
    TargetExists { kind: &'static str, id: String },
}

impl From<xcpc_domain::InvalidGroupName> for Error {
    fn from(err: xcpc_domain::InvalidGroupName) -> Self {
        Error::InvalidGroupName(err.0)
    }
}

impl Error {
    /// A stable name for machines (`--json`, MCP).
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotFound(_) => "not_found",
            Error::InvalidId(_) => "invalid_id",
            Error::PathEscape(_) => "path_escape",
            Error::Frozen(_) => "contest_frozen",
            Error::Archived(_) => "contest_archived",
            Error::ReadOnly => "read_only",
            Error::Invalid { .. } => "invalid_file",
            Error::Io { .. } => "io",
            Error::Conflict { .. } => "conflict",
            Error::TooManyProblems(_) => "too_many_problems",
            Error::Referenced { .. } => "problem_referenced",
            Error::AlreadyFrozen(_) => "already_frozen",
            Error::NotFrozen(_) => "not_frozen",
            Error::DisallowedPath(_) => "disallowed_path",
            Error::InvalidGroupName(_) => "invalid_group_name",
            Error::GroupAlreadyExists(_) => "group_already_exists",
            Error::SnippetAlreadyExists(_) => "snippet_already_exists",
            Error::TrdFrozen(_) => "trd_frozen",
            Error::TrdArchived(_) => "trd_archived",
            Error::TrdAlreadyFrozen(_) => "trd_already_frozen",
            Error::TrdNotFrozen(_) => "trd_not_frozen",
            Error::DependencyCycle { .. } => "dependency_cycle",
            Error::MissingInclude { .. } => "missing_include",
            Error::TrdFreezeBlocked { .. } => "trd_freeze_blocked",
            Error::TargetExists { .. } => "target_exists",
        }
    }

    /// A centralized concise Chinese message for humans (phenomenon + next step),
    /// shared by the CLI and the desktop bridge.
    pub fn human_message(&self) -> String {
        match self {
            Error::NotFound(what) => format_not_found_message(what),
            Error::InvalidId(err) => format!(
                "标识「{}」格式无效。请以小写英文字母或数字开头，仅使用小写字母、数字、连字符（-）或下划线（_），长度不超过 64 个字符。",
                err.0
            ),
            Error::PathEscape(path) => {
                format!("路径「{path}」越出了工作区范围。请改用工作区内的相对路径。")
            }
            Error::Frozen(id) => {
                format!("比赛「{id}」已定稿，当前只读。如需修改，请先「重新编辑」并确认。")
            }
            Error::Archived(id) => {
                format!("比赛「{id}」已归档，当前只读。如需修改，请先「取消归档」。")
            }
            Error::ReadOnly => "工作区以只读模式打开，无法写入。请关闭只读模式后重试。".to_owned(),
            Error::Invalid { path, message } => {
                format!("文件「{path}」格式有误：{message}。请修正后重试。")
            }
            Error::Io { path, source } => {
                format!("读写「{path}」失败：{source}。请检查权限或文件占用状态后重试。")
            }
            Error::Conflict { path, .. } => {
                format!("文件「{path}」已被外部修改，保存已取消。请先重新加载再保存。")
            }
            Error::TooManyProblems(n) => format!(
                "比赛题目数超出上限（当前 {n} 题，最多 {MAX_CONTEST_PROBLEMS} 题）。请移除多余题目后重试。"
            ),
            Error::Referenced { id, contests } => format!(
                "题目「{id}」仍被未定稿比赛引用（{}），无法删除。请先从对应比赛中移除该题。",
                contests.join("、")
            ),
            Error::AlreadyFrozen(id) => {
                format!("比赛「{id}」已定稿。如需重新生成快照，请先「重新编辑」。")
            }
            Error::NotFrozen(id) => {
                format!("比赛「{id}」尚未定稿，无法重新编辑。请确认比赛状态后重试。")
            }
            Error::DisallowedPath(path) => {
                format!("路径「{path}」不允许写入。请仅修改题目或比赛目录下的受管文件。")
            }
            Error::InvalidGroupName(name) => format!(
                "分组名称「{name}」无效。名称不能为空、不能包含控制字符，且长度不超过 {MAX_GROUP_NAME_CHARS} 个字符。"
            ),
            Error::GroupAlreadyExists(name) => {
                format!("分组「{name}」已存在。请使用其他名称。")
            }
            Error::SnippetAlreadyExists(slug) => {
                format!("标识名「{slug}」已存在，请换一个标识名。")
            }
            Error::TrdFrozen(id) => {
                format!("模板册「{id}」已定稿，当前只读。如需修改，请先「重新编辑」并确认。")
            }
            Error::TrdArchived(id) => {
                format!("模板册「{id}」已归档，当前只读。如需修改，请先「取消归档」。")
            }
            Error::TrdAlreadyFrozen(id) => {
                format!("模板册「{id}」已定稿。如需重新生成快照，请先「重新编辑」。")
            }
            Error::TrdNotFrozen(id) => {
                format!("模板册「{id}」尚未定稿，无法重新编辑。请确认模板册状态后重试。")
            }
            Error::DependencyCycle { file, line, cycle } => {
                format!("在 {file}:{line} 检测到循环依赖：{}。", cycle.join(" → "))
            }
            Error::MissingInclude {
                file,
                line,
                include,
            } => {
                format!(
                    "在 {file}:{line} 找不到本地头文件「{include}」。请检查路径或 -I 搜索目录。"
                )
            }
            Error::TrdFreezeBlocked { id, issues } => {
                format!("模板册「{id}」无法定稿：{}。", issues.join("；"))
            }
            Error::TargetExists { kind, id } => {
                let label = if *kind == "contest" {
                    "比赛"
                } else {
                    "题目"
                };
                format!("{label}「{id}」已存在。请指定其他目标 ID 后重试。")
            }
        }
    }
}

fn format_not_found_message(what: &str) -> String {
    if let Some(id) = parse_quoted_after(what, "problem ") {
        return format!("找不到题目「{id}」。请检查题目 ID 是否存在。");
    }
    if let Some(id) = parse_quoted_after(what, "contest ") {
        return format!("找不到比赛「{id}」。请检查比赛 ID 是否存在。");
    }
    if let Some(name) = parse_quoted_after(what, "group ") {
        return format!("找不到分组「{name}」。请检查分组名称是否存在。");
    }
    if let Some(id) = parse_quoted_after(what, "preset ") {
        return format!(
            "找不到预设模板「{id}」。可用预设：olymp-classic、cnoi-classic、minimal、trd-compact、trd-book。"
        );
    }
    if let Some(id) = parse_quoted_after(what, "template ") {
        return format!(
            "找不到模板「{id}」。可运行 xcpc template list 查看已有模板，或用 xcpc template add 安装预设。"
        );
    }
    if let Some(rest) = what.strip_prefix("label ")
        && let Some((label_part, contest_part)) = rest.split_once(" in contest ")
        && let (Some(label), Some(contest_id)) = (
            strip_debug_quotes(label_part),
            strip_debug_quotes(contest_part),
        )
    {
        return format!("比赛「{contest_id}」中找不到题号「{label}」。请检查题号是否正确。");
    }
    if let Some(dir) = what.strip_prefix("workspace.toml at or above ") {
        return format!(
            "未找到工作区（{dir} 及其上级目录缺少 workspace.toml）。请重新选择工作区目录。"
        );
    }
    format!("找不到目标路径「{what}」。请确认文件是否存在于当前工作区。")
}

fn parse_quoted_after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    strip_debug_quotes(text.strip_prefix(prefix)?)
}

fn strip_debug_quotes(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    (!inner.is_empty()).then_some(inner)
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Computes the lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Options for [`init_workspace_with_options`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InitWorkspaceOptions<'a> {
    /// Optional default template written to `workspace.toml` (e.g. `"olymp-classic"`).
    pub template: Option<&'a str>,
    /// When `true` (e.g. practice-focused competitor workspace), skip creating empty
    /// `problems/` and `contests/` directories upfront; they are created lazily when a
    /// problem or contest is first created.
    pub lazy_authoring_dirs: bool,
}

/// Initializes an XCPC workspace at `dir` (creating `dir` if needed).
///
/// Creates `workspace.toml` (only if absent), `problems/`, `contests/`, `.gitignore`
/// (ensuring `build/` and `.xcpc/` are present), and an embedded static `AGENTS.md`
/// (**never** overwriting an existing `AGENTS.md`).
pub fn init_workspace(dir: impl AsRef<Path>) -> Result<Workspace> {
    init_workspace_with_template(dir, None)
}

pub fn init_workspace_with_template(
    dir: impl AsRef<Path>,
    template: Option<&str>,
) -> Result<Workspace> {
    init_workspace_with_options(
        dir,
        &InitWorkspaceOptions {
            template,
            lazy_authoring_dirs: false,
        },
    )
}

/// Initializes a training/competitor workspace at `dir` without eagerly creating empty
/// `problems/` and `contests/` directories (Phase 10.5 §4.2).
pub fn init_training_workspace(dir: impl AsRef<Path>, template: Option<&str>) -> Result<Workspace> {
    init_workspace_with_options(
        dir,
        &InitWorkspaceOptions {
            template,
            lazy_authoring_dirs: true,
        },
    )
}

/// Initializes an XCPC workspace at `dir` according to `options`.
pub fn init_workspace_with_options(
    dir: impl AsRef<Path>,
    options: &InitWorkspaceOptions<'_>,
) -> Result<Workspace> {
    let dir = dir.as_ref();
    fs::create_dir_all(dir).map_err(|e| io(dir.display(), e))?;
    let selected_tpl = options.template.map(str::trim).filter(|s| !s.is_empty());
    let subdirs: &[&str] = if options.lazy_authoring_dirs {
        if selected_tpl.is_some() {
            &["templates"]
        } else {
            &[]
        }
    } else {
        &["problems", "contests", "templates"]
    };
    for sub in subdirs {
        let p = dir.join(sub);
        fs::create_dir_all(&p).map_err(|e| io(p.display(), e))?;
    }

    let ws_file = dir.join(WORKSPACE_FILE);
    if fs::symlink_metadata(&ws_file).is_err() {
        let content = match selected_tpl {
            Some(name) => format!("template = \"{name}\"\n"),
            None => String::new(),
        };
        write_atomic(&ws_file, content.as_bytes()).map_err(|e| io(ws_file.display(), e))?;
    }

    if options.lazy_authoring_dirs {
        if let Some(seed_id) = selected_tpl
            && let Some(src) = xcpc_domain::preset_source(seed_id)
        {
            let tpl_file = dir.join("templates").join(format!("{seed_id}.typ"));
            if fs::symlink_metadata(&tpl_file).is_err() {
                write_atomic(&tpl_file, src.as_bytes()).map_err(|e| io(tpl_file.display(), e))?;
            }
        }
    } else {
        let seed_id = selected_tpl.unwrap_or("olymp-classic");
        for id in [seed_id, "trd-compact", "trd-book"] {
            if let Some(src) = xcpc_domain::preset_source(id) {
                let tpl_file = dir.join("templates").join(format!("{id}.typ"));
                if fs::symlink_metadata(&tpl_file).is_err() {
                    write_atomic(&tpl_file, src.as_bytes())
                        .map_err(|e| io(tpl_file.display(), e))?;
                }
            }
        }
    }

    let gitignore = dir.join(".gitignore");
    if fs::symlink_metadata(&gitignore).is_err() {
        write_atomic(&gitignore, b"build/\n.xcpc/cache/\n.xcpc/snippet-verify/\n")
            .map_err(|e| io(gitignore.display(), e))?;
    }

    // Personal/training workspaces activate portable `.xcpc/profile.toml` by default;
    // authoring workspaces stay clean without personal config files.
    if options.lazy_authoring_dirs {
        let profile_path = dir.join(WORKSPACE_PROFILE_REL_PATH);
        if fs::symlink_metadata(&profile_path).is_err() {
            if let Some(parent) = profile_path.parent() {
                fs::create_dir_all(parent).map_err(|e| io(parent.display(), e))?;
            }
            write_atomic(&profile_path, STARTER_WORKSPACE_PROFILE_TOML.as_bytes())
                .map_err(|e| io(profile_path.display(), e))?;
        }
    }

    let agents = dir.join("AGENTS.md");
    if fs::symlink_metadata(&agents).is_err() {
        write_atomic(&agents, WORKSPACE_AGENTS_MD.as_bytes())
            .map_err(|e| io(agents.display(), e))?;
    }

    Workspace::open(dir, false)
}

/// Archived template configuration stored inside `contests/<id>/snapshot/template.toml`
/// when a contest is frozen, guaranteeing reproducible re-rendering even if the workspace's
/// default template, custom templates, plugin templates, or `templates/preamble.typ` later change.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SnapshotTemplateMeta {
    pub template: String,
    #[serde(default)]
    pub has_custom_template: bool,
    #[serde(default)]
    pub has_preamble: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub font_dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, TemplateOptionValue>,
}

/// Complete template archive payload passed to [`Workspace::freeze_commit_with_template`].
#[derive(Debug, Clone, Default)]
pub struct SnapshotTemplateArchive {
    pub meta: SnapshotTemplateMeta,
    pub custom_template_bytes: Option<Vec<u8>>,
    pub preamble_bytes: Option<Vec<u8>>,
    /// Archived template `image` option assets copied into `snapshot/assets/<filename>`.
    pub assets: BTreeMap<String, Vec<u8>>,
    /// Archived template bundle files copied into `snapshot/template/<rel_path>`.
    pub plugin_bundle_files: BTreeMap<String, Vec<u8>>,
}

/// A template entry file (`<dir>/<stem>.typ`) together with its optional companion
/// directory files (`<dir>/<stem>/<rel_path>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateBundle {
    /// Entry filename relative to the bundle root (e.g. `"my-tpl.typ"` or `"template.typ"`).
    pub entry_name: String,
    /// Companion directory name relative to the bundle root (e.g. `"my-tpl"` or `"template"`).
    pub companion_dir_name: String,
    /// Raw bytes of the entry `.typ` file.
    pub entry_bytes: Vec<u8>,
    /// Companion files keyed by `/`-separated path relative to the companion directory.
    pub companion_files: BTreeMap<String, Vec<u8>>,
}

/// Snapshot archive payload produced by [`TemplateBundle::into_snapshot_bundle`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotBundleParts {
    pub custom_template_bytes: Option<Vec<u8>>,
    pub entry: Option<String>,
    pub bundle_files: BTreeMap<String, Vec<u8>>,
}

impl TemplateBundle {
    /// Returns `true` when this template has companion files under its companion directory.
    pub fn is_multi_file(&self) -> bool {
        !self.companion_files.is_empty()
    }

    /// Converts this bundle into [`SnapshotBundleParts`] for [`SnapshotTemplateArchive`].
    /// Single-file templates keep the flat `template.typ` layout; multi-file templates
    /// archive into `snapshot/<dir>/<entry_name>` + `snapshot/<dir>/<companion_dir_name>/...`
    /// with `meta.entry = Some(entry_name)`.
    pub fn into_snapshot_bundle(self) -> SnapshotBundleParts {
        if self.companion_files.is_empty() {
            return SnapshotBundleParts {
                custom_template_bytes: Some(self.entry_bytes),
                entry: None,
                bundle_files: BTreeMap::new(),
            };
        }
        let mut files = BTreeMap::new();
        files.insert(self.entry_name.clone(), self.entry_bytes);
        for (sub_rel, bytes) in self.companion_files {
            files.insert(format!("{}/{sub_rel}", self.companion_dir_name), bytes);
        }
        SnapshotBundleParts {
            custom_template_bytes: None,
            entry: Some(self.entry_name),
            bundle_files: files,
        }
    }
}

/// Reserved stem under `templates/` used by the workspace preamble (`templates/preamble.typ`).
pub const RESERVED_PREAMBLE_NAME: &str = "preamble";

/// Workspace-relative path of the shared Typst preamble.
pub const PREAMBLE_REL_PATH: &str = "templates/preamble.typ";

/// Starter content written when creating `templates/preamble.typ` for the first time.
const DEFAULT_PREAMBLE_STARTER: &str = "\
// XCPC Workstation 工作区级 Typst 样式注入（templates/preamble.typ）\n\
// 此文件在模板 #show: contest.with(...) 之后自动注入，可在此定义自定义宏、导入包或微调样式。\n\
// 保存后桌面端预览会自动热刷新。\n\n";

/// A contest as loaded from `contests/<id>/contest.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct Contest {
    pub id: String,
    /// `contests/<id>`.
    pub dir: String,
    pub meta: ContestMeta,
}

/// Strips Windows extended-length verbatim prefixes (`\\?\C:\...` -> `C:\...`,
/// `\\?\UNC\server\share\...` -> `\\server\share\...`) returned by `fs::canonicalize()`.
/// External tools such as MinGW/MSYS2 `g++` (`cc1plus.exe`) and testlib cannot open `\\?\` paths.
pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(s) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
        {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// Canonicalizes `path` and strips any Windows verbatim `\\?\` prefix so prefix checks against
/// [`Workspace::root`] and invocations of external tools behave identically across platforms.
pub fn canonicalize_clean(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(|p| strip_verbatim_prefix(&p))
}

const MAX_SYMLINK_HOPS: usize = 16;

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

fn resolve_dangling_symlink(
    canonical_root: &Path,
    link_path: &Path,
    original_rel: &str,
) -> Result<PathBuf> {
    let escape = || Error::PathEscape(original_rel.to_owned());
    let mut current = link_path.to_path_buf();
    let mut trailing: Vec<std::ffi::OsString> = Vec::new();

    for _ in 0..MAX_SYMLINK_HOPS {
        let target = fs::read_link(&current).map_err(|_| escape())?;
        let clean_target = strip_verbatim_prefix(&target);
        let candidate = if clean_target.is_absolute() {
            clean_target
        } else {
            current
                .parent()
                .unwrap_or(canonical_root)
                .join(clean_target)
        };
        let normalized = lexical_normalize(&candidate);
        if !normalized.starts_with(canonical_root) {
            return Err(escape());
        }

        let mut probe = normalized;
        let mut new_tail: Vec<std::ffi::OsString> = Vec::new();
        loop {
            if probe == canonical_root {
                let mut resolved = probe;
                for part in new_tail.into_iter().rev() {
                    resolved.push(part);
                }
                for part in trailing.into_iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            match fs::symlink_metadata(&probe) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        match canonicalize_clean(&probe) {
                            Ok(real) => {
                                if !real.starts_with(canonical_root) {
                                    return Err(escape());
                                }
                                let mut resolved = real;
                                for part in new_tail.into_iter().rev() {
                                    resolved.push(part);
                                }
                                for part in trailing.into_iter().rev() {
                                    resolved.push(part);
                                }
                                return Ok(resolved);
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                trailing.extend(new_tail);
                                current = probe;
                                break;
                            }
                            Err(e) => return Err(io(probe.display(), e)),
                        }
                    } else {
                        let real =
                            canonicalize_clean(&probe).map_err(|e| io(probe.display(), e))?;
                        if !real.starts_with(canonical_root) {
                            return Err(escape());
                        }
                        let mut resolved = real;
                        for part in new_tail.into_iter().rev() {
                            resolved.push(part);
                        }
                        for part in trailing.into_iter().rev() {
                            resolved.push(part);
                        }
                        return Ok(resolved);
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    let Some(name) = probe.file_name() else {
                        return Err(escape());
                    };
                    new_tail.push(name.to_os_string());
                    if !probe.pop() {
                        return Err(escape());
                    }
                }
                Err(e) => return Err(io(probe.display(), e)),
            }
        }
    }

    Err(escape())
}

/// Resolves a relative path `rel` strictly inside `canonical_root`:
/// - Rejects absolute paths, `..`, and Windows prefixes with [`Error::PathEscape`].
/// - Resolves existing symlink prefixes to their canonical targets during traversal,
///   rejecting any target outside `canonical_root`.
/// - For dangling symlinks, resolves relative targets against the link parent directory,
///   lexically normalizes, verifies confinement, and canonicalizes the deepest existing ancestor.
/// - Returns the canonicalized deepest existing ancestor combined with any trailing
///   non-existent segments so write guards inspect the true destination.
pub fn resolve_confined_path(canonical_root: &Path, rel: &str) -> Result<PathBuf> {
    let escape = || Error::PathEscape(rel.to_owned());
    let mut path = canonical_root.to_path_buf();
    let mut checking = true;
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(part) => {
                path.push(part);
                if checking {
                    match fs::symlink_metadata(&path) {
                        Ok(meta) => {
                            if meta.file_type().is_symlink() {
                                match canonicalize_clean(&path) {
                                    Ok(real) => {
                                        if !real.starts_with(canonical_root) {
                                            return Err(escape());
                                        }
                                        path = real;
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                        path =
                                            resolve_dangling_symlink(canonical_root, &path, rel)?;
                                        checking = false;
                                    }
                                    Err(e) => return Err(io(path.display(), e)),
                                }
                            }
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                            ) =>
                        {
                            checking = false;
                        }
                        Err(e) => return Err(io(path.display(), e)),
                    }
                }
            }
            Component::CurDir => {}
            _ => return Err(escape()),
        }
    }
    if checking && path.exists() {
        let real = canonicalize_clean(&path).map_err(|e| io(path.display(), e))?;
        if !real.starts_with(canonical_root) {
            return Err(escape());
        }
        return Ok(real);
    }
    Ok(path)
}

pub(crate) struct ScannedProblemDir {
    pub(crate) meta: ProblemMeta,
    pub(crate) statements: Vec<(Option<Language>, String)>,
    pub(crate) has_editorial: bool,
    pub(crate) has_solutions: bool,
    pub(crate) has_package: bool,
}

fn resolve_confined_dir_entry(
    canonical_root: &Path,
    confined_dir: &Path,
    entry: &fs::DirEntry,
    child_rel: &str,
    expect_dir: bool,
) -> Result<Option<PathBuf>> {
    let ft = entry.file_type().map_err(|e| io(child_rel, e))?;
    if ft.is_symlink() {
        let path = entry.path();
        match canonicalize_clean(&path) {
            Ok(real) => {
                if !real.starts_with(canonical_root) {
                    return Err(Error::PathEscape(child_rel.to_owned()));
                }
                let matches = if expect_dir {
                    real.is_dir()
                } else {
                    real.is_file()
                };
                Ok(matches.then_some(real))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                resolve_dangling_symlink(canonical_root, &path, child_rel)?;
                Ok(None)
            }
            Err(e) => Err(io(child_rel, e)),
        }
    } else if expect_dir {
        Ok(ft.is_dir().then(|| confined_dir.join(entry.file_name())))
    } else {
        Ok(ft.is_file().then(|| confined_dir.join(entry.file_name())))
    }
}

fn resolve_confined_child_file(
    canonical_root: &Path,
    confined_dir: &Path,
    child_rel: &str,
    child_name: &str,
) -> Result<Option<PathBuf>> {
    let candidate = confined_dir.join(child_name);
    match fs::symlink_metadata(&candidate) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                match canonicalize_clean(&candidate) {
                    Ok(real) => {
                        if !real.starts_with(canonical_root) {
                            return Err(Error::PathEscape(child_rel.to_owned()));
                        }
                        Ok(real.is_file().then_some(real))
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        resolve_dangling_symlink(canonical_root, &candidate, child_rel)?;
                        Ok(None)
                    }
                    Err(e) => Err(io(child_rel, e)),
                }
            } else {
                Ok(meta.is_file().then_some(candidate))
            }
        }
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(io(child_rel, e)),
    }
}

/// Lazily reads statement and optional editorial bodies for an indexed problem while
/// enforcing symlink confinement inside `canonical_root`.
pub(crate) fn read_confined_problem_body(
    canonical_root: &Path,
    problem_id: &str,
    statements: &[(Option<Language>, String)],
    has_editorial: bool,
) -> String {
    if statements.is_empty() && !has_editorial {
        return String::new();
    }
    let dir_rel = format!("problems/{problem_id}");
    let Ok(dir_abs) = resolve_confined_path(canonical_root, &dir_rel) else {
        return String::new();
    };
    let mut body = String::new();
    let mut push_file = |rel: &str, name: &str| {
        if let Ok(Some(file_abs)) = resolve_confined_child_file(canonical_root, &dir_abs, rel, name)
            && let Ok(text) = fs::read_to_string(&file_abs)
            && !text.is_empty()
        {
            if !body.is_empty() {
                body.push(' ');
            }
            body.push_str(&text);
        }
    };
    for (lang, rel) in statements {
        let name = match lang {
            None => "statement.md",
            Some(Language::Chinese) => "statement.zh.md",
            Some(Language::English) => "statement.en.md",
        };
        push_file(rel, name);
    }
    if has_editorial {
        let rel = format!("{dir_rel}/editorial.md");
        push_file(&rel, "editorial.md");
    }
    body
}

type FileStamp = (Option<SystemTime>, u64);
type TrainingLogsCache = Arc<Mutex<Option<(FileStamp, Arc<[TrainingLogEntry]>)>>>;
type ProblemMetaCache = Arc<Mutex<HashMap<String, (FileStamp, ProblemMeta)>>>;

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

/// An open workspace.
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
    read_only: bool,
    self_writes: Option<SelfWriteTracker>,
    notes_cache: Arc<Mutex<notes::NotesCache>>,
    training_logs_cache: TrainingLogsCache,
    problem_meta_cache: ProblemMetaCache,
}

impl Workspace {
    /// Opens the workspace at `root` (which must exist).
    pub fn open(root: impl AsRef<Path>, read_only: bool) -> Result<Self> {
        let root = root.as_ref();
        let root = strip_verbatim_prefix(&root.canonicalize().map_err(|e| io(root.display(), e))?);
        if !root.is_dir() {
            return Err(Error::NotFound(root.display().to_string()));
        }
        Ok(Self {
            root,
            read_only,
            self_writes: None,
            notes_cache: Arc::new(Mutex::new(notes::NotesCache::default())),
            training_logs_cache: Arc::new(Mutex::new(None)),
            problem_meta_cache: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// The workspace `start` is in: the nearest directory at or above it with a
    /// `workspace.toml`.
    pub fn discover(start: impl AsRef<Path>, read_only: bool) -> Result<Self> {
        let start = start.as_ref();
        let start =
            strip_verbatim_prefix(&start.canonicalize().map_err(|e| io(start.display(), e))?);
        start
            .ancestors()
            .find(|d| d.join(WORKSPACE_FILE).is_file())
            .ok_or_else(|| {
                Error::NotFound(format!("{WORKSPACE_FILE} at or above {}", start.display()))
            })
            .and_then(|d| Self::open(d, read_only))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Acquires an exclusive OS advisory lock for `scope` under `.xcpc/cache/locks/`.
    ///
    /// Refuses read-only workspaces so no lock directory or file is created on disk.
    pub fn lock_scope(&self, scope: &str) -> Result<WorkspaceLock> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        let lock_rel = format!("{WORKSPACE_LOCKS_DIR}/{}", lock_file_name(scope));
        let lock_path = self.resolve(&lock_rel)?;
        if let Some(dir) = lock_path.parent() {
            fs::create_dir_all(dir).map_err(|e| io(&lock_rel, e))?;
            // Re-verify confinement after creating directories.
            self.resolve(&lock_rel)?;
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| io(&lock_rel, e))?;
        file.lock().map_err(|e| io(&lock_rel, e))?;
        Ok(WorkspaceLock { file })
    }

    /// Releases in-memory metadata, notes, and training log caches so idle memory
    /// can be reclaimed by the OS.
    pub fn clear_caches(&self) {
        if let Ok(mut guard) = self.training_logs_cache.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.problem_meta_cache.lock() {
            guard.clear();
            guard.shrink_to_fit();
        }
    }

    /// Reads all manual status events from `training/logs.jsonl` as a shared slice
    /// without deep-cloning on cache hits.
    pub fn read_training_logs_arc(&self) -> Result<Arc<[TrainingLogEntry]>> {
        let abs = self.resolve(TRAINING_LOGS_REL_PATH)?;
        let stamp = file_stamp(&abs);
        if let Some(st) = stamp
            && let Ok(guard) = self.training_logs_cache.lock()
            && let Some((cached_stamp, cached_entries)) = guard.as_ref()
            && *cached_stamp == st
        {
            return Ok(Arc::clone(cached_entries));
        }
        let raw = match self.read_text(TRAINING_LOGS_REL_PATH) {
            Ok(text) => text,
            Err(Error::NotFound(_)) => {
                if let Ok(mut guard) = self.training_logs_cache.lock() {
                    *guard = None;
                }
                return Ok(Arc::from([]));
            }
            Err(e) => return Err(e),
        };
        let mut entries = Vec::new();
        for (idx, line) in raw.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let entry =
                TrainingLogEntry::from_json_line(trimmed).map_err(|msg| Error::Invalid {
                    path: TRAINING_LOGS_REL_PATH.to_owned(),
                    message: format!("line {}: {msg}", idx + 1),
                })?;
            entries.push(entry);
        }
        let arc: Arc<[TrainingLogEntry]> = entries.into();
        if let Some(st) = file_stamp(&abs)
            && let Ok(mut guard) = self.training_logs_cache.lock()
        {
            *guard = Some((st, Arc::clone(&arc)));
        }
        Ok(arc)
    }

    /// Reads all manual status events from `training/logs.jsonl`.
    ///
    /// Returns an empty list if `training/logs.jsonl` does not exist yet; skips blank lines;
    /// returns [`Error::Invalid`] on malformed JSON and [`Error::PathEscape`] if the path
    /// escapes the workspace (e.g. via a symlink).
    pub fn read_training_logs(&self) -> Result<Vec<TrainingLogEntry>> {
        Ok(self.read_training_logs_arc()?.to_vec())
    }

    /// Fast editorial summary scan reusing already-loaded `ProblemMeta` titles and avoiding
    /// per-problem `canonicalize()`, `problem.toml` re-parses, and `editorial.md` file reads.
    pub fn list_editorial_summaries_fast(
        &self,
        problems_by_id: &HashMap<String, ProblemMeta>,
    ) -> Vec<EditorialSummary> {
        let problems_dir = self.root.join("problems");
        let mut out = Vec::new();
        for (id, meta) in problems_by_id {
            let ed_path = problems_dir.join(id).join("editorial.md");
            let Ok(md) = fs::metadata(&ed_path) else {
                continue;
            };
            if !md.is_file() || md.len() == 0 {
                continue;
            }
            let updated_at = md
                .modified()
                .map(system_time_to_rfc3339_utc)
                .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned());
            out.push(EditorialSummary {
                problem_id: id.clone(),
                title: meta.title.clone(),
                difficulty: meta.difficulty,
                tags: meta.tags.clone(),
                sources: meta.sources.clone(),
                excerpt: String::new(),
                updated_at,
            });
        }
        out.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.problem_id.cmp(&b.problem_id))
        });
        out
    }

    /// Atomically appends one status event line to `training/logs.jsonl`.
    ///
    /// Enforces read-only mode and workspace path boundaries, validates `problem_id`
    /// (when present) and ensures at least one of `problem_id`, `source`, or `title`
    /// is non-empty, creates `training/` if needed, and writes via read-modify-[`write_atomic`].
    pub fn append_training_log(&self, entry: &TrainingLogEntry) -> Result<()> {
        self.check_writable(TRAINING_LOGS_REL_PATH)?;
        if let Some(ref id) = entry.problem_id {
            check_id(id)?;
        }
        entry.validate().map_err(|msg| Error::Invalid {
            path: TRAINING_LOGS_REL_PATH.to_owned(),
            message: msg,
        })?;
        let line = entry.to_json_line().map_err(|msg| Error::Invalid {
            path: TRAINING_LOGS_REL_PATH.to_owned(),
            message: msg,
        })?;
        let _lock = self.lock_scope("training-logs")?;
        let mut updated = match self.read_text(TRAINING_LOGS_REL_PATH) {
            Ok(existing) => existing,
            Err(Error::NotFound(_)) => String::new(),
            Err(e) => return Err(e),
        };
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str(&line);
        updated.push('\n');
        self.write(TRAINING_LOGS_REL_PATH, updated.as_bytes())
    }

    /// Reads `training/bindings.json` (empty when absent).
    pub fn read_training_bindings(&self) -> Result<TrainingBindings> {
        match self.read_text(TRAINING_BINDINGS_REL_PATH) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| Error::Invalid {
                path: TRAINING_BINDINGS_REL_PATH.to_owned(),
                message: e.to_string(),
            }),
            Err(Error::NotFound(_)) => Ok(TrainingBindings::default()),
            Err(e) => Err(e),
        }
    }

    fn write_training_bindings_unlocked(&self, bindings: &TrainingBindings) -> Result<()> {
        let mut text = serde_json::to_string_pretty(bindings).map_err(|e| Error::Invalid {
            path: TRAINING_BINDINGS_REL_PATH.to_owned(),
            message: e.to_string(),
        })?;
        text.push('\n');
        self.write(TRAINING_BINDINGS_REL_PATH, text.as_bytes())
    }

    /// Atomically replaces `training/bindings.json` (refused when read-only).
    pub fn write_training_bindings(&self, bindings: &TrainingBindings) -> Result<()> {
        self.check_writable(TRAINING_BINDINGS_REL_PATH)?;
        let _lock = self.lock_scope("training-bindings")?;
        self.write_training_bindings_unlocked(bindings)
    }

    /// Atomically reads, mutates, and writes `training/bindings.json` under the
    /// `training-bindings` workspace lock (refused when read-only).
    ///
    /// If `mutate` returns `Err(err)`, no write occurs and `Ok(Err(err))` is returned.
    pub fn update_training_bindings<T, E, F>(
        &self,
        mutate: F,
    ) -> Result<std::result::Result<(TrainingBindings, T), E>>
    where
        F: FnOnce(&mut TrainingBindings) -> std::result::Result<T, E>,
    {
        self.check_writable(TRAINING_BINDINGS_REL_PATH)?;
        let _lock = self.lock_scope("training-bindings")?;
        let mut bindings = self.read_training_bindings()?;
        match mutate(&mut bindings) {
            Ok(extra) => {
                self.write_training_bindings_unlocked(&bindings)?;
                Ok(Ok((bindings, extra)))
            }
            Err(err) => Ok(Err(err)),
        }
    }

    /// Reads the self-rated difficulties in `training/difficulty.toml` (Phase 11E), keyed by
    /// the lowercase training key (`codeforces:1999a`, `board:<contest>/<label>`, …).
    /// Empty when the file is absent.
    pub fn read_training_difficulties(&self) -> Result<BTreeMap<String, Difficulty>> {
        let text = match self.read_text(TRAINING_DIFFICULTY_REL_PATH) {
            Ok(text) => text,
            Err(Error::NotFound(_)) => return Ok(BTreeMap::new()),
            Err(e) => return Err(e),
        };
        #[derive(serde::Deserialize, Default)]
        struct File {
            #[serde(default)]
            problems: BTreeMap<String, Difficulty>,
        }
        let file: File = toml::from_str(&text).map_err(|e| Error::Invalid {
            path: TRAINING_DIFFICULTY_REL_PATH.to_owned(),
            message: e.to_string(),
        })?;
        Ok(file
            .problems
            .into_iter()
            .map(|(k, v)| (normalize_training_key(&k), v))
            .filter(|(k, _)| !k.is_empty())
            .collect())
    }

    /// Sets (or clears, with `None`) the self-rated difficulty of `keys` in
    /// `training/difficulty.toml`, preserving comments and other entries. Atomic; refused
    /// when read-only.
    pub fn set_training_difficulty(
        &self,
        keys: &[String],
        difficulty: Option<Difficulty>,
    ) -> Result<()> {
        self.check_writable(TRAINING_DIFFICULTY_REL_PATH)?;
        let _lock = self.lock_scope("training-difficulty")?;
        let existing = match self.read_text(TRAINING_DIFFICULTY_REL_PATH) {
            Ok(text) => text,
            Err(Error::NotFound(_)) => String::new(),
            Err(e) => return Err(e),
        };
        let mut doc: toml_edit::DocumentMut =
            existing
                .parse()
                .map_err(|e: toml_edit::TomlError| Error::Invalid {
                    path: TRAINING_DIFFICULTY_REL_PATH.to_owned(),
                    message: e.to_string(),
                })?;
        if !doc.contains_key("problems") {
            doc["problems"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let Some(table) = doc["problems"].as_table_mut() else {
            return Err(Error::Invalid {
                path: TRAINING_DIFFICULTY_REL_PATH.to_owned(),
                message: "`problems` must be a table".to_owned(),
            });
        };
        for key in keys {
            let norm = normalize_training_key(key);
            if norm.is_empty() {
                continue;
            }
            match difficulty {
                Some(d) => {
                    table.insert(&norm, toml_edit::value(i64::from(d.level())));
                }
                None => {
                    table.remove(&norm);
                }
            }
        }
        self.write(TRAINING_DIFFICULTY_REL_PATH, doc.to_string().as_bytes())
    }

    /// Reads `training/practice-groups.json` (empty when absent).
    pub fn read_practice_groups(&self) -> Result<PracticeGroups> {
        match self.read_text(PRACTICE_GROUPS_REL_PATH) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| Error::Invalid {
                path: PRACTICE_GROUPS_REL_PATH.to_owned(),
                message: e.to_string(),
            }),
            Err(Error::NotFound(_)) => Ok(PracticeGroups::default()),
            Err(e) => Err(e),
        }
    }

    fn write_practice_groups_unlocked(&self, groups: &PracticeGroups) -> Result<()> {
        let mut text = serde_json::to_string_pretty(groups).map_err(|e| Error::Invalid {
            path: PRACTICE_GROUPS_REL_PATH.to_owned(),
            message: e.to_string(),
        })?;
        text.push('\n');
        self.write(PRACTICE_GROUPS_REL_PATH, text.as_bytes())
    }

    /// Atomically replaces `training/practice-groups.json` (refused when read-only).
    pub fn write_practice_groups(&self, groups: &PracticeGroups) -> Result<()> {
        self.check_writable(PRACTICE_GROUPS_REL_PATH)?;
        let _lock = self.lock_scope("practice-groups")?;
        self.write_practice_groups_unlocked(groups)
    }

    /// Atomically reads, mutates, and writes `training/practice-groups.json` under the
    /// `practice-groups` workspace lock (refused when read-only).
    ///
    /// If `mutate` returns `Err(err)`, no write occurs and `Ok(Err(err))` is returned.
    pub fn update_practice_groups<T, E, F>(
        &self,
        mutate: F,
    ) -> Result<std::result::Result<(PracticeGroups, T), E>>
    where
        F: FnOnce(&mut PracticeGroups) -> std::result::Result<T, E>,
    {
        self.check_writable(PRACTICE_GROUPS_REL_PATH)?;
        let _lock = self.lock_scope("practice-groups")?;
        let mut groups = self.read_practice_groups()?;
        match mutate(&mut groups) {
            Ok(extra) => {
                self.write_practice_groups_unlocked(&groups)?;
                Ok(Ok((groups, extra)))
            }
            Err(err) => Ok(Err(err)),
        }
    }

    /// Scans workspace problems and returns summaries for every problem whose
    /// `editorial.md` exists and contains non-whitespace content, sorted by
    /// `updated_at` descending (tie-break by `problem_id` ascending).
    pub fn list_editorials(&self) -> Result<Vec<EditorialSummary>> {
        let mut items = Vec::new();
        for id in self.list_problems()? {
            let editorial_rel = format!("problems/{id}/editorial.md");
            let editorial_path = self.resolve(&editorial_rel)?;
            if !editorial_path.is_file() {
                continue;
            }
            let text = self.read_text(&editorial_rel)?;
            if text.trim().is_empty() {
                continue;
            }
            let meta_rel = format!("problems/{id}/problem.toml");
            let Ok(meta_raw) = self.read_text(&meta_rel) else {
                continue;
            };
            let Ok(meta) = parse_toml::<ProblemMeta>(&meta_rel, &meta_raw) else {
                continue;
            };
            let updated_at = fs::metadata(&editorial_path)
                .and_then(|m| m.modified())
                .map(system_time_to_rfc3339_utc)
                .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned());
            items.push(EditorialSummary {
                problem_id: id,
                title: meta.title,
                difficulty: meta.difficulty,
                tags: meta.tags,
                sources: meta.sources,
                excerpt: extract_editorial_excerpt(&text),
                updated_at,
            });
        }
        items.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.problem_id.cmp(&b.problem_id))
        });
        Ok(items)
    }

    /// Derives the effective [`TrainingStatus`] for one problem by loading `training/logs.jsonl`
    /// and merging it with `synced`.
    pub fn derive_problem_training_status(
        &self,
        problem_id: &str,
        sources: &[ProblemSource],
        synced: SyncedProblemStatus,
    ) -> Result<TrainingStatus> {
        let logs = self.read_training_logs()?;
        Ok(Self::derive_problem_training_status_from_logs(
            &logs, problem_id, sources, synced,
        ))
    }

    /// Derives the effective [`TrainingStatus`] for one problem using pre-loaded `entries`.
    pub fn derive_problem_training_status_from_logs(
        entries: &[TrainingLogEntry],
        problem_id: &str,
        sources: &[ProblemSource],
        synced: SyncedProblemStatus,
    ) -> TrainingStatus {
        let manual = resolve_manual_status(entries, problem_id, sources);
        derive_training_status(synced, manual)
    }

    /// Batch-derives effective [`TrainingStatus`] values for multiple problems using pre-loaded
    /// `entries`.
    pub fn derive_problem_training_statuses<'a>(
        entries: &[TrainingLogEntry],
        problems: impl IntoIterator<Item = (&'a str, &'a [ProblemSource], SyncedProblemStatus)>,
    ) -> BTreeMap<String, TrainingStatus> {
        let mut by_problem_id: HashMap<&str, (usize, Option<TrainingStatus>)> = HashMap::new();
        let mut by_source: HashMap<(String, String), (usize, Option<TrainingStatus>)> =
            HashMap::new();

        for (idx, entry) in entries.iter().enumerate() {
            let status = entry.status.to_training_status();
            if let Some(pid) = entry.problem_id.as_deref()
                && !pid.is_empty()
            {
                by_problem_id.insert(pid, (idx, status));
            }
            if let Some(src) = entry.source.as_ref() {
                let platform = src.platform.trim().to_ascii_lowercase();
                let source_id = src.id.trim().to_ascii_lowercase();
                if !platform.is_empty() && !source_id.is_empty() {
                    by_source.insert((platform, source_id), (idx, status));
                }
            }
        }

        problems
            .into_iter()
            .map(|(problem_id, sources, synced)| {
                let mut latest: Option<(usize, Option<TrainingStatus>)> = None;
                if !problem_id.is_empty()
                    && let Some(&hit) = by_problem_id.get(problem_id)
                {
                    latest = Some(hit);
                }
                for src in sources {
                    let platform = src.platform.trim().to_ascii_lowercase();
                    let source_id = src.id.trim().to_ascii_lowercase();
                    if platform.is_empty() || source_id.is_empty() {
                        continue;
                    }
                    if let Some(&hit) = by_source.get(&(platform, source_id))
                        && latest.is_none_or(|(best_idx, _)| hit.0 >= best_idx)
                    {
                        latest = Some(hit);
                    }
                }
                let manual = latest.and_then(|(_, s)| s);
                let status = derive_training_status(synced, manual);
                (problem_id.to_owned(), status)
            })
            .collect()
    }

    /// Finds the first problem in the workspace whose `[[source]]` matches `(platform, source_id)`
    /// (case-insensitive), returning its slug ID if found.
    pub fn find_problem_by_source(
        &self,
        platform: &str,
        source_id: &str,
    ) -> Result<Option<String>> {
        let platform = platform.trim();
        let source_id = source_id.trim();
        if platform.is_empty() || source_id.is_empty() {
            return Ok(None);
        }
        for id in self.list_problems()? {
            let rel = format!("problems/{id}/problem.toml");
            let Ok(raw) = self.read_text(&rel) else {
                continue;
            };
            let Ok(meta) = parse_toml::<ProblemMeta>(&rel, &raw) else {
                continue;
            };
            if meta.sources.iter().any(|s| s.matches(platform, source_id)) {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Reads the optional `template = "<name>"` setting from `workspace.toml`.
    pub fn default_template(&self) -> Option<String> {
        let raw = fs::read_to_string(self.root.join(WORKSPACE_FILE)).ok()?;
        let table: toml::Table = toml::from_str(&raw).ok()?;
        table
            .get("template")
            .and_then(toml::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    /// Reads the optional `editorial-template = "<name>"` setting from `workspace.toml`.
    pub fn default_editorial_template(&self) -> Option<String> {
        let raw = fs::read_to_string(self.root.join(WORKSPACE_FILE)).ok()?;
        let table: toml::Table = toml::from_str(&raw).ok()?;
        table
            .get("editorial-template")
            .and_then(toml::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    /// Reads `[template-options.<template>]` defaults from `workspace.toml`.
    pub fn workspace_template_options(&self) -> TemplateOptionsMap {
        #[derive(serde::Deserialize, Default)]
        #[serde(rename_all = "kebab-case")]
        struct WsOpts {
            #[serde(default)]
            template_options: TemplateOptionsMap,
        }
        let Ok(raw) = fs::read_to_string(self.root.join(WORKSPACE_FILE)) else {
            return BTreeMap::new();
        };
        toml::from_str::<WsOpts>(&raw)
            .map(|w| w.template_options)
            .unwrap_or_default()
    }

    /// Reads the optional `[audit]` settings from `workspace.toml`.
    pub fn workspace_audit_config(&self) -> AuditConfig {
        #[derive(serde::Deserialize, Default)]
        #[serde(rename_all = "kebab-case")]
        struct WsAudit {
            #[serde(default)]
            audit: AuditConfig,
        }
        let Ok(raw) = fs::read_to_string(self.root.join(WORKSPACE_FILE)) else {
            return AuditConfig::default();
        };
        toml::from_str::<WsAudit>(&raw)
            .map(|w| w.audit)
            .unwrap_or_default()
    }

    /// Reads the optional top-level `groups = [...]` declaration from `workspace.toml`,
    /// normalizing each entry, ignoring empty/invalid items, and deduplicating in order.
    pub fn workspace_groups(&self) -> Vec<String> {
        let Ok(raw) = fs::read_to_string(self.root.join(WORKSPACE_FILE)) else {
            return Vec::new();
        };
        let Ok(table) = toml::from_str::<toml::Table>(&raw) else {
            return Vec::new();
        };
        let Some(arr) = table.get("groups").and_then(toml::Value::as_array) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for val in arr {
            if let Some(s) = val.as_str()
                && let Ok(norm) = normalize_group_name(s)
                && seen.insert(norm.clone())
            {
                out.push(norm);
            }
        }
        out
    }

    /// Reads `templates/preamble.typ` from the workspace if present and non-empty.
    pub fn load_preamble(&self) -> Option<String> {
        let text = fs::read_to_string(self.root.join(PREAMBLE_REL_PATH)).ok()?;
        (!text.trim().is_empty()).then_some(text)
    }

    /// Ensures `templates/preamble.typ` exists (creating it with a starter comment if absent)
    /// and returns its resolved path on disk.
    pub fn ensure_preamble(&self) -> Result<PathBuf> {
        let rel = PREAMBLE_REL_PATH;
        let path = self.resolve(rel)?;
        if !path.is_file() {
            self.write(rel, DEFAULT_PREAMBLE_STARTER.as_bytes())?;
        }
        self.resolve(rel)
    }

    /// Returns `true` when `templates/<name>.typ` exists inside the workspace.
    /// The reserved name `preamble` is never treated as a custom template.
    pub fn has_custom_template(&self, name: &str) -> bool {
        name != RESERVED_PREAMBLE_NAME
            && check_id(name).is_ok()
            && self
                .root
                .join("templates")
                .join(format!("{name}.typ"))
                .is_file()
    }

    /// Returns the resolved disk path of `templates/<name>.typ` if it exists.
    /// The reserved name `preamble` is never treated as a custom template.
    pub fn template_file_path(&self, name: &str) -> Result<Option<PathBuf>> {
        check_id(name)?;
        if name == RESERVED_PREAMBLE_NAME {
            return Ok(None);
        }
        let rel = format!("templates/{name}.typ");
        let path = self.resolve(&rel)?;
        Ok(path.is_file().then_some(path))
    }

    /// Returns the resolved disk path of the optional companion directory `templates/<name>/`
    /// if it exists as a regular (non-symlink) directory inside the workspace.
    /// Rejects symlinks / Windows reparse points with [`Error::PathEscape`].
    pub fn template_companion_dir(&self, name: &str) -> Result<Option<PathBuf>> {
        check_id(name)?;
        if name == RESERVED_PREAMBLE_NAME {
            return Ok(None);
        }
        self.detect_companion_dir(&format!("templates/{name}"))
    }

    /// Reads `templates/<name>.typ` and its optional companion directory `templates/<name>/`.
    /// Rejects symlinks / reparse points and path traversal inside the companion directory.
    pub fn read_workspace_template_bundle(&self, name: &str) -> Result<TemplateBundle> {
        check_id(name)?;
        if name == RESERVED_PREAMBLE_NAME {
            return Err(Error::NotFound(format!("template {name:?}")));
        }
        self.read_template_bundle_at("templates", name)
    }

    /// Reads `contests/<contest_id>/template.typ` and its optional companion directory
    /// `contests/<contest_id>/template/`.
    pub fn read_contest_template_bundle(&self, contest_id: &str) -> Result<TemplateBundle> {
        check_id(contest_id)?;
        self.read_template_bundle_at(&format!("contests/{contest_id}"), "template")
    }

    /// Reads `trds/<trd_id>/template.typ` and its optional companion directory
    /// `trds/<trd_id>/template/`.
    pub fn read_trd_template_bundle(&self, trd_id: &str) -> Result<TemplateBundle> {
        check_id(trd_id)?;
        self.read_template_bundle_at(&format!("trds/{trd_id}"), "template")
    }

    /// Creates a new custom template `templates/<new_name>.typ` from `source_bytes`.
    /// Refuses the reserved name `preamble` and refuses to overwrite an existing template file.
    pub fn fork_template(&self, new_name: &str, source_bytes: &[u8]) -> Result<String> {
        self.eject_template_bundle(new_name, source_bytes, &BTreeMap::new())
    }

    /// Forks an existing workspace template bundle (`templates/<source_name>.typ` plus optional
    /// `templates/<source_name>/`) into `templates/<new_name>.typ` (and `templates/<new_name>/`),
    /// rewriting `<source_name>/` relative import path prefixes in `templates/<new_name>.typ`
    /// to `<new_name>/`.
    pub fn fork_template_bundle(&self, source_name: &str, new_name: &str) -> Result<String> {
        check_id(source_name)?;
        check_id(new_name)?;
        if !self.has_custom_template(source_name) {
            return Err(Error::NotFound(format!("template {source_name:?}")));
        }
        let bundle = self.read_workspace_template_bundle(source_name)?;
        let entry_bytes = rewrite_template_bundle_entry(
            &bundle.entry_bytes,
            source_name,
            new_name,
            &format!("/templates/{new_name}/"),
        );
        let companion_files =
            rewrite_template_bundle_companions(&bundle.companion_files, source_name, |_| {
                format!("/templates/{new_name}/")
            });
        self.eject_template_bundle(new_name, &entry_bytes, &companion_files)
    }

    /// Writes an ejected plugin template into `templates/<target_name>.typ` and, when
    /// `bundle_files` is non-empty, atomically stages and commits all companion files into
    /// `templates/<target_name>/`. Any write failure cleans up staging state and rolls back
    /// `templates/<target_name>/` so subsequent retries are never blocked.
    /// Refuses the reserved name `preamble` and refuses to overwrite an existing template.
    pub fn eject_template_bundle(
        &self,
        target_name: &str,
        entry_typ_bytes: &[u8],
        bundle_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<String> {
        check_id(target_name)?;
        if target_name == RESERVED_PREAMBLE_NAME {
            return Err(Error::Invalid {
                path: PREAMBLE_REL_PATH.to_owned(),
                message: format!(
                    "template name `{RESERVED_PREAMBLE_NAME}` is reserved for the workspace preamble ({PREAMBLE_REL_PATH})"
                ),
            });
        }
        self.write_template_bundle_at("templates", target_name, entry_typ_bytes, bundle_files)
    }

    /// Installs a bundled preset seed (`olymp-classic`, `cnoi-classic`, `minimal`) into
    /// `templates/<target>.typ` (defaulting `target` to `preset_id`).
    /// Refuses to overwrite an existing template file.
    pub fn install_preset_template(
        &self,
        preset_id: &str,
        target_name: Option<&str>,
    ) -> Result<String> {
        let Some(src) = xcpc_domain::preset_source(preset_id) else {
            return Err(Error::NotFound(format!("preset {preset_id:?}")));
        };
        let target = target_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(preset_id);
        self.fork_template(target, src.as_bytes())
    }

    /// Returns `true` when `contests/<contest_id>/template.typ` exists inside the workspace.
    pub fn has_contest_template(&self, contest_id: &str) -> bool {
        check_id(contest_id).is_ok()
            && self
                .root
                .join("contests")
                .join(contest_id)
                .join("template.typ")
                .is_file()
    }

    /// Returns the resolved disk path of `contests/<contest_id>/template.typ` if it exists.
    pub fn contest_template_path(&self, contest_id: &str) -> Result<Option<PathBuf>> {
        check_id(contest_id)?;
        let rel = format!("contests/{contest_id}/template.typ");
        let path = self.resolve(&rel)?;
        Ok(path.is_file().then_some(path))
    }

    /// Copies the contest's currently effective workspace template (`templates/<name>.typ` and
    /// optional companion directory `templates/<name>/`) into `contests/<contest_id>/template.typ`
    /// (and `contests/<contest_id>/template/`) so this contest can be customized independently.
    /// Rewrites `<name>/` relative import path prefixes in `template.typ` to `template/`.
    /// Refuses to overwrite an existing contest-local template.
    pub fn detach_contest_template(&self, contest_id: &str) -> Result<String> {
        check_id(contest_id)?;
        let rel = format!("contests/{contest_id}/template.typ");
        self.check_writable(&rel)?;
        let contest = self.load_contest(contest_id)?;
        let dest = self.resolve(&rel)?;
        if dest.exists() {
            let actual = fs::read(&dest)
                .map(|b| content_hash(&b))
                .unwrap_or_default();
            return Err(Error::Conflict {
                path: rel,
                expected: String::new(),
                actual,
            });
        }
        let tpl_name = contest
            .meta
            .template
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| self.default_template())
            .unwrap_or_else(|| "olymp-classic".into());
        check_id(&tpl_name)?;
        let bundle = self
            .read_workspace_template_bundle(&tpl_name)
            .map_err(|e| match e {
                Error::NotFound(_) => Error::NotFound(format!("template {tpl_name:?}")),
                other => other,
            })?;
        let entry_bytes =
            rewrite_template_bundle_entry(&bundle.entry_bytes, &tpl_name, "template", "template/");
        let companion_files =
            rewrite_template_bundle_companions(&bundle.companion_files, &tpl_name, |sub_rel| {
                "../".repeat(sub_rel.matches('/').count())
            });
        let parent_rel = format!("contests/{contest_id}");
        self.write_template_bundle_at(&parent_rel, "template", &entry_bytes, &companion_files)?;
        self.copy_contest_options_to_local(contest_id, &tpl_name)?;
        Ok(rel)
    }

    /// Removes `contests/<contest_id>/template.typ` and its optional companion directory
    /// `contests/<contest_id>/template/`, restoring the contest to use workspace templates.
    pub fn remove_contest_template(&self, contest_id: &str) -> Result<()> {
        check_id(contest_id)?;
        let rel = format!("contests/{contest_id}/template.typ");
        let dir_rel = format!("contests/{contest_id}/template");
        self.check_writable(&rel)?;
        let abs = self.resolve(&rel)?;
        let meta = fs::symlink_metadata(self.root.join(&rel)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(rel.clone()),
            _ => io(&rel, e),
        })?;
        if is_symlink_or_reparse_point(&meta) {
            return Err(Error::PathEscape(rel));
        }
        if !meta.is_file() {
            return Err(Error::NotFound(rel));
        }
        // Validate companion directory before deleting `template.typ` so a symlink fails cleanly.
        let companion_dir = self.detect_companion_dir(&dir_rel)?;
        if let Some(tracker) = &self.self_writes {
            tracker.record(&rel, watcher::SELF_DELETE_SENTINEL);
        }
        if let Err(e) = fs::remove_file(&abs) {
            if let Some(tracker) = &self.self_writes {
                tracker.unrecord(&rel);
            }
            return Err(io(&rel, e));
        }
        if let Some(dir_abs) = companion_dir {
            self.remove_companion_dir(&dir_rel, &dir_abs)?;
        }
        Ok(())
    }

    fn detect_companion_dir(&self, dir_rel: &str) -> Result<Option<PathBuf>> {
        let raw_path = self.root.join(dir_rel);
        let meta = match fs::symlink_metadata(&raw_path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io(dir_rel, e)),
        };
        if is_symlink_or_reparse_point(&meta) {
            return Err(Error::PathEscape(dir_rel.to_owned()));
        }
        if !meta.is_dir() {
            return Ok(None);
        }
        let abs = self.resolve(dir_rel)?;
        Ok(Some(abs))
    }

    fn read_template_bundle_at(&self, parent_rel: &str, stem: &str) -> Result<TemplateBundle> {
        let entry_rel = format!("{parent_rel}/{stem}.typ");
        let dir_rel = format!("{parent_rel}/{stem}");
        let entry_bytes = self.read_bytes(&entry_rel)?;
        let mut companion_files = BTreeMap::new();
        if let Some(dir_abs) = self.detect_companion_dir(&dir_rel)? {
            self.collect_companion_dir_rec(&dir_rel, &dir_abs, "", &mut companion_files)?;
        }
        Ok(TemplateBundle {
            entry_name: format!("{stem}.typ"),
            companion_dir_name: stem.to_owned(),
            entry_bytes,
            companion_files,
        })
    }

    fn collect_companion_dir_rec(
        &self,
        root_dir_rel: &str,
        dir_abs: &Path,
        prefix: &str,
        out: &mut BTreeMap<String, Vec<u8>>,
    ) -> Result<()> {
        let entries = fs::read_dir(dir_abs).map_err(|e| io(root_dir_rel, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| io(root_dir_rel, e))?;
            let raw_name = entry.file_name();
            let Some(name_str) = raw_name.to_str() else {
                return Err(Error::PathEscape(format!(
                    "{root_dir_rel}/{}",
                    raw_name.to_string_lossy()
                )));
            };
            let sub_rel = if prefix.is_empty() {
                name_str.to_owned()
            } else {
                format!("{prefix}/{name_str}")
            };
            crate::edit::validate_bundle_rel_path(&sub_rel)?;
            let full_rel = format!("{root_dir_rel}/{sub_rel}");
            let child_path = entry.path();
            let meta = fs::symlink_metadata(&child_path).map_err(|e| io(&full_rel, e))?;
            if is_symlink_or_reparse_point(&meta) {
                return Err(Error::PathEscape(full_rel));
            }
            self.resolve(&full_rel)?;
            if meta.is_dir() {
                self.collect_companion_dir_rec(root_dir_rel, &child_path, &sub_rel, out)?;
            } else if meta.is_file() {
                let bytes = fs::read(&child_path).map_err(|e| io(&full_rel, e))?;
                out.insert(sub_rel, bytes);
            }
        }
        Ok(())
    }

    fn write_template_bundle_at(
        &self,
        parent_rel: &str,
        stem: &str,
        entry_bytes: &[u8],
        companion_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<String> {
        self.write_template_bundle_with_entry_writer(
            parent_rel,
            stem,
            companion_files,
            |entry_rel| self.write(entry_rel, entry_bytes),
        )
    }

    fn write_template_bundle_with_entry_writer<F>(
        &self,
        parent_rel: &str,
        stem: &str,
        companion_files: &BTreeMap<String, Vec<u8>>,
        write_entry: F,
    ) -> Result<String>
    where
        F: FnOnce(&str) -> Result<()>,
    {
        let entry_rel = format!("{parent_rel}/{stem}.typ");
        self.check_writable(&entry_rel)?;
        let entry_raw = self.root.join(&entry_rel);
        if let Ok(meta) = fs::symlink_metadata(&entry_raw) {
            if is_symlink_or_reparse_point(&meta) {
                return Err(Error::PathEscape(entry_rel));
            }
            let actual = fs::read(&entry_raw)
                .map(|b| content_hash(&b))
                .unwrap_or_default();
            return Err(Error::Conflict {
                path: entry_rel,
                expected: String::new(),
                actual,
            });
        }
        self.resolve(&entry_rel)?;

        if companion_files.is_empty() {
            write_entry(&entry_rel)?;
            return Ok(entry_rel);
        }

        let dir_rel = format!("{parent_rel}/{stem}");
        self.check_writable(&format!("{dir_rel}/_probe"))?;
        let dir_raw = self.root.join(&dir_rel);
        if let Ok(meta) = fs::symlink_metadata(&dir_raw) {
            if is_symlink_or_reparse_point(&meta) {
                return Err(Error::PathEscape(dir_rel));
            }
            return Err(Error::Conflict {
                path: dir_rel,
                expected: String::new(),
                actual: "exists".into(),
            });
        }
        let dir_path = self.resolve(&dir_rel)?;

        for sub_rel in companion_files.keys() {
            crate::edit::validate_bundle_rel_path(sub_rel)?;
        }

        let parent_abs = self.resolve(parent_rel)?;
        fs::create_dir_all(&parent_abs).map_err(|e| io(parent_rel, e))?;
        let parent_abs = self.resolve(parent_rel)?;

        static TPL_STAGE_COUNTER: AtomicU64 = AtomicU64::new(0);
        let stage_name = format!(
            ".{stem}.tpl-stage-{}-{}",
            std::process::id(),
            TPL_STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let stage_dir = parent_abs.join(&stage_name);

        let stage_result: Result<()> = (|| {
            fs::create_dir_all(&stage_dir).map_err(|e| io(&dir_rel, e))?;
            for (sub_rel, bytes) in companion_files {
                let target_rel = format!("{dir_rel}/{sub_rel}");
                let target = stage_dir.join(sub_rel);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| io(&target_rel, e))?;
                }
                write_atomic(&target, bytes).map_err(|e| io(&target_rel, e))?;
            }
            Ok(())
        })();

        if let Err(err) = stage_result {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(err);
        }

        if let Err(e) = fs::rename(&stage_dir, &dir_path) {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(io(&dir_rel, e));
        }

        if let Err(err) = write_entry(&entry_rel) {
            let _ = fs::remove_dir_all(&dir_path);
            return Err(err);
        }

        Ok(entry_rel)
    }

    fn remove_companion_dir(&self, dir_rel: &str, dir_abs: &Path) -> Result<()> {
        let meta = fs::symlink_metadata(self.root.join(dir_rel)).map_err(|e| io(dir_rel, e))?;
        if is_symlink_or_reparse_point(&meta) {
            return Err(Error::PathEscape(dir_rel.to_owned()));
        }
        if meta.is_dir() {
            fs::remove_dir_all(dir_abs).map_err(|e| io(dir_rel, e))?;
        }
        Ok(())
    }

    /// Atomically imports an image file from `src_path` into `contests/<id>/assets/` (when
    /// `contest_id` is `Some`) or workspace `assets/` (when `None`), avoiding filename
    /// collisions by appending `-2`, `-3`, etc. Returns the workspace-relative path.
    pub fn import_template_image(
        &self,
        contest_id: Option<&str>,
        src_path: &Path,
    ) -> Result<String> {
        let dir_rel = match contest_id {
            Some(cid) => {
                check_id(cid)?;
                format!("contests/{cid}/assets")
            }
            None => "assets".to_owned(),
        };
        self.check_writable(&format!("{dir_rel}/_probe"))?;
        let bytes = fs::read(src_path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(src_path.display().to_string()),
            _ => io(src_path.display(), e),
        })?;

        let raw_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image.png");
        let (stem, ext) = sanitize_template_image_name(raw_name);
        let mut candidate = format!("{stem}{ext}");
        let mut rel = format!("{dir_rel}/{candidate}");
        let mut suffix = 2u32;
        while self.resolve(&rel)?.exists() {
            candidate = format!("{stem}-{suffix}{ext}");
            rel = format!("{dir_rel}/{candidate}");
            suffix += 1;
        }
        self.write(&rel, &bytes)?;
        Ok(rel)
    }

    /// Reads archived template metadata from `contests/<id>/snapshot/template.toml` if present,
    /// normalizing contest-relative `snapshot/assets/` option values to workspace-relative
    /// `contests/<id>/snapshot/assets/` paths while preserving existing workspace-relative paths.
    pub fn load_snapshot_template(&self, contest_id: &str) -> Option<SnapshotTemplateMeta> {
        check_id(contest_id).ok()?;
        let rel = format!("contests/{contest_id}/snapshot/template.toml");
        let raw = self.read_text(&rel).ok()?;
        let meta: SnapshotTemplateMeta = toml::from_str(&raw).ok()?;
        Some(normalize_contest_snapshot_template_meta(contest_id, meta))
    }

    /// Reads archived editorial template metadata from
    /// `contests/<id>/snapshot/editorial-template.toml` if present, normalizing contest-relative
    /// `snapshot/assets/` option values to workspace-relative `contests/<id>/snapshot/assets/`
    /// paths while preserving existing workspace-relative paths.
    pub fn load_snapshot_editorial_template(
        &self,
        contest_id: &str,
    ) -> Option<SnapshotTemplateMeta> {
        check_id(contest_id).ok()?;
        let rel = format!("contests/{contest_id}/snapshot/editorial-template.toml");
        let raw = self.read_text(&rel).ok()?;
        let meta: SnapshotTemplateMeta = toml::from_str(&raw).ok()?;
        Some(normalize_contest_snapshot_template_meta(contest_id, meta))
    }

    /// Transactionally commits staged problem and contest entity directories into the workspace.
    ///
    /// Acquires `lock_scope("import")`, validates path confinement, writability, and non-existence
    /// of every target directory under the lock, stages all files into a unique temporary
    /// directory under `.xcpc/cache/tmp/`, promotes `problems/<slug>` directories before
    /// `contests/<id>` via `fs::rename`, rolls back all promoted directories on any failure,
    /// cleans up the staging directory via an RAII guard, and records promoted files in
    /// [`SelfWriteTracker`].
    pub fn commit_staged_import(&self, entities: &[StagedImportEntity]) -> Result<()> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if entities.is_empty() {
            return Ok(());
        }

        let _lock = self.lock_scope("import")?;

        struct ValidatedEntity<'a> {
            entity: &'a StagedImportEntity,
            dir_rel: String,
            target_abs: PathBuf,
        }

        let mut seen = HashSet::with_capacity(entities.len());
        let mut validated = Vec::with_capacity(entities.len());

        for entity in entities {
            check_id(&entity.id)?;
            if !seen.insert((entity.kind, entity.id.as_str())) {
                return Err(Error::Invalid {
                    path: format!("{}/{}", entity.kind.dir_prefix(), entity.id),
                    message: format!(
                        "duplicate {} target {:?} in staged import",
                        entity.kind.as_str(),
                        entity.id
                    ),
                });
            }

            let dir_rel = format!("{}/{}", entity.kind.dir_prefix(), entity.id);
            self.check_writable(&format!("{dir_rel}/_probe"))?;

            let raw_target = self.root.join(&dir_rel);
            if let Ok(meta) = fs::symlink_metadata(&raw_target) {
                if is_symlink_or_reparse_point(&meta) {
                    return Err(Error::PathEscape(dir_rel));
                }
                return Err(Error::TargetExists {
                    kind: entity.kind.as_str(),
                    id: entity.id.clone(),
                });
            }

            let target_abs = self.resolve(&dir_rel)?;
            if target_abs.exists() {
                return Err(Error::TargetExists {
                    kind: entity.kind.as_str(),
                    id: entity.id.clone(),
                });
            }

            for file_rel in entity.files.keys() {
                crate::edit::validate_bundle_rel_path(file_rel)?;
                let full_rel = format!("{dir_rel}/{file_rel}");
                self.resolve(&full_rel)?;
            }

            validated.push(ValidatedEntity {
                entity,
                dir_rel,
                target_abs,
            });
        }

        // Order: promote `problems/<slug>` directories before `contests/<id>`.
        validated.sort_by_key(|v| match v.entity.kind {
            ImportEntityKind::Problem => 0u8,
            ImportEntityKind::Contest => 1u8,
        });

        let tmp_root = self.resolve(WORKSPACE_TMP_DIR)?;
        fs::create_dir_all(&tmp_root).map_err(|e| io(WORKSPACE_TMP_DIR, e))?;
        self.resolve(WORKSPACE_TMP_DIR)?;

        static IMPORT_STAGE_COUNTER: AtomicU64 = AtomicU64::new(0);
        let stage_name = format!(
            "import-{}-{}",
            std::process::id(),
            IMPORT_STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let stage_root = tmp_root.join(&stage_name);

        struct StagingDirGuard(PathBuf);
        impl Drop for StagingDirGuard {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _guard = StagingDirGuard(stage_root.clone());

        fs::create_dir_all(&stage_root)
            .map_err(|e| io(format!("{WORKSPACE_TMP_DIR}/{stage_name}"), e))?;

        let mut staged_dirs = Vec::with_capacity(validated.len());
        for (idx, item) in validated.iter().enumerate() {
            let staged_entity_dir = stage_root.join(format!(
                "{idx}-{}-{}",
                item.entity.kind.as_str(),
                item.entity.id
            ));
            fs::create_dir_all(&staged_entity_dir).map_err(|e| io(&item.dir_rel, e))?;
            for (file_rel, bytes) in &item.entity.files {
                let dest = staged_entity_dir.join(file_rel);
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| io(format!("{}/{file_rel}", item.dir_rel), e))?;
                }
                let mut f = fs::File::create(&dest)
                    .map_err(|e| io(format!("{}/{file_rel}", item.dir_rel), e))?;
                f.write_all(bytes)
                    .map_err(|e| io(format!("{}/{file_rel}", item.dir_rel), e))?;
                f.sync_all()
                    .map_err(|e| io(format!("{}/{file_rel}", item.dir_rel), e))?;
            }
            staged_dirs.push(staged_entity_dir);
        }

        let mut promoted_dirs: Vec<PathBuf> = Vec::with_capacity(validated.len());
        let mut promoted_files: Vec<(String, String)> = Vec::new();

        for (item, staged_entity_dir) in validated.iter().zip(staged_dirs.iter()) {
            let promote_res: Result<()> = (|| {
                let parent_rel = item.entity.kind.dir_prefix();
                let parent_abs = self.resolve(parent_rel)?;
                if !parent_abs.exists() {
                    fs::create_dir_all(&parent_abs).map_err(|e| io(parent_rel, e))?;
                    self.resolve(parent_rel)?;
                }
                fs::rename(staged_entity_dir, &item.target_abs)
                    .map_err(|e| io(&item.dir_rel, e))?;
                Ok(())
            })();

            if let Err(err) = promote_res {
                for promoted in promoted_dirs.iter().rev() {
                    let _ = fs::remove_dir_all(promoted);
                }
                return Err(err);
            }

            promoted_dirs.push(item.target_abs.clone());
            if self.self_writes.is_some() {
                for (file_rel, bytes) in &item.entity.files {
                    let ws_rel = format!("{}/{file_rel}", item.dir_rel);
                    promoted_files.push((ws_rel, content_hash(bytes)));
                }
            }
        }

        if let Some(tracker) = &self.self_writes {
            for (ws_rel, hash) in &promoted_files {
                tracker.record(ws_rel, hash);
            }
        }

        Ok(())
    }

    /// Reads archived preamble from `contests/<id>/snapshot/preamble.typ` if present and non-empty.
    pub fn load_snapshot_preamble(&self, contest_id: &str) -> Option<String> {
        check_id(contest_id).ok()?;
        let rel = format!("contests/{contest_id}/snapshot/preamble.typ");
        let text = self.read_text(&rel).ok()?;
        (!text.trim().is_empty()).then_some(text)
    }

    /// Reads archived template metadata from `trds/<id>/snapshot/template.toml` if present.
    pub fn load_trd_snapshot_template(&self, trd_id: &str) -> Option<SnapshotTemplateMeta> {
        check_id(trd_id).ok()?;
        let rel = format!("trds/{trd_id}/snapshot/template.toml");
        let raw = self.read_text(&rel).ok()?;
        toml::from_str(&raw).ok()
    }

    /// Reads archived preamble from `trds/<id>/snapshot/preamble.typ` if present and non-empty.
    pub fn load_trd_snapshot_preamble(&self, trd_id: &str) -> Option<String> {
        check_id(trd_id).ok()?;
        let rel = format!("trds/{trd_id}/snapshot/preamble.typ");
        let text = self.read_text(&rel).ok()?;
        (!text.trim().is_empty()).then_some(text)
    }

    /// Returns `true` when `trds/<trd_id>/template.typ` exists inside the workspace.
    pub fn has_trd_template(&self, trd_id: &str) -> bool {
        check_id(trd_id).is_ok()
            && self
                .root
                .join("trds")
                .join(trd_id)
                .join("template.typ")
                .is_file()
    }

    /// Lists available workspace template names by scanning `templates/*.typ` on disk,
    /// excluding the reserved `preamble` file (`templates/preamble.typ`).
    pub fn list_templates(&self) -> Vec<String> {
        let mut names = Vec::new();
        if let Ok(entries) = fs::read_dir(self.root.join("templates")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && path.extension().and_then(|e| e.to_str()) == Some("typ")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && stem != RESERVED_PREAMBLE_NAME
                    && check_id(stem).is_ok()
                {
                    names.push(stem.to_owned());
                }
            }
            names.sort();
            names.dedup();
        }
        names
    }

    /// Returns a handle to this workspace wired to `tracker` so writes performed through
    /// it are automatically suppressed by a [`WorkspaceWatcher`].
    pub fn with_write_tracker(&self, tracker: SelfWriteTracker) -> Self {
        Self {
            root: self.root.clone(),
            read_only: self.read_only,
            self_writes: Some(tracker),
            notes_cache: Arc::clone(&self.notes_cache),
            training_logs_cache: Arc::clone(&self.training_logs_cache),
            problem_meta_cache: Arc::clone(&self.problem_meta_cache),
        }
    }

    /// Starts recursively watching this workspace and returns `(tracked_ws, watcher, rx)`.
    /// Writes through `tracked_ws` are automatically filtered out as self-writes.
    pub fn watch(&self) -> Result<(Self, WorkspaceWatcher, mpsc::Receiver<WatchEvent>)> {
        let (watcher, rx) = WorkspaceWatcher::start(&self.root)?;
        let tracked = self.with_write_tracker(watcher.tracker());
        Ok((tracked, watcher, rx))
    }

    /// The path on disk of `rel` (relative to the workspace, `/`-separated), if it stays
    /// inside the workspace: no absolute paths, no `..`, and no symbolic link out of it.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf> {
        resolve_confined_path(&self.root, rel)
    }

    /// Reads raw bytes of a workspace file.
    pub fn read_bytes(&self, rel: &str) -> Result<Vec<u8>> {
        let path = self.resolve(rel)?;
        fs::read(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(rel.to_owned()),
            _ => io(rel, e),
        })
    }

    /// Reads a text file.
    pub fn read_text(&self, rel: &str) -> Result<String> {
        let path = self.resolve(rel)?;
        fs::read_to_string(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(rel.to_owned()),
            _ => io(rel, e),
        })
    }

    /// Reads a text file together with its lowercase SHA-256 hex digest.
    pub fn read_text_with_hash(&self, rel: &str) -> Result<(String, String)> {
        let text = self.read_text(rel)?;
        let hash = content_hash(text.as_bytes());
        Ok((text, hash))
    }

    fn read_optional(&self, rel: &str) -> Result<Option<String>> {
        match self.read_text(rel) {
            Ok(text) => Ok(Some(text)),
            Err(Error::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether writing `rel` is allowed: not read-only, and not in a frozen contest.
    pub fn check_writable(&self, rel: &str) -> Result<()> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        let path = self.resolve(rel)?;
        let inside = path.strip_prefix(self.root.join("contests")).ok();
        if let Some(Component::Normal(id_os)) = inside.and_then(|p| p.components().next()) {
            let id = id_os.to_string_lossy();
            if check_id(&id).is_ok()
                && let Ok(c) = self.load_contest(&id)
            {
                if c.meta.archived {
                    return Err(Error::Archived(id.into_owned()));
                }
                if c.meta.frozen {
                    return Err(Error::Frozen(id.into_owned()));
                }
            }
        }
        let inside_trd = path.strip_prefix(self.root.join("trds")).ok();
        if let Some(Component::Normal(id_os)) = inside_trd.and_then(|p| p.components().next()) {
            let id = id_os.to_string_lossy();
            if check_id(&id).is_ok()
                && let Ok(trd) = self.load_trd(&id)
            {
                if trd.meta.archived {
                    return Err(Error::TrdArchived(id.into_owned()));
                }
                if trd.meta.frozen {
                    return Err(Error::TrdFrozen(id.into_owned()));
                }
            }
        }
        Ok(())
    }

    /// Writes `bytes` to `rel` atomically, creating its directory.
    pub fn write(&self, rel: &str, bytes: &[u8]) -> Result<()> {
        self.write_checked(rel, bytes, None).map(|_| ())
    }

    /// Atomically writes `bytes` to `rel`, returning its new SHA-256 hex digest.
    ///
    /// When `expected_hash` is `Some(expected)`, verifies that the file currently on
    /// disk hashes to `expected` (with `""` matching a missing file) and returns
    /// [`Error::Conflict`] if another writer modified it.
    pub fn write_checked(
        &self,
        rel: &str,
        bytes: &[u8],
        expected_hash: Option<&str>,
    ) -> Result<String> {
        self.check_writable(rel)?;
        let path = self.resolve(rel)?;

        if let Some(expected) = expected_hash {
            let actual = match fs::read(&path) {
                Ok(existing) => content_hash(&existing),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(e) => return Err(io(rel, e)),
            };
            if actual != expected {
                return Err(Error::Conflict {
                    path: rel.to_owned(),
                    expected: expected.to_owned(),
                    actual,
                });
            }
        }

        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| io(rel, e))?;
            // Creating it may have gone through a link: check again.
            self.resolve(rel)?;
        }
        self.commit_atomic(rel, &path, bytes)
    }

    /// Internal write path used exclusively by [`Workspace::unfreeze_contest`] to flip
    /// `frozen = false` on a frozen contest while still enforcing read-only & sandbox.
    pub(crate) fn write_unfreeze_bypass(&self, rel: &str, bytes: &[u8]) -> Result<String> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        let path = self.resolve(rel)?;
        self.commit_atomic(rel, &path, bytes)
    }

    fn commit_atomic(&self, rel: &str, path: &Path, bytes: &[u8]) -> Result<String> {
        let new_hash = content_hash(bytes);
        if let Some(tracker) = &self.self_writes {
            tracker.record(rel, &new_hash);
        }
        if let Err(e) = write_atomic(path, bytes) {
            if let Some(tracker) = &self.self_writes {
                tracker.unrecord(rel);
            }
            return Err(io(rel, e));
        }
        Ok(new_hash)
    }

    // ---- Problems ----------------------------------------------------------------------

    /// The IDs of the problems (directories of `problems/` with a `problem.toml`), sorted.
    pub fn list_problems(&self) -> Result<Vec<String>> {
        self.list_dirs("problems", "problem.toml")
    }

    /// Loads only `problems/<id>/problem.toml` without reading statements, editorial, or samples.
    pub fn load_problem_meta(&self, id: &str) -> Result<ProblemMeta> {
        check_id(id)?;
        let meta_path = format!("problems/{id}/problem.toml");
        let abs = self.resolve(&meta_path)?;
        if let Some(stamp) = file_stamp(&abs)
            && let Ok(guard) = self.problem_meta_cache.lock()
            && let Some((cached_stamp, cached_meta)) = guard.get(id)
            && *cached_stamp == stamp
        {
            return Ok(cached_meta.clone());
        }
        let raw = fs::read_to_string(&abs).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(format!("problem {id:?}")),
            _ => io(&meta_path, e),
        })?;
        let meta: ProblemMeta = parse_toml(&meta_path, &raw)?;
        if let Some(stamp) = file_stamp(&abs)
            && let Ok(mut guard) = self.problem_meta_cache.lock()
        {
            guard.insert(id.to_owned(), (stamp, meta.clone()));
        }
        Ok(meta)
    }

    /// Single-pass confined metadata scan for a problem or frozen snapshot directory.
    ///
    /// Resolves `dir_rel` once with [`resolve_confined_path`], inspects directory entries
    /// without reading statement/editorial Markdown bodies or `samples/*`, enforces symlink
    /// confinement on every inspected child, and bypasses `problem_meta_cache` to avoid
    /// mutex contention during parallel workspace scans.
    pub(crate) fn scan_problem_dir_meta(
        &self,
        dir_rel: &str,
        include_solutions_and_package: bool,
    ) -> Result<ScannedProblemDir> {
        let dir_abs = self.resolve(dir_rel)?;
        let entries = match fs::read_dir(&dir_abs) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::NotFound(format!("{dir_rel}/problem.toml")));
            }
            Err(e) => return Err(io(dir_rel, e)),
        };

        let mut meta_abs: Option<PathBuf> = None;
        let mut has_stmt_default = false;
        let mut has_stmt_zh = false;
        let mut has_stmt_en = false;
        let mut has_editorial = false;
        let mut has_interactor = false;
        let mut solutions_dir_abs: Option<PathBuf> = None;

        for entry in entries {
            let entry = entry.map_err(|e| io(dir_rel, e))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            match name.as_str() {
                "problem.toml" => {
                    let child_rel = format!("{dir_rel}/problem.toml");
                    meta_abs = resolve_confined_dir_entry(
                        &self.root, &dir_abs, &entry, &child_rel, false,
                    )?;
                }
                "statement.md" => {
                    let child_rel = format!("{dir_rel}/statement.md");
                    has_stmt_default = resolve_confined_dir_entry(
                        &self.root, &dir_abs, &entry, &child_rel, false,
                    )?
                    .is_some();
                }
                "statement.zh.md" => {
                    let child_rel = format!("{dir_rel}/statement.zh.md");
                    has_stmt_zh = resolve_confined_dir_entry(
                        &self.root, &dir_abs, &entry, &child_rel, false,
                    )?
                    .is_some();
                }
                "statement.en.md" => {
                    let child_rel = format!("{dir_rel}/statement.en.md");
                    has_stmt_en = resolve_confined_dir_entry(
                        &self.root, &dir_abs, &entry, &child_rel, false,
                    )?
                    .is_some();
                }
                "editorial.md" => {
                    let child_rel = format!("{dir_rel}/editorial.md");
                    has_editorial = resolve_confined_dir_entry(
                        &self.root, &dir_abs, &entry, &child_rel, false,
                    )?
                    .is_some();
                }
                "interactor.cpp" if include_solutions_and_package => {
                    let child_rel = format!("{dir_rel}/interactor.cpp");
                    has_interactor = resolve_confined_dir_entry(
                        &self.root, &dir_abs, &entry, &child_rel, false,
                    )?
                    .is_some();
                }
                "solutions" if include_solutions_and_package => {
                    let child_rel = format!("{dir_rel}/solutions");
                    solutions_dir_abs =
                        resolve_confined_dir_entry(&self.root, &dir_abs, &entry, &child_rel, true)?;
                }
                _ => {}
            }
        }

        let meta_rel = format!("{dir_rel}/problem.toml");
        let Some(meta_abs) = meta_abs else {
            return Err(Error::NotFound(meta_rel));
        };
        let raw = fs::read_to_string(&meta_abs).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(meta_rel.clone()),
            _ => io(&meta_rel, e),
        })?;
        let meta: ProblemMeta = parse_toml(&meta_rel, &raw)?;

        let mut statements = Vec::with_capacity(
            usize::from(has_stmt_default) + usize::from(has_stmt_zh) + usize::from(has_stmt_en),
        );
        if has_stmt_default {
            statements.push((None, format!("{dir_rel}/statement.md")));
        }
        if has_stmt_zh {
            statements.push((
                Some(Language::Chinese),
                format!("{dir_rel}/statement.zh.md"),
            ));
        }
        if has_stmt_en {
            statements.push((
                Some(Language::English),
                format!("{dir_rel}/statement.en.md"),
            ));
        }

        let mut has_solutions = false;
        let mut has_any_solution_file = false;
        if let Some(sol_abs) = solutions_dir_abs {
            let sol_rel = format!("{dir_rel}/solutions");
            match fs::read_dir(&sol_abs) {
                Ok(sol_entries) => {
                    for sol_entry in sol_entries {
                        let sol_entry = sol_entry.map_err(|e| io(&sol_rel, e))?;
                        let Ok(sol_name) = sol_entry.file_name().into_string() else {
                            continue;
                        };
                        if sol_name.starts_with('.') {
                            if sol_entry.file_type().is_ok_and(|ft| ft.is_file()) {
                                has_any_solution_file = true;
                            }
                            continue;
                        }
                        let file_rel = format!("{sol_rel}/{sol_name}");
                        if resolve_confined_dir_entry(
                            &self.root, &sol_abs, &sol_entry, &file_rel, false,
                        )?
                        .is_some()
                        {
                            has_solutions = true;
                            has_any_solution_file = true;
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io(&sol_rel, e)),
            }
        }

        let has_package = if include_solutions_and_package {
            !meta.test.is_empty()
                || !meta.solutions.is_empty()
                || !meta.subtask.is_empty()
                || has_interactor
                || has_any_solution_file
        } else {
            false
        };

        Ok(ScannedProblemDir {
            meta,
            statements,
            has_editorial,
            has_solutions,
            has_package,
        })
    }

    pub fn load_problem(&self, id: &str) -> Result<Problem> {
        check_id(id)?;
        self.load_problem_at(id, &format!("problems/{id}"))
            .map_err(|e| match e {
                Error::NotFound(p) if p == format!("problems/{id}/problem.toml") => {
                    Error::NotFound(format!("problem {id:?}"))
                }
                e => e,
            })
    }

    /// Loads a problem rooted at an explicit workspace-relative directory
    /// (e.g. `problems/<slug>` or `contests/<id>/snapshot/<label>`).
    pub fn load_problem_at(&self, id: &str, dir: &str) -> Result<Problem> {
        let meta_path = format!("{dir}/problem.toml");
        let meta: ProblemMeta = parse_toml(&meta_path, &self.read_text(&meta_path)?)?;
        let mut statements = Vec::new();
        for language in [None, Some(Language::Chinese), Some(Language::English)] {
            let name = match language {
                None => "statement.md".to_owned(),
                Some(l) => format!("statement.{}.md", l.suffix()),
            };
            let path = format!("{dir}/{name}");
            if let Some(text) = self.read_optional(&path)? {
                statements.push(Statement {
                    language,
                    file: TextFile { path, text },
                });
            }
        }
        let editorial_path = format!("{dir}/editorial.md");
        let editorial = self.read_optional(&editorial_path)?.map(|text| TextFile {
            path: editorial_path,
            text,
        });
        Ok(Problem {
            id: id.to_owned(),
            dir: dir.to_owned(),
            meta,
            statements,
            samples: self.load_samples(&format!("{dir}/samples"))?,
            editorial,
        })
    }

    /// `samples/<name>.in` with `<name>.ans` (or `.out`), sorted by name.
    ///
    /// Unpaired `.in` files are gracefully skipped so compilation can proceed and
    /// `xcpc-lint` can report them as warnings via [`Self::inspect_samples`].
    fn load_samples(&self, dir: &str) -> Result<Vec<Sample>> {
        let path = self.resolve(dir)?;
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(dir, e)),
        };
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.'))
            .filter_map(|n| n.strip_suffix(".in").map(str::to_owned))
            .filter(|stem| !stem.is_empty())
            .collect();
        names.sort();
        let mut samples = Vec::with_capacity(names.len());
        for name in names {
            let output = match self.read_optional(&format!("{dir}/{name}.ans"))? {
                Some(text) => text,
                None => match self.read_optional(&format!("{dir}/{name}.out"))? {
                    Some(text) => text,
                    None => continue,
                },
            };
            let input = self.read_text(&format!("{dir}/{name}.in"))?;
            samples.push(Sample {
                name,
                input,
                output,
            });
        }
        Ok(samples)
    }

    /// Inspects a `samples/` directory for valid pairs, orphan `.in` / `.ans` / `.out`
    /// files, and whether the paired stems are contiguously numbered from `01`.
    pub fn inspect_samples(&self, dir: &str) -> Result<SampleInventory> {
        let path = self.resolve(dir)?;
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(SampleInventory::default());
            }
            Err(e) => return Err(io(dir, e)),
        };

        let mut inputs: BTreeSet<String> = BTreeSet::new();
        let mut ans_outputs: BTreeSet<String> = BTreeSet::new();
        let mut out_outputs: BTreeSet<String> = BTreeSet::new();

        for entry in entries {
            let entry = entry.map_err(|e| io(dir, e))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if !self.resolve(&format!("{dir}/{name}"))?.is_file() {
                continue;
            }
            if let Some(stem) = name.strip_suffix(".in").filter(|s| !s.is_empty()) {
                inputs.insert(stem.to_owned());
            } else if let Some(stem) = name.strip_suffix(".ans").filter(|s| !s.is_empty()) {
                ans_outputs.insert(stem.to_owned());
            } else if let Some(stem) = name.strip_suffix(".out").filter(|s| !s.is_empty()) {
                out_outputs.insert(stem.to_owned());
            }
        }

        let mut pairs = Vec::new();
        let mut orphan_inputs = Vec::new();
        for stem in &inputs {
            if ans_outputs.contains(stem) || out_outputs.contains(stem) {
                pairs.push(stem.clone());
            } else {
                orphan_inputs.push(format!("{stem}.in"));
            }
        }

        let mut orphan_outputs = Vec::new();
        for stem in &ans_outputs {
            if !inputs.contains(stem) {
                orphan_outputs.push(format!("{stem}.ans"));
            }
        }
        for stem in &out_outputs {
            if !inputs.contains(stem) {
                orphan_outputs.push(format!("{stem}.out"));
            }
        }
        orphan_outputs.sort();

        let non_contiguous = pairs
            .iter()
            .enumerate()
            .any(|(i, stem)| *stem != format!("{:02}", i + 1));

        Ok(SampleInventory {
            pairs,
            orphan_inputs,
            orphan_outputs,
            non_contiguous,
        })
    }

    /// Saves `samples` into `problems/<id>/samples/` as `01.in`/`01.ans`..`NN.in`/`NN.ans`.
    ///
    /// Strips UTF-8 BOM (`\u{FEFF}`) and `\r`, writes all target files atomically before
    /// pruning surplus old sample files (so reordering never loses data), and removes any
    /// stale `.out` / out-of-range sample files.
    pub fn save_samples(&self, id: &str, samples: &[(String, String)]) -> Result<()> {
        check_id(id)?;
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        let meta_rel = format!("problems/{id}/problem.toml");
        if !self.resolve(&meta_rel)?.is_file() {
            return Err(Error::NotFound(format!("problem {id:?}")));
        }

        let samples_dir_rel = format!("problems/{id}/samples");
        let samples_dir = self.resolve(&samples_dir_rel)?;

        let mut written: HashSet<String> = HashSet::with_capacity(samples.len() * 2);
        for (idx, (input, output)) in samples.iter().enumerate() {
            let stem = format!("{:02}", idx + 1);
            let in_name = format!("{stem}.in");
            let ans_name = format!("{stem}.ans");
            let clean_in = clean_sample_text(input);
            let clean_out = clean_sample_text(output);
            self.write(&format!("{samples_dir_rel}/{in_name}"), clean_in.as_bytes())?;
            self.write(
                &format!("{samples_dir_rel}/{ans_name}"),
                clean_out.as_bytes(),
            )?;
            written.insert(in_name);
            written.insert(ans_name);
        }

        if samples_dir.is_dir() {
            let entries = fs::read_dir(&samples_dir).map_err(|e| io(&samples_dir_rel, e))?;
            for entry in entries {
                let entry = entry.map_err(|e| io(&samples_dir_rel, e))?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                let is_sample_ext =
                    name.ends_with(".in") || name.ends_with(".ans") || name.ends_with(".out");
                if is_sample_ext && !written.contains(&name) {
                    let file_rel = format!("{samples_dir_rel}/{name}");
                    let file_path = self.resolve(&file_rel)?;
                    if file_path.is_file() {
                        fs::remove_file(&file_path).map_err(|e| io(&file_rel, e))?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Writes a problem's `problem.toml`.
    pub fn save_problem_meta(&self, id: &str, meta: &ProblemMeta) -> Result<()> {
        check_id(id)?;
        if let Some(group) = &meta.group {
            normalize_group_name(group)?;
        }
        let text = toml::to_string(meta).expect("problem metadata serializes");
        self.write(&format!("problems/{id}/problem.toml"), text.as_bytes())
    }

    // ---- Contests ----------------------------------------------------------------------

    /// The IDs of the contests (directories of `contests/` with a `contest.toml`), sorted.
    pub fn list_contests(&self) -> Result<Vec<String>> {
        self.list_dirs("contests", "contest.toml")
    }

    pub fn load_contest(&self, id: &str) -> Result<Contest> {
        check_id(id)?;
        let dir = format!("contests/{id}");
        let path = format!("{dir}/contest.toml");
        let text = self.read_text(&path).map_err(|e| match e {
            Error::NotFound(_) => Error::NotFound(format!("contest {id:?}")),
            e => e,
        })?;
        let meta: ContestMeta = parse_toml(&path, &text)?;
        for item in &meta.problems {
            check_id(&item.id).map_err(|e| Error::Invalid {
                path: path.clone(),
                message: e.to_string(),
            })?;
            if !is_label(&item.label) {
                return Err(Error::Invalid {
                    path: path.clone(),
                    message: format!("invalid label {:?}", item.label),
                });
            }
        }
        Ok(Contest {
            id: id.to_owned(),
            dir,
            meta,
        })
    }

    /// A contest's problems in order: from the problem library, or from the snapshot
    /// (`snapshot/<label>/`) once it is frozen.
    pub fn contest_problems(&self, contest: &Contest) -> Result<Vec<(ContestItem, Problem)>> {
        contest
            .meta
            .problems
            .iter()
            .map(|item| {
                let problem = if contest.meta.frozen {
                    let dir = format!("{}/snapshot/{}", contest.dir, item.label);
                    self.load_problem_at(&item.id, &dir)?
                } else {
                    self.load_problem(&item.id)?
                };
                Ok((item.clone(), problem))
            })
            .collect()
    }

    /// Writes a contest's `contest.toml`. Freezing goes through [`Self::freeze_commit`];
    /// nothing may write a frozen contest except [`Self::unfreeze_contest`].
    pub fn save_contest_meta(&self, id: &str, meta: &ContestMeta) -> Result<()> {
        check_id(id)?;
        let text = toml::to_string(meta).expect("contest metadata serializes");
        self.write(&format!("contests/{id}/contest.toml"), text.as_bytes())
    }

    fn list_dirs(&self, parent: &str, marker: &str) -> Result<Vec<String>> {
        let path = self.resolve(parent)?;
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(parent, e)),
        };
        let mut ids: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|id| check_id(id).is_ok())
            .filter(|id| path.join(id).join(marker).is_file())
            .collect();
        ids.sort();
        Ok(ids)
    }
}

fn system_time_to_rfc3339_utc(time: SystemTime) -> String {
    let secs = match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(err) => -(err.duration().as_secs() as i64),
    };
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Extracts a concise plain-text excerpt from the first 1–2 non-empty lines of
/// `editorial.md`, stripping Markdown heading `#`, blockquote, list, and emphasis
/// markers, and capping cleanly at 140 Unicode scalar values.
fn extract_editorial_excerpt(markdown: &str) -> String {
    const MAX_CHARS: usize = 140;
    let mut lines = Vec::with_capacity(2);
    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("```")
            || trimmed.starts_with("~~~")
            || is_horizontal_rule(trimmed)
        {
            continue;
        }
        let cleaned = clean_markdown_excerpt_line(trimmed);
        if cleaned.is_empty() {
            continue;
        }
        lines.push(cleaned);
        if lines.len() >= 2 {
            break;
        }
    }
    let joined = lines.join(" ");
    if joined.chars().count() <= MAX_CHARS {
        return joined;
    }
    let truncated: String = joined.chars().take(MAX_CHARS - 1).collect();
    format!("{}…", truncated.trim_end())
}

fn is_horizontal_rule(s: &str) -> bool {
    let mut ch = None;
    let mut count = 0usize;
    for c in s.chars() {
        if c.is_whitespace() {
            continue;
        }
        if matches!(c, '-' | '*' | '_') && ch.is_none_or(|prev| prev == c) {
            ch = Some(c);
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

fn clean_markdown_excerpt_line(line: &str) -> String {
    let mut s = line.trim();
    // Strip leading blockquote markers (`>`).
    while let Some(rest) = s.strip_prefix('>') {
        s = rest.trim_start();
    }
    // Strip ATX heading markers (`#`, `##`, ...).
    let hash_count = s.bytes().take_while(|&b| b == b'#').count();
    if hash_count > 0 {
        let after = &s[hash_count..];
        if after.is_empty() || after.starts_with(char::is_whitespace) {
            s = after.trim_start();
            // Also strip optional closing `#`s.
            s = s.trim_end_matches('#').trim_end();
        }
    }
    // Strip unordered list bullets (`- `, `* `, `+ `).
    if let Some(rest) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
    {
        s = rest.trim_start();
    } else {
        // Strip ordered list prefix (`1. `, `2) `).
        let digits = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 {
            let after = &s[digits..];
            if let Some(rest) = after
                .strip_prefix(". ")
                .or_else(|| after.strip_prefix(") "))
            {
                s = rest.trim_start();
            }
        }
    }

    // Strip common inline Markdown emphasis/code markers.
    let stripped = s
        .replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "");

    // Strip paired/boundary single `*` emphasis markers while preserving spaced `*` (e.g. `$a * b$`).
    let mut out = String::with_capacity(stripped.len());
    for token in stripped.split_whitespace() {
        let clean_tok = token.trim_matches('*');
        if clean_tok.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(clean_tok);
    }
    out
}

fn sanitize_template_image_name(raw_name: &str) -> (String, String) {
    let p = Path::new(raw_name);
    let ext_raw = p
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()));
    let ext = match ext_raw {
        Some(e) => format!(".{e}"),
        None => String::new(),
    };
    let stem_raw = p.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let mut stem: String = stem_raw
        .trim()
        .chars()
        .map(|c| {
            if matches!(
                c,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
            ) || c.is_control()
                || c.is_whitespace()
            {
                '-'
            } else {
                c
            }
        })
        .collect();
    stem = stem.trim_matches(['.', '-']).to_owned();
    let candidate = format!("{stem}{ext}");
    if stem.is_empty() || !is_safe_asset_name(&candidate) {
        (
            "image".to_owned(),
            if ext.is_empty() {
                ".png".to_owned()
            } else {
                ext
            },
        )
    } else {
        (stem, ext)
    }
}

fn clean_sample_text(s: &str) -> String {
    s.replace(['\u{FEFF}', '\r'], "")
}

/// A problem's label in a contest: `A`, `B`, …, `A1`.
fn is_label(label: &str) -> bool {
    !label.is_empty() && label.len() <= 8 && label.chars().all(|c| c.is_ascii_alphanumeric())
}

pub(crate) fn parse_toml<T: serde::de::DeserializeOwned>(path: &str, text: &str) -> Result<T> {
    toml::from_str(text).map_err(|e| Error::Invalid {
        path: path.to_owned(),
        message: e.to_string().trim_end().to_owned(),
    })
}

pub(crate) fn io(path: impl std::fmt::Display, source: std::io::Error) -> Error {
    Error::Io {
        path: path.to_string(),
        source,
    }
}

fn is_symlink_or_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn normalize_contest_snapshot_template_meta(
    contest_id: &str,
    mut meta: SnapshotTemplateMeta,
) -> SnapshotTemplateMeta {
    for val in meta.options.values_mut() {
        if let TemplateOptionValue::String(s) = val {
            let trimmed = s.trim();
            if trimmed.starts_with("snapshot/assets/") {
                *s = format!("contests/{contest_id}/{trimmed}");
            }
        }
    }
    meta
}

fn is_typst_file(rel: &str) -> bool {
    Path::new(rel)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("typ"))
}

fn rewrite_template_bundle_entry(
    bytes: &[u8],
    old_prefix: &str,
    new_rel_prefix: &str,
    new_root_prefix: &str,
) -> Vec<u8> {
    rewrite_template_bundle_prefix_inner(
        bytes,
        old_prefix,
        Some(new_rel_prefix),
        Some(new_root_prefix),
    )
}

fn rewrite_template_bundle_companions<F>(
    companion_files: &BTreeMap<String, Vec<u8>>,
    old_prefix: &str,
    mut new_root_prefix_for: F,
) -> BTreeMap<String, Vec<u8>>
where
    F: FnMut(&str) -> String,
{
    companion_files
        .iter()
        .map(|(sub_rel, bytes)| {
            if is_typst_file(sub_rel) {
                let replacement = new_root_prefix_for(sub_rel);
                let rewritten = rewrite_template_bundle_prefix_inner(
                    bytes,
                    old_prefix,
                    None,
                    Some(&replacement),
                );
                (sub_rel.clone(), rewritten)
            } else {
                (sub_rel.clone(), bytes.clone())
            }
        })
        .collect()
}

fn rewrite_template_bundle_prefix_inner(
    bytes: &[u8],
    old_prefix: &str,
    new_rel_prefix: Option<&str>,
    new_root_prefix: Option<&str>,
) -> Vec<u8> {
    if old_prefix.is_empty() {
        return bytes.to_vec();
    }
    let old_root = format!("/templates/{old_prefix}/");
    let rel_changed = new_rel_prefix.is_some_and(|p| p != old_prefix);
    let root_changed = new_root_prefix.is_some_and(|p| p != old_root);
    if !rel_changed && !root_changed {
        return bytes.to_vec();
    }
    let Ok(src) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    let old_slash = format!("{old_prefix}/");
    let old_dot_slash = format!("./{old_prefix}/");
    let mut out = String::with_capacity(src.len());
    let b = src.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        // Line comment `// ... \n`
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            out.push_str(&src[start..i]);
            continue;
        }
        // Nested block comment `/* ... */`
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut depth = 1usize;
            while i < b.len() && depth > 0 {
                if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && i + 1 < b.len() && b[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            out.push_str(&src[start..i]);
            continue;
        }
        // Raw span `` `...` `` or `` ```...``` ``
        if b[i] == b'`' {
            let start = i;
            let mut ticks = 0usize;
            while i < b.len() && b[i] == b'`' {
                ticks += 1;
                i += 1;
            }
            while i < b.len() {
                if b[i] == b'`' {
                    let mut close = 0usize;
                    while i < b.len() && b[i] == b'`' {
                        close += 1;
                        i += 1;
                    }
                    if close == ticks {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push_str(&src[start..i]);
            continue;
        }
        // Double-quoted string literal `"..."`
        if b[i] == b'"' {
            out.push('"');
            i += 1;
            let content_start = i;
            while i < b.len() {
                if b[i] == b'\\' {
                    i = (i + 2).min(b.len());
                } else if b[i] == b'"' {
                    break;
                } else {
                    i += 1;
                }
            }
            let inner = &src[content_start..i];
            if let Some(root_repl) = new_root_prefix
                && let Some(rest) = inner.strip_prefix(&old_root)
            {
                out.push_str(root_repl);
                out.push_str(rest);
            } else if let Some(rel_repl) = new_rel_prefix
                && let Some(rest) = inner.strip_prefix(&old_slash)
            {
                out.push_str(rel_repl);
                out.push('/');
                out.push_str(rest);
            } else if let Some(rel_repl) = new_rel_prefix
                && let Some(rest) = inner.strip_prefix(&old_dot_slash)
            {
                out.push_str("./");
                out.push_str(rel_repl);
                out.push('/');
                out.push_str(rest);
            } else {
                out.push_str(inner);
            }
            if i < b.len() && b[i] == b'"' {
                out.push('"');
                i += 1;
            }
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.into_bytes()
}

/// Writes `bytes` to `path` through a temporary file in the same directory, flushed to
/// disk, then renamed over it: readers see the old file or the new one, never a part.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("the path has no file name"))?;
    let tmp = dir.join(format!(
        ".{}.tmp-{}-{}",
        name.to_string_lossy(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Creates any missing parent directories for `path`, then writes `bytes` atomically via
/// [`write_atomic`].
pub fn write_atomic_ensuring_parent(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    write_atomic(path, bytes)
}

#[cfg(test)]
mod snippet_tests;
#[cfg(test)]
mod tests;
