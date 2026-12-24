//! `xcpc`: the headless entry point, a thin shell over the Core crates.
//!
//! - `xcpc init [dir]`: initialize a new workspace (never overwrites existing `AGENTS.md`);
//! - `xcpc build|check|render <problem|contest> <id>`: publish + preflight lint (`xcpc-lint`);
//! - `xcpc search [query] ...`: scan the workspace index and search problem metadata;
//! - `xcpc show <problem|contest> <id>`: inspect problem details or contest pages & stats;
//! - `xcpc contest compose|override|freeze|unfreeze`: compose contests, manage overrides & snapshots;
//! - `xcpc list`, `xcpc fonts`;
//! - `xcpc mcp`: the same Core over MCP (stdio), without unfreeze.
//!
//! With `--json`, stdout carries one JSON object. Exit codes:
//! - 0: success
//! - 1: document or lint error
//! - 2: usage, workspace, I/O, frozen, conflict, or unconfirmed error

use std::io::{IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result};
use base64::Engine as _;
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::json;
use xcpc_convert::publish::{self, Kind, Report, Target};
use xcpc_domain::{
    BatchItemStatus, BatchReport, ContestMetaPatch, DiffKind, Difficulty, GroupFilter, Language,
    LimitsPatch, OverridePatch, Patch, ProblemSource, SearchQuery, SyncedProblemStatus,
    TrainingLogEntry, TrainingLogStatus,
};
use xcpc_engine::{Engine, FontOptions};
use xcpc_storage::{CreateProblemOptions, Workspace, WorkspaceIndex};

use xcpc_agent::dispatcher::{engine_with_plugins, notes_mcp, views};

mod env_cli;
mod info_cli;
mod mcp;
mod practice_cli;
mod trd_cli;

#[derive(Parser)]
#[command(name = "xcpc", version, about = "XCPC Workstation command line")]
struct Cli {
    /// Print one machine-readable JSON object on stdout.
    #[arg(long, global = true)]
    json: bool,
    /// The workspace (default: $XCPC_WORKSPACE, else the one the current directory is in).
    #[arg(long, short, global = true)]
    workspace: Option<PathBuf>,
    /// Refuse every write to the workspace.
    #[arg(long, global = true)]
    read_only: bool,
    /// Also use the operating system's fonts (after XCPC_FONT_DIRS).
    #[arg(long, global = true)]
    system_fonts: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize a new XCPC workspace (creates workspace.toml, problems/, contests/, .gitignore, AGENTS.md).
    Init {
        /// Populate the workspace with the built-in example contest and problems.
        #[arg(long)]
        example: bool,
        /// Language for `--example` (`chinese`/`zh` or `english`/`en`; defaults to `chinese`).
        #[arg(long, alias = "language")]
        lang: Option<Lang>,
        /// Target directory (defaults to current directory `.`).
        dir: Option<PathBuf>,
    },
    /// Typeset a problem, a contest, or an ad-hoc merged booklet of problems and write its PDF.
    Build {
        /// What to typeset: `problem`, `contest`, or `problems` (merged booklet).
        kind: BuildKind,
        /// Problem ID, contest ID, or one or more problem IDs (when kind is `problems`).
        #[arg(value_name = "ID", required = true)]
        ids: Vec<String>,
        /// The editorial book instead of the statements.
        #[arg(long)]
        editorial: bool,
        /// The language to set the problem(s) in (a contest has its own).
        #[arg(long, alias = "lang")]
        language: Option<Lang>,
        /// Booklet title (for `build problems`).
        #[arg(long)]
        title: Option<String>,
        /// Show cover page (`true` or `false`; for `build problems`).
        #[arg(long)]
        cover: Option<bool>,
        /// Override template ID (workspace template ID or `plugin:<plugin_id>/<template_id>`).
        #[arg(long)]
        template: Option<String>,
        /// Write the PDF here (default: build/<title>.pdf in the workspace).
        #[arg(long = "output", alias = "out", short = 'o')]
        out: Option<PathBuf>,
        /// Also write the generated Typst source here.
        #[arg(long)]
        emit_typst: Option<PathBuf>,
        /// Quality gate stage (`draft`, `ready`, or `release`; defaults to `ready`).
        #[arg(long, value_enum, default_value_t = CliCheckStage::Ready)]
        stage: CliCheckStage,
    },
    /// Typeset, run preflight lint, and report diagnostics, pages and overflows; write nothing.
    Check {
        #[command(flatten)]
        what: What,
        /// Quality gate stage (`draft`, `ready`, or `release`; defaults to `ready`).
        #[arg(long, value_enum, default_value_t = CliCheckStage::Ready)]
        stage: CliCheckStage,
    },
    /// Typeset and render pages to PNG.
    Render {
        #[command(flatten)]
        what: What,
        /// Output directory (default: build/<id>/ in the workspace); pages are
        /// `page-<n>.png` (1-based).
        #[arg(long, short)]
        out: Option<PathBuf>,
        /// Pixels per point (2.0 ≈ 144 dpi).
        #[arg(long, default_value_t = 2.0)]
        scale: f32,
        /// Only this page (1-based).
        #[arg(long)]
        page: Option<usize>,
        /// Override template ID (workspace template ID or `plugin:<plugin_id>/<template_id>`).
        #[arg(long)]
        template: Option<String>,
    },
    /// Search problems in the workspace by text, tags, difficulty range, source platform, or group.
    Search {
        /// Free-text query matched against ID, title, tags, sources, statement, and editorial.
        #[arg(value_name = "QUERY")]
        query: Vec<String>,
        /// Require a tag (repeatable; problem must have all specified tags).
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Minimum difficulty, 1 (very easy) to 5 (very hard), inclusive.
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        difficulty_min: Option<u8>,
        /// Maximum difficulty, 1 (very easy) to 5 (very hard), inclusive.
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        difficulty_max: Option<u8>,
        /// Filter by external source platform (e.g. codeforces, atcoder, luogu).
        #[arg(long)]
        platform: Option<String>,
        /// Filter by persistent group name (conflicts with `--ungrouped`).
        #[arg(long, conflicts_with = "ungrouped")]
        group: Option<String>,
        /// Only show ungrouped problems (conflicts with `--group`).
        #[arg(long)]
        ungrouped: bool,
    },
    /// Manage persistent problem groups (list, create, rename, delete, reorder).
    Group {
        #[command(subcommand)]
        action: GroupCommand,
    },
    /// Show detailed metadata, content hashes, pages, and statistics for a problem or contest.
    Show { kind: TargetKind, id: String },
    /// Manage problems (duplicate, batch group/tag/rating updates, delete).
    Problem {
        #[command(subcommand)]
        action: ProblemCommand,
    },
    /// Compose contests, manage metadata overrides, freeze snapshots, unfreeze, and archive.
    Contest {
        #[command(subcommand)]
        action: ContestCommand,
    },
    /// Manage local Polygon problem packages (scaffold, build/verify, stress test).
    Package {
        #[command(subcommand)]
        action: PackageCommand,
    },
    /// Import problems or contests from external or native archives (`xcpc`, `polygon`, or `<plugin>:<importer>`).
    Import {
        /// Importer target: `xcpc`, `polygon`, or `<plugin>:<importer>`.
        target: String,
        /// Input archive or file path(s).
        #[arg(value_name = "FILE", required = true)]
        files: Vec<PathBuf>,
        /// Override target problem slug or contest ID (for `xcpc` / `polygon`).
        #[arg(long)]
        id: Option<String>,
        /// Assign imported problem(s) to this persistent group (for `xcpc` / `polygon`).
        #[arg(long)]
        group: Option<String>,
        /// Disable automatic grouping by contest name for contest imports (`xcpc` / `polygon`).
        #[arg(long)]
        no_auto_group: bool,
    },
    /// Export problem(s) or contest(s) to XCPC native packages (`xcpc`), OJ packages (`domjudge`, `hydro`), or a plugin exporter (`<plugin>:<exporter>`).
    Export {
        /// Target format: `xcpc`, `domjudge`, `hydro`, or `<plugin>:<exporter>`.
        format: String,
        /// Export a single `problem`, an entire `contest`, or a batch of `problems`.
        kind: ExportKind,
        /// Problem ID, contest ID, or one or more problem IDs (when kind is `problems`).
        #[arg(value_name = "ID", required = true)]
        ids: Vec<String>,
        /// Output `.zip` path (for single problem or XCPC contest) or directory (for OJ contest / problems / plugin exporter). Defaults under `build/`.
        #[arg(long = "output", alias = "out", short = 'o')]
        out: Option<PathBuf>,
        /// Bypass strict verification check (built testdata is still required; for `domjudge`/`hydro`).
        #[arg(long)]
        force: bool,
        /// Compile statement PDF and pass `pdf_base64` to plugin exporter (`<plugin>:<exporter>`).
        #[arg(long)]
        with_pdf: bool,
    },
    /// Inspect built-in and custom Typst templates and their declarative schemas.
    Template {
        #[command(subcommand)]
        action: TemplateCommand,
    },
    /// Manage plugins (list, install, enable/disable, export, init, test, repo).
    Plugin {
        #[command(subcommand)]
        action: PluginCommand,
    },
    /// List and run headless offline tools provided by enabled plugins.
    Tool {
        #[command(subcommand)]
        action: ToolCommand,
    },
    /// Sync OJ accounts, submissions, and contests via enabled oj_source plugins, or manage handles.
    Sync {
        #[command(subcommand)]
        action: Option<SyncCommand>,
        /// Sync only this platform ID (e.g. codeforces, atcoder).
        #[arg(long)]
        platform: Option<String>,
        /// Ignore stored incremental cursor and run a full sync.
        #[arg(long)]
        full: bool,
    },
    /// Manage algorithm snippets (list, show, new, delete, verify).
    Snippet {
        #[command(subcommand)]
        action: trd_cli::SnippetCommand,
    },
    /// Bundle a local C++ file or workspace snippet into a single self-contained file.
    Bundle {
        /// Local C++ source file to expand (mutually exclusive with `--snippet`).
        file: Option<PathBuf>,
        /// Expand a workspace snippet slug and all its transitive dependencies.
        #[arg(long)]
        snippet: Option<String>,
        /// Additional `#include "..."` search directory (repeatable).
        #[arg(short = 'I', long = "include-dir", value_name = "DIR")]
        include_dirs: Vec<PathBuf>,
        /// Copy bundled C++ source to the system clipboard.
        #[arg(long)]
        copy: bool,
        /// Write bundled C++ source to this file path.
        #[arg(short = 'o', long = "output", alias = "out")]
        out: Option<PathBuf>,
        /// Strip comments and collapse blank lines for compact contest submission.
        #[arg(long)]
        compact: bool,
    },
    /// Manage Living TRDs (list, show, compose, freeze, unfreeze, check, build, render).
    Trd {
        #[command(subcommand)]
        action: trd_cli::TrdCommand,
    },
    /// Manage personal training status logs and derived status.
    Training {
        #[command(subcommand)]
        action: TrainingCommand,
    },
    /// Read the workspace's notes (`notes/*.md`).
    Notes {
        #[command(subcommand)]
        action: NotesCommand,
    },
    /// Manage Info Hub sources, dynamic feeds, navigation links, and OPML.
    Info {
        #[command(subcommand)]
        action: info_cli::InfoCommand,
    },
    /// Diagnose competitor C++ environment, manage PCH cache, and configure external editors.
    Env {
        #[command(subcommand)]
        action: env_cli::EnvCommand,
    },
    /// Compile and run a standalone C++ solution against samples (works outside a workspace).
    Run(practice_cli::RunArgs),
    /// Run 3-file C++ stress testing (`sol.cpp`, `brute.cpp`, `gen.cpp`) and capture counterexamples.
    Stress(practice_cli::StressArgs),
    /// Manage personal practice problem directories (`open`, `new`, `list`, `listen`).
    Practice {
        #[command(subcommand)]
        action: practice_cli::PracticeCommand,
    },
    /// List the workspace's problems and contests.
    List,
    /// List the font families the engine sees.
    Fonts,
    /// Serve MCP on stdin and stdout.
    Mcp,
}

#[derive(Subcommand)]
enum NotesCommand {
    /// List notes, newest first.
    List {
        /// Only notes carrying this tag (without `#`).
        #[arg(long)]
        tag: Option<String>,
        /// Only notes linking this object: `<kind>:<target>` (e.g. `problems:board:<contest>/F`),
        /// `contest:<board_contest_id>` for a whole VP round, or a bare target.
        #[arg(long)]
        link: Option<String>,
    },
    /// Show one note.
    Show {
        /// Note id (its file stem under `notes/`).
        id: String,
    },
}

#[derive(Subcommand)]
enum GroupCommand {
    /// List persistent problem groups and ungrouped count.
    List,
    /// Create a new declared group in `workspace.toml`.
    Create {
        /// Group name (1..=64 chars, no control characters).
        name: String,
    },
    /// Rename a group in `workspace.toml` and all member problems.
    Rename {
        /// Existing group name.
        old_name: String,
        /// New group name.
        new_name: String,
    },
    /// Delete a group (moves member problems to ungrouped without deleting problems).
    Delete {
        /// Group name to delete.
        name: String,
    },
    /// Reorder declared groups in `workspace.toml` (must be a strict permutation).
    Reorder {
        /// Complete ordered list of declared group names.
        #[arg(value_name = "GROUP")]
        order: Vec<String>,
    },
}

#[derive(Subcommand)]
enum ProblemCommand {
    /// Duplicate an existing problem directory (`problems/<source_id>/`) into `problems/<new_id>/`.
    Duplicate {
        /// Source problem ID.
        source_id: String,
        /// New problem ID (slug under problems/).
        new_id: String,
        /// Optional new title (defaults to source problem's title).
        #[arg(long)]
        title: Option<String>,
    },
    /// Batch-assign problems to a persistent group, or clear their group with `--clear`.
    Group {
        /// Clear the group assignment from the specified problems.
        #[arg(long)]
        clear: bool,
        /// Group name followed by problem IDs (or only problem IDs when `--clear` is set).
        #[arg(value_name = "ARGS", required = true)]
        args: Vec<String>,
    },
    /// Batch-add and/or remove tags across one or more problems.
    Tag {
        /// Tag(s) to add (repeatable or comma-separated).
        #[arg(long = "add", value_name = "TAG", value_delimiter = ',')]
        add: Vec<String>,
        /// Tag(s) to remove (repeatable or comma-separated).
        #[arg(long = "remove", value_name = "TAG", value_delimiter = ',')]
        remove: Vec<String>,
        /// Problem IDs.
        #[arg(value_name = "ID", required = true)]
        ids: Vec<String>,
    },
    /// Batch-set the difficulty (1 very easy .. 5 very hard) across problems, or clear it with `--clear`.
    Difficulty {
        /// Clear the difficulty from the specified problems.
        #[arg(long)]
        clear: bool,
        /// Difficulty level followed by problem IDs (or only problem IDs when `--clear` is set).
        #[arg(value_name = "ARGS", required = true)]
        args: Vec<String>,
    },
    /// Batch-delete one or more problems (skips problems referenced by unfrozen contests).
    Delete {
        /// Problem IDs to delete.
        #[arg(value_name = "ID", required = true)]
        ids: Vec<String>,
        /// Skip interactive confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Create a problem from an external OJ URL (deduplicating by `[[source]]`).
    FromUrl {
        /// External OJ problem URL (e.g. Codeforces or AtCoder problem URL).
        url: String,
        /// Override target problem ID (defaults to suggested slug such as `cf-1999a`).
        #[arg(long)]
        id: Option<String>,
        /// Override problem title (defaults to resolved title or `<platform> <problem_key>`).
        #[arg(long)]
        title: Option<String>,
    },
}

#[derive(Subcommand)]
enum PackageCommand {
    /// Inspect a local Polygon package (read-only: files, subtasks, freshness, latest report).
    Inspect {
        /// Problem ID (slug under problems/).
        id: String,
    },
    /// Scaffold a local Polygon package (validator, generator, std, validator self-tests) without overwriting existing files.
    Init {
        /// Problem ID (slug under problems/).
        id: String,
        /// Generate functional grader scaffold (`grader/grader.cpp`, `grader/<slug_ident>.h`, functional `std.cpp` and `wa.cpp`).
        #[arg(long)]
        grader: bool,
        /// Also generate `grader/sample_grader.cpp` (requires `--grader`).
        #[arg(long)]
        sample_grader: bool,
        /// Generate interactive problem scaffold (`interactor.cpp` and interactive `std.cpp`).
        #[arg(long)]
        interactive: bool,
        /// Multi-run communication pass count (`>= 2` writes `[package].runs = N`).
        #[arg(long)]
        runs: Option<u32>,
        /// Generate OI `[[subtask]]` scaffold in `problem.toml`.
        #[arg(long)]
        subtasks: bool,
    },
    /// Compile, generate tests, validate, and run solutions against the checker.
    Build {
        /// One or more problem IDs (slugs under problems/).
        #[arg(value_name = "ID", required = true)]
        ids: Vec<String>,
        /// Run full strict acceptance verification (all tests × all solutions, all hard gates).
        #[arg(long, conflicts_with = "sanitize")]
        strict: bool,
        /// Run isolated ASan/UBSan undefined-behavior check across generators, validator, checker, interactor, and expected-AC solutions.
        #[arg(long, conflicts_with = "strict")]
        sanitize: bool,
        /// Subset of tests to run (1-based index, name, or tag; comma-separated or repeatable; debug/sanitize mode).
        #[arg(long, value_delimiter = ',')]
        tests: Vec<String>,
        /// Subset of solution names to run (comma-separated or repeatable; debug/sanitize mode).
        #[arg(long, value_delimiter = ',')]
        solutions: Vec<String>,
        /// Parallel worker count (overrides both tool and solution concurrency).
        #[arg(long, short = 'j')]
        jobs: Option<usize>,
        /// Check under this contest's overridden time and memory limits.
        #[arg(long, value_name = "CONTEST", conflicts_with = "sanitize")]
        contest: Option<String>,
    },
    /// Run bounded differential stress testing against `std` and save the first counterexample to `tests/stress-<n>.in`.
    Stress {
        /// Problem ID (slug under problems/).
        id: String,
        /// Generator name under `generators/<name>.cpp`.
        #[arg(long = "gen")]
        generator: String,
        /// Generator arguments template (`{i}` or `{seed}` replaced by iteration number).
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        args: String,
        /// Target solution names to compare against `std` (comma-separated or repeatable; defaults to all non-main solutions).
        #[arg(long, value_delimiter = ',')]
        solutions: Vec<String>,
        /// Maximum number of iterations.
        #[arg(long, default_value_t = 100)]
        max_iter: u32,
        /// Time budget in seconds.
        #[arg(long, default_value_t = 30)]
        timeout: u64,
    },
    /// Evaluate one or more external `.cpp` files against a problem's built test data without modifying the workspace.
    VerifyExternal {
        /// Problem ID (slug under problems/).
        id: String,
        /// External `.cpp` solution file(s) to evaluate.
        #[arg(value_name = "FILE", required = true)]
        files: Vec<PathBuf>,
        /// Automatically build test data in debug mode if not yet built.
        #[arg(long)]
        auto_build: bool,
        /// Parallel worker count (used when `--auto-build` triggers a build).
        #[arg(long, short = 'j')]
        jobs: Option<usize>,
        /// Also export a Markdown report to this file path.
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
    /// Atomically adopt an external `.cpp` solution into `problems/<id>/solutions/` and register it in `problem.toml`.
    Adopt {
        /// Problem ID (slug under problems/).
        id: String,
        /// External `.cpp` file to adopt.
        file: PathBuf,
        /// Target solution name under `solutions/<name>.cpp` (defaults to file stem).
        #[arg(long)]
        name: Option<String>,
        /// Expected verdict(s) (comma-separated or repeatable, e.g. `AC` or `WA,TLE`; defaults to `AC`).
        #[arg(long, value_delimiter = ',')]
        expect: Vec<String>,
        /// Optional test tag filter(s) (comma-separated or repeatable).
        #[arg(long = "tag", value_delimiter = ',')]
        tags: Vec<String>,
        /// Mark the adopted solution as `main = true`.
        #[arg(long)]
        main: bool,
    },
}

#[derive(Clone, Copy)]
enum ExportFormat {
    Domjudge,
    Hydro,
}

impl ExportFormat {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "domjudge" | "dj" => Some(ExportFormat::Domjudge),
            "hydro" | "hydrooj" => Some(ExportFormat::Hydro),
            _ => None,
        }
    }

    fn into_oj_format(self) -> xcpc_packages::OjFormat {
        match self {
            ExportFormat::Domjudge => xcpc_packages::OjFormat::Domjudge,
            ExportFormat::Hydro => xcpc_packages::OjFormat::Hydro,
        }
    }
}

#[derive(Subcommand)]
enum ToolCommand {
    /// List all enabled tool plugins, their tools, and input schemas.
    List,
    /// Run a headless tool (`<plugin>:<tool>`) in the plugin QuickJS sandbox.
    Run {
        /// Tool reference in `<plugin>:<tool>` format.
        target: String,
        /// Input parameter (`key=value`; repeatable; numbers/booleans parsed as JSON).
        #[arg(long = "input", value_name = "KEY=VALUE")]
        inputs: Vec<String>,
        /// Input parameters as a JSON object (merged before `--input`).
        #[arg(long = "input-json", value_name = "JSON")]
        input_json: Option<String>,
    },
}

#[derive(Subcommand)]
enum TemplateCommand {
    /// List workspace templates (`templates/*.typ`) and available preset seeds.
    List,
    /// Show the parsed declarative `#let schema` of one workspace template.
    Schema {
        /// Template ID under `templates/<name>.typ`.
        name: String,
    },
    /// Install a bundled preset seed (`olymp-classic`, `cnoi-classic`, `minimal`) into `templates/`.
    Add {
        /// Preset seed ID (`olymp-classic`, `cnoi-classic`, or `minimal`).
        preset: String,
        /// Target template ID under `templates/<name>.typ` (defaults to preset ID).
        name: Option<String>,
    },
    /// Fork an existing workspace template into `templates/<new_name>.typ`.
    Fork {
        /// Source workspace template ID.
        source: String,
        /// New template ID (slug under templates/).
        new_name: String,
    },
    /// Copy a mounted plugin template (`plugin:<plugin_id>/<template_id>` or `<plugin_id>/<template_id>`) into `templates/`.
    Eject {
        /// Plugin template reference (`plugin:<plugin_id>/<template_id>` or `<plugin_id>/<template_id>`).
        target: String,
        /// Optional target template ID under `templates/<name>.typ`.
        name: Option<String>,
    },
}

#[derive(Subcommand)]
enum PluginCommand {
    /// List all built-in and locally installed plugins.
    List,
    /// Install a plugin from a local directory, `.zip` archive, or subscribed repository plugin ID.
    Install {
        /// Path to a plugin directory / `.zip` archive, or a plugin ID from subscribed repositories.
        target: String,
    },
    /// Uninstall a locally installed plugin (or unlink a dev-linked plugin / revert a built-in override).
    Uninstall {
        /// Plugin ID to uninstall.
        id: String,
    },
    /// Enable a plugin by ID.
    Enable {
        /// Plugin ID.
        id: String,
    },
    /// Disable a plugin by ID.
    Disable {
        /// Plugin ID.
        id: String,
    },
    /// Trust an installed plugin that declares sensitive permissions (network, credentials, or workspace read).
    Trust {
        /// Plugin ID.
        id: String,
    },
    /// Export a built-in plugin to `<dataDir>/plugins/<id>/` for local customization.
    Export {
        /// Built-in plugin ID.
        id: String,
    },
    /// Scaffold a new plugin directory (plain JS by default, or Vite + TypeScript/JSX with `--vite`).
    Init {
        /// Target directory to scaffold into.
        dir: PathBuf,
        /// Plugin template kind (`tool`, `oj`, `template`, `training-pack`, `info-source`, or `knowledge-pack`).
        #[arg(long, default_value = "tool")]
        kind: PluginScaffoldKind,
        /// Generate a Vite + TypeScript/JSX project using `@xcpc-workstation/plugin-sdk`.
        #[arg(long)]
        vite: bool,
    },
    /// Link a local development plugin directory into `<dataDir>/plugins/<id>` for live hot reload.
    Link {
        /// Path to the local plugin directory containing `manifest.toml`.
        dir: PathBuf,
    },
    /// Unlink a registered development plugin without deleting its source directory.
    Unlink {
        /// Plugin ID to unlink.
        id: String,
    },
    /// Validate a plugin directory (manifest, sandbox paths, QuickJS dry-run exports, and optional `ui.js`).
    Check {
        /// Path to the plugin directory (e.g. `dist/`).
        dir: PathBuf,
    },
    /// Check and pack a plugin directory into a clean distributable `.zip` with SHA-256 checksum.
    Pack {
        /// Path to the plugin directory (e.g. `dist/`).
        dir: PathBuf,
        /// Optional output `.zip` path (defaults to `<parent>/<id>-<version>.zip`).
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
    },
    /// Run a local plugin directory directly without installing it.
    Test {
        /// Path to the local plugin directory.
        dir: PathBuf,
        /// Exported function name to invoke (defaults to `verify` for OJ plugins or `runTool` for tools).
        action: Option<String>,
        /// JSON arguments passed to the exported function (array of args, or single JSON value).
        #[arg(long)]
        args: Option<String>,
    },
    /// Manage decentralized plugin repository (`index.json`) subscriptions.
    Repo {
        #[command(subcommand)]
        action: PluginRepoCommand,
    },
    /// Install missing plugin repositories and extensions declared in `<workspace>/.xcpc/profile.toml`.
    SyncWorkspace {
        /// Explicitly trust installed plugins that declare executable permissions.
        #[arg(long)]
        trust: bool,
    },
}

#[derive(Subcommand)]
enum PluginRepoCommand {
    /// List configured plugin repository URLs.
    List,
    /// List or search plugins available in subscribed repositories.
    Catalog {
        /// Optional search query matching plugin ID, name, or description.
        query: Option<String>,
    },
    /// Add or update a plugin repository URL.
    Add {
        /// Repository `index.json` URL.
        url: String,
        /// Optional display name for the repository.
        #[arg(long)]
        name: Option<String>,
    },
    /// Remove a plugin repository URL.
    Remove {
        /// Repository URL to remove.
        url: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum PluginScaffoldKind {
    Oj,
    Tool,
    Template,
    TrainingPack,
    InfoSource,
    KnowledgePack,
}

impl PluginScaffoldKind {
    fn as_str(self) -> &'static str {
        match self {
            PluginScaffoldKind::Oj => "oj",
            PluginScaffoldKind::Tool => "tool",
            PluginScaffoldKind::Template => "template",
            PluginScaffoldKind::TrainingPack => "training-pack",
            PluginScaffoldKind::InfoSource => "info-source",
            PluginScaffoldKind::KnowledgePack => "knowledge-pack",
        }
    }

    fn into_scaffold_kind(self) -> xcpc_plugin::ScaffoldKind {
        match self {
            PluginScaffoldKind::Oj => xcpc_plugin::ScaffoldKind::Oj,
            PluginScaffoldKind::Tool => xcpc_plugin::ScaffoldKind::Tool,
            PluginScaffoldKind::Template => xcpc_plugin::ScaffoldKind::Template,
            PluginScaffoldKind::TrainingPack => xcpc_plugin::ScaffoldKind::TrainingPack,
            PluginScaffoldKind::InfoSource => xcpc_plugin::ScaffoldKind::InfoSource,
            PluginScaffoldKind::KnowledgePack => xcpc_plugin::ScaffoldKind::KnowledgePack,
        }
    }
}

#[derive(Subcommand)]
enum SyncCommand {
    /// Get, set, or clear the configured handle for an OJ platform.
    Handle {
        /// Platform ID (e.g. codeforces, atcoder).
        platform: String,
        /// Handle to set (omit to show current handle).
        #[arg(conflicts_with = "clear")]
        handle: Option<String>,
        /// Clear the configured handle for this platform.
        #[arg(long)]
        clear: bool,
    },
}

#[derive(Subcommand)]
enum TrainingCommand {
    /// Record a manual training status change for a problem and show its derived status.
    Status {
        /// Problem ID (slug under problems/), or `board:<board_contest_id>/<label>` for a VP problem.
        problem_id: String,
        /// Status to record (`todo`, `attempted`, `ac`, or `clear`).
        status: TrainingStatusArg,
    },
    /// Show personal training dashboard metrics, streaks, rating curves, difficulty distribution, and tags.
    Dashboard {
        /// Global time window (`30d`, `90d`, `year`, or `all`).
        #[arg(long, default_value = "all")]
        window: TimeWindowArg,
        /// Heatmap calendar year (defaults to current year).
        #[arg(long)]
        year: Option<i32>,
        /// Minimum difficulty (1-5) for the tag distribution.
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        min_difficulty: Option<u8>,
    },
    /// Show aggregated upcoming/running contests from synced OJ platforms.
    Contests {
        /// Filter by platform ID (e.g. codeforces, atcoder).
        #[arg(long)]
        platform: Option<String>,
        /// Include already finished contests.
        #[arg(long)]
        all: bool,
    },
    /// Query synced OJ submissions with optional per-problem deduplication and filters.
    Submissions {
        /// Deduplicate by problem (show latest attempt, total attempts, and solved status).
        #[arg(long)]
        by_problem: bool,
        /// Only show problems not yet solved (typically combined with `--by-problem`).
        #[arg(long)]
        unsolved: bool,
        /// Filter by platform ID (e.g. codeforces, atcoder).
        #[arg(long)]
        platform: Option<String>,
        /// Filter by normalized verdict (e.g. AC, WA, TLE).
        #[arg(long)]
        verdict: Option<String>,
        /// Minimum self-rated difficulty (1-5, inclusive).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        min_difficulty: Option<u8>,
        /// Maximum self-rated difficulty (1-5, inclusive).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        max_difficulty: Option<u8>,
        /// Filter by problem tag (case-insensitive).
        #[arg(long)]
        tag: Option<String>,
        /// Free-text search against problem key, title, and contest ID.
        #[arg(long)]
        search: Option<String>,
        /// Maximum number of rows to return (default 100).
        #[arg(long)]
        limit: Option<usize>,
        /// Number of rows to skip for pagination (default 0).
        #[arg(long)]
        offset: Option<usize>,
    },
    /// Record a manual training log entry (workspace check-in or standalone external/offline record).
    Log {
        /// Existing workspace problem ID (optional; omit for standalone logs).
        #[arg(long = "problem")]
        problem: Option<String>,
        /// Problem title (required for standalone logs unless resolved from URL / problem).
        #[arg(long)]
        title: Option<String>,
        /// Training status to record (`ac`, `attempted`, `todo`, or `clear`).
        #[arg(long, default_value = "ac")]
        status: TrainingStatusArg,
        /// Your difficulty, 1 (very easy) to 5 (very hard).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
        difficulty: Option<u8>,
        /// Comma-separated tags (e.g. `dp,graphs`).
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        /// Platform label (e.g. `codeforces`, `luogu`, `local`).
        #[arg(long)]
        platform: Option<String>,
        /// External problem URL (offline-resolved via enabled plugins when recognized).
        #[arg(long)]
        url: Option<String>,
        /// Timestamp in RFC 3339 format (defaults to current UTC time).
        #[arg(long)]
        at: Option<String>,
        /// Optional short note for this training entry.
        #[arg(long)]
        note: Option<String>,
    },
    /// Show full-history algorithm skill tree, problem sheets, and milestone achievements progression.
    Progression {
        /// Optional skill tree preset ID (e.g. `builtin:xcpc-default` or `plugin:<id>/<tree>`).
        #[arg(long)]
        preset: Option<String>,
    },
    /// Set or clear a manual status override (`auto`, `learning`, or `proficient`) for a skill node.
    #[command(name = "skill-set")]
    SkillSet {
        /// Skill node ID (e.g. `dsu`, `bbst`, `dp-mono`).
        node_id: String,
        /// Manual status override (`auto`, `learning`, or `proficient`).
        status: SkillStatusArg,
    },
    /// Batch-update manual status overrides (`auto`, `learning`, or `proficient`) for a skill domain.
    #[command(name = "domain-set")]
    DomainSet {
        /// Skill domain ID (e.g. `intro`, `basic`, `ds`, `graph`).
        domain_id: String,
        /// Manual status override (`auto`, `learning`, or `proficient`).
        status: SkillStatusArg,
    },
    /// Manage built-in, plugin, and workspace training problem sheets.
    Sheets {
        #[command(subcommand)]
        action: TrainingSheetsCommand,
    },
    /// Set your own difficulty (1 very easy .. 5 very hard) for training problems, or clear it with
    /// `--clear`. Keys look like `codeforces:1999A` or `board:<contest>/<label>`.
    Difficulty {
        /// Clear the difficulty from the specified keys.
        #[arg(long)]
        clear: bool,
        /// Difficulty level followed by keys (or only keys when `--clear` is set).
        #[arg(value_name = "ARGS", required = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
enum TrainingSheetsCommand {
    /// List all active problem sheets (built-in, plugin, and workspace) with progress summary.
    List,
    /// Show detailed sections, problem AC statuses, and attribution for one problem sheet.
    Show {
        /// Problem sheet ID (e.g. `builtin:sfoi-luogu`).
        sheet_id: String,
    },
    /// Create a new editable workspace problem sheet under `training/sheets/<id>.toml`.
    Create {
        /// Sheet ID (`^[a-z0-9][a-z0-9:_-]{0,63}$`).
        id: String,
        /// Primary display name (Chinese or default).
        #[arg(long)]
        name: String,
        /// Optional English display name.
        #[arg(long)]
        name_en: Option<String>,
        /// Optional short description.
        #[arg(long)]
        description: Option<String>,
    },
    /// Append a problem item to a section of a workspace problem sheet.
    #[command(name = "add-item")]
    AddItem {
        /// Workspace problem sheet ID.
        sheet_id: String,
        /// Section ID within the sheet.
        section_id: String,
        /// External OJ platform ID (e.g. `luogu`, `codeforces`, `atcoder`).
        #[arg(long)]
        platform: Option<String>,
        /// External OJ problem key (e.g. `P1020`, `1984D`).
        #[arg(long)]
        problem_key: Option<String>,
        /// Workspace library problem slug under `problems/`.
        #[arg(long)]
        problem_id: Option<String>,
        /// Optional display title override.
        #[arg(long)]
        title: Option<String>,
        /// Optional `http://` or `https://` problem URL.
        #[arg(long)]
        url: Option<String>,
        /// Mark this item as optional instead of required.
        #[arg(long)]
        optional: bool,
        /// Optional short study note.
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum SkillStatusArg {
    Auto,
    Learning,
    Proficient,
}

impl SkillStatusArg {
    fn into_manual_status(self) -> xcpc_domain::SkillManualStatus {
        match self {
            SkillStatusArg::Auto => xcpc_domain::SkillManualStatus::Auto,
            SkillStatusArg::Learning => xcpc_domain::SkillManualStatus::Learning,
            SkillStatusArg::Proficient => xcpc_domain::SkillManualStatus::Proficient,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum TimeWindowArg {
    #[value(name = "30d")]
    Days30,
    #[value(name = "90d")]
    Days90,
    #[value(name = "year")]
    Year,
    #[value(name = "all")]
    All,
}

impl TimeWindowArg {
    fn into_time_window(self) -> xcpc_sync::TimeWindow {
        match self {
            TimeWindowArg::Days30 => xcpc_sync::TimeWindow::Days30,
            TimeWindowArg::Days90 => xcpc_sync::TimeWindow::Days90,
            TimeWindowArg::Year => xcpc_sync::TimeWindow::Year,
            TimeWindowArg::All => xcpc_sync::TimeWindow::All,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum TrainingStatusArg {
    Todo,
    Attempted,
    Ac,
    Clear,
}

impl TrainingStatusArg {
    fn into_log_status(self) -> TrainingLogStatus {
        match self {
            TrainingStatusArg::Todo => TrainingLogStatus::Todo,
            TrainingStatusArg::Attempted => TrainingLogStatus::Attempted,
            TrainingStatusArg::Ac => TrainingLogStatus::Ac,
            TrainingStatusArg::Clear => TrainingLogStatus::Clear,
        }
    }
}

#[derive(Subcommand)]
enum ContestCommand {
    /// Create or update a contest's ordered problem list (labels A..Z) and metadata.
    Compose {
        /// Contest ID (slug under contests/).
        id: String,
        /// Ordered list of problem IDs (max 26).
        #[arg(value_name = "PROBLEM_ID")]
        problems: Vec<String>,
        /// Contest name.
        #[arg(long)]
        name: Option<String>,
        /// Contest location.
        #[arg(long)]
        location: Option<String>,
        /// Contest date.
        #[arg(long)]
        date: Option<String>,
        /// Cover author line.
        #[arg(long)]
        author: Option<String>,
        /// Contest language.
        #[arg(long)]
        language: Option<Lang>,
        /// Template ID (e.g. olymp-classic, cnoi-classic, or custom templates/<name>.typ).
        #[arg(long)]
        template: Option<String>,
        /// Show cover page (`true` or `false`).
        #[arg(long)]
        cover: Option<bool>,
        /// Start every problem on an odd page (`true` or `false`).
        #[arg(long)]
        blank_pages: Option<bool>,
        /// Show the limits table by default (`true` or `false`).
        #[arg(long)]
        show_metadata: Option<bool>,
    },
    /// Set or clear metadata overrides for one problem inside a contest.
    Override {
        /// Contest ID.
        contest: String,
        /// Problem label (e.g. A, B, C).
        label: String,
        /// Override problem title.
        #[arg(long, conflicts_with = "clear_title")]
        title: Option<String>,
        /// Clear the title override.
        #[arg(long)]
        clear_title: bool,
        /// Override time limit (e.g. "2s").
        #[arg(long, conflicts_with = "clear_time")]
        time: Option<String>,
        /// Clear the time limit override.
        #[arg(long)]
        clear_time: bool,
        /// Override memory limit (e.g. "512MB").
        #[arg(long, conflicts_with = "clear_memory")]
        memory: Option<String>,
        /// Clear the memory limit override.
        #[arg(long)]
        clear_memory: bool,
        /// Override input filename (empty string for standard input).
        #[arg(long, conflicts_with = "clear_input")]
        input: Option<String>,
        /// Clear the input filename override.
        #[arg(long)]
        clear_input: bool,
        /// Override output filename (empty string for standard output).
        #[arg(long, conflicts_with = "clear_output")]
        output: Option<String>,
        /// Clear the output filename override.
        #[arg(long)]
        clear_output: bool,
        /// Override whether to show the limits table (`true` or `false`).
        #[arg(long, conflicts_with = "clear_show_metadata")]
        show_metadata: Option<bool>,
        /// Clear the show-metadata override.
        #[arg(long)]
        clear_show_metadata: bool,
    },
    /// Validate, export snapshot PDFs, and freeze a contest into a read-only archive.
    Freeze {
        /// Contest ID.
        id: String,
        /// Quality gate stage (`ready` or `release`; defaults to `ready`).
        #[arg(long, value_enum, conflicts_with = "strict")]
        stage: Option<FreezeStage>,
        /// Alias for `--stage release` (blocks freezing on readiness audit failures).
        #[arg(long)]
        strict: bool,
    },
    /// List differences between snapshot and library, then unfreeze a contest.
    Unfreeze {
        /// Contest ID.
        id: String,
        /// Skip interactive contest ID confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Archive a contest (marks it read-only and moves it to the archived section).
    Archive {
        /// Contest ID.
        id: String,
    },
    /// Unarchive a contest, restoring its previous editable/frozen state.
    Unarchive {
        /// Contest ID.
        id: String,
    },
    /// Run a read-only contest readiness audit across all problems in the contest.
    Audit {
        /// Contest ID.
        id: String,
        /// Also export a Markdown audit report to this file path.
        #[arg(long)]
        markdown: Option<PathBuf>,
        /// CI failure policy threshold (`none`, `error`, `warning`); overrides contest and workspace `[audit]` config.
        #[arg(long, value_enum, conflicts_with = "strict")]
        fail_on: Option<AuditFailOnArg>,
        /// Alias for `--fail-on warning` (fail on any error or warning).
        #[arg(long, conflicts_with = "fail_on")]
        strict: bool,
    },
    /// Evaluate a directory of external tester submissions (single-level or `<dir>/<tester>/<prob>.cpp`) against a contest without modifying the workspace.
    VerifyExternal {
        /// Contest ID.
        id: String,
        /// External submissions directory (single-level or 2-level multi-tester layout).
        path: PathBuf,
        /// Automatically build missing test data in debug mode before evaluating.
        #[arg(long)]
        auto_build: bool,
        /// Parallel worker count (used when `--auto-build` triggers a build).
        #[arg(long, short = 'j')]
        jobs: Option<usize>,
        /// Also export a Markdown report to this file path.
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum AuditFailOnArg {
    None,
    Error,
    Warning,
}

impl From<AuditFailOnArg> for xcpc_domain::AuditFailOn {
    fn from(arg: AuditFailOnArg) -> Self {
        match arg {
            AuditFailOnArg::None => Self::None,
            AuditFailOnArg::Error => Self::Error,
            AuditFailOnArg::Warning => Self::Warning,
        }
    }
}

#[derive(Args)]
struct What {
    kind: TargetKind,
    id: String,
    /// The editorial book instead of the statements.
    #[arg(long)]
    editorial: bool,
    /// The language to set a single problem in (a contest has its own).
    #[arg(long)]
    language: Option<Lang>,
}

#[derive(Clone, Copy, ValueEnum)]
enum TargetKind {
    Problem,
    Contest,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliCheckStage {
    Draft,
    Ready,
    Release,
}

impl CliCheckStage {
    fn into_stage(self) -> xcpc_domain::CheckStage {
        match self {
            CliCheckStage::Draft => xcpc_domain::CheckStage::Draft,
            CliCheckStage::Ready => xcpc_domain::CheckStage::Ready,
            CliCheckStage::Release => xcpc_domain::CheckStage::Release,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum FreezeStage {
    Ready,
    Release,
}

impl FreezeStage {
    fn into_stage(self) -> xcpc_domain::CheckStage {
        match self {
            FreezeStage::Ready => xcpc_domain::CheckStage::Ready,
            FreezeStage::Release => xcpc_domain::CheckStage::Release,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum BuildKind {
    Problem,
    Contest,
    Problems,
}

#[derive(Clone, Copy, ValueEnum)]
enum ExportKind {
    Problem,
    Contest,
    Problems,
}

#[derive(Clone, Copy, ValueEnum)]
enum Lang {
    #[value(alias = "zh")]
    Chinese,
    #[value(alias = "en")]
    English,
}

impl Lang {
    fn into_language(self) -> Language {
        match self {
            Lang::Chinese => Language::Chinese,
            Lang::English => Language::English,
        }
    }
}

impl What {
    fn target(&self) -> Target {
        match self.kind {
            TargetKind::Problem => Target::Problem(self.id.clone()),
            TargetKind::Contest => Target::Contest(self.id.clone()),
        }
    }

    fn kind(&self) -> Kind {
        if self.editorial {
            Kind::Editorial
        } else {
            Kind::Statements
        }
    }

    fn language(&self) -> Option<Language> {
        self.language.map(Lang::into_language)
    }
}

/// An error with a machine-readable code, exit code, and optional Chinese human message.
#[derive(Debug)]
struct Fatal {
    code: &'static str,
    message: String,
    human: Option<String>,
    exit_code: u8,
}

impl From<xcpc_storage::Error> for Fatal {
    fn from(e: xcpc_storage::Error) -> Self {
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: Some(e.human_message()),
            exit_code: 2,
        }
    }
}

impl From<xcpc_judge::JudgeError> for Fatal {
    fn from(e: xcpc_judge::JudgeError) -> Self {
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: Some(e.human_message()),
            exit_code: 2,
        }
    }
}

impl From<xcpc_packages::PackageError> for Fatal {
    fn from(e: xcpc_packages::PackageError) -> Self {
        let exit_code = match &e {
            xcpc_packages::PackageError::Storage(_) | xcpc_packages::PackageError::Io { .. } => 2,
            _ => 1,
        };
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: Some(e.human_message()),
            exit_code,
        }
    }
}

impl From<xcpc_plugin::PluginError> for Fatal {
    fn from(e: xcpc_plugin::PluginError) -> Self {
        Fatal {
            code: e.code(),
            message: e.to_string(),
            human: None,
            exit_code: 2,
        }
    }
}

impl From<xcpc_sync::SyncError> for Fatal {
    fn from(e: xcpc_sync::SyncError) -> Self {
        match e {
            xcpc_sync::SyncError::Plugin(p) => p.into(),
            xcpc_sync::SyncError::Storage(s) => s.into(),
            xcpc_sync::SyncError::PlatformNotFound(msg) => Fatal {
                code: "platform_not_found",
                message: format!("platform not found or disabled: {msg}"),
                human: Some(format!("找不到或未启用平台「{msg}」。")),
                exit_code: 2,
            },
            xcpc_sync::SyncError::InvalidDataDir(msg) => Fatal {
                code: "invalid_data_dir",
                message: format!("invalid data directory: {msg}"),
                human: Some(format!("无法定位全局数据目录：{msg}")),
                exit_code: 2,
            },
            xcpc_sync::SyncError::InvalidInput(msg) => Fatal {
                code: "invalid_input",
                message: msg,
                human: None,
                exit_code: 2,
            },
            xcpc_sync::SyncError::Io(err) => Fatal {
                code: "io",
                message: err.to_string(),
                human: None,
                exit_code: 2,
            },
            xcpc_sync::SyncError::Json(err) => Fatal {
                code: "json",
                message: err.to_string(),
                human: None,
                exit_code: 2,
            },
            xcpc_sync::SyncError::Sqlite(err) => Fatal {
                code: "sqlite",
                message: err.to_string(),
                human: None,
                exit_code: 2,
            },
            xcpc_sync::SyncError::ProgressionValidation(err) => Fatal {
                code: "invalid_progression",
                message: err.to_string(),
                human: None,
                exit_code: 2,
            },
            xcpc_sync::SyncError::ConfigFile(issue) => Fatal {
                code: "invalid_config",
                human: Some(match issue.line {
                    Some(line) => format!(
                        "配置文件 {} 第 {line} 行有误：{}",
                        issue.file, issue.message
                    ),
                    None => format!("配置文件 {} 有误：{}", issue.file, issue.message),
                }),
                message: issue.to_string(),
                exit_code: 2,
            },
        }
    }
}

impl From<anyhow::Error> for Fatal {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<xcpc_storage::Error>() {
            Ok(e) => e.into(),
            Err(e) => Fatal {
                code: "failed",
                message: format!("{e:#}"),
                human: None,
                exit_code: 2,
            },
        }
    }
}

#[derive(Serialize)]
struct Output {
    #[serde(flatten)]
    report: Report,
    outputs: Vec<String>,
}

#[derive(Serialize)]
struct FreezeOutput {
    id: String,
    frozen: bool,
    #[serde(flatten)]
    report: Report,
    outputs: Vec<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(code) => code,
        Err(e) => {
            if cli.json {
                println!(
                    "{}",
                    json!({ "ok": false, "error": { "code": e.code, "message": e.message } })
                );
            } else {
                eprintln!("error: {}", e.human.as_deref().unwrap_or(&e.message));
            }
            ExitCode::from(e.exit_code)
        }
    }
}

pub(crate) fn exit_code_for_ok(ok: bool) -> ExitCode {
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

pub(crate) fn emit_json_outcome(ok: bool, mut payload: serde_json::Value) -> ExitCode {
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_owned(), json!(ok));
    } else {
        payload = json!({
            "ok": ok,
            "data": payload,
        });
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&payload).expect("serializable")
    );
    exit_code_for_ok(ok)
}

pub(crate) enum ConfirmExpect<'a> {
    Exact(&'a str),
    Yes,
}

pub(crate) fn confirm_or_fail(
    cli: &Cli,
    kind: &str,
    target: &str,
    expect: ConfirmExpect<'_>,
) -> Result<(), Fatal> {
    if cli.json || !std::io::stdin().is_terminal() {
        return Err(Fatal {
            code: "unconfirmed",
            message: format!(
                "pass `--yes` to confirm {kind} `{target}` in non-interactive or `--json` mode"
            ),
            human: Some(format!(
                "非交互或 `--json` 模式下请使用 `--yes` 确认操作 {kind}「{target}」。"
            )),
            exit_code: 2,
        });
    }
    match expect {
        ConfirmExpect::Exact(id) => eprint!("Type `{id}` to confirm: "),
        ConfirmExpect::Yes => {
            eprint!("Delete {kind} ({target})? Type \"yes\" to confirm: ")
        }
    }
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let n = std::io::stdin().read_line(&mut line).map_err(|e| Fatal {
        code: "io",
        message: e.to_string(),
        human: None,
        exit_code: 2,
    })?;
    let matched = n > 0
        && match expect {
            ConfirmExpect::Exact(id) => line.trim() == id,
            ConfirmExpect::Yes => {
                matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
            }
        };
    if !matched {
        return Err(Fatal {
            code: "unconfirmed",
            message: "confirmation did not match".into(),
            human: Some("输入未确认或与目标不匹配，已取消操作。".into()),
            exit_code: 2,
        });
    }
    Ok(())
}

fn external_submissions_ok(submissions: &[xcpc_judge::ExternalSubmissionResult]) -> bool {
    submissions
        .iter()
        .all(|s| s.verdict == xcpc_judge::Verdict::AC && s.compile_error.is_none())
}

fn fonts(cli: &Cli) -> FontOptions {
    let mut fonts = FontOptions::from_env();
    fonts.system |= cli.system_fonts;
    fonts
}

pub(crate) fn open_workspace(cli: &Cli) -> Result<Workspace, Fatal> {
    let ws = match (&cli.workspace, std::env::var_os("XCPC_WORKSPACE")) {
        (Some(dir), _) => Workspace::open(dir, cli.read_only)?,
        (None, Some(dir)) => Workspace::open(dir, cli.read_only)?,
        (None, None) => Workspace::discover(".", cli.read_only)?,
    };
    Ok(ws)
}

pub(crate) fn open_workspace_optional(cli: &Cli) -> Result<Option<Workspace>, Fatal> {
    match (&cli.workspace, std::env::var_os("XCPC_WORKSPACE")) {
        (Some(dir), _) => Ok(Some(Workspace::open(dir, cli.read_only)?)),
        (None, Some(dir)) => Ok(Some(Workspace::open(dir, cli.read_only)?)),
        (None, None) => Ok(Workspace::discover(".", cli.read_only).ok()),
    }
}

fn flag_patch<T>(set: Option<T>, clear: bool) -> Patch<T> {
    if clear {
        Patch::Clear
    } else if let Some(v) = set {
        Patch::Set(v)
    } else {
        Patch::Keep
    }
}

fn dir_has_entries(dir: &std::path::Path) -> Result<bool, Fatal> {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(xcpc_storage::Error::Io {
            path: dir.display().to_string(),
            source: e,
        }
        .into()),
    }
}

fn run(cli: &Cli) -> Result<ExitCode, Fatal> {
    match &cli.command {
        Command::Init { example, lang, dir } => {
            if cli.read_only {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let target_dir = dir.clone().unwrap_or_else(|| PathBuf::from("."));
            if *example && dir_has_entries(&target_dir)? {
                return Err(Fatal {
                    code: "dir_not_empty",
                    message: format!(
                        "target directory {} is not empty; specify an empty directory for --example",
                        target_dir.display()
                    ),
                    human: Some(format!(
                        "目标目录「{}」非空，请指定一个空目录来初始化示例工作区。",
                        target_dir.display()
                    )),
                    exit_code: 2,
                });
            }
            let ws = if *example {
                let language = lang.map(Lang::into_language).unwrap_or(Language::Chinese);
                xcpc_storage::init_example_workspace_with_options(&target_dir, None, language)?
            } else {
                xcpc_storage::init_workspace(&target_dir)?
            };
            let root = ws.root().display().to_string();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "root": root,
                        "example": example,
                    }))
                    .expect("serializable")
                );
            } else if *example {
                println!("initialized example workspace at {root}");
            } else {
                println!("initialized workspace at {root}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Fonts => {
            let families = Engine::new(&fonts(cli), None).font_families();
            if cli.json {
                let list: Vec<_> = families
                    .iter()
                    .map(|(f, n)| json!({ "family": f, "faces": n }))
                    .collect();
                println!("{}", json!({ "ok": true, "fonts": list }));
            } else {
                for (family, faces) in families {
                    println!("{family}\t{faces}");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::List => {
            let ws = open_workspace(cli)?;
            let problems = ws.list_problems()?;
            let contests = views::list_contests(&ws)?;
            if cli.json {
                println!(
                    "{}",
                    json!({ "ok": true, "problems": problems, "contests": contests })
                );
            } else {
                for id in problems {
                    println!("problem\t{id}");
                }
                for c in contests {
                    if c.archived {
                        println!("contest\t{}\t[archived]", c.id);
                    } else {
                        println!("contest\t{}", c.id);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Mcp => {
            let ws = open_workspace(cli)?;
            mcp::serve(ws, fonts(cli)).map_err(Fatal::from)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Build {
            kind,
            ids,
            editorial,
            language,
            title,
            cover,
            template,
            out,
            emit_typst,
            stage,
        } => {
            let ws = open_workspace(cli)?;
            match out {
                Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
                None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
                None => {}
            }
            if let Some(path) = emit_typst {
                reject_if_inside_read_only_workspace(&ws, path)?;
            }
            let doc_kind = if *editorial {
                Kind::Editorial
            } else {
                Kind::Statements
            };
            let doc_lang = language.map(Lang::into_language);
            let check_stage = stage.into_stage();
            let mut engine = engine_with_plugins(&ws, &fonts(cli));
            match kind {
                BuildKind::Problem | BuildKind::Contest => {
                    if ids.len() != 1 {
                        return Err(Fatal {
                            code: "invalid_arguments",
                            message: "expected exactly one ID for `build problem` / `build contest`"
                                .to_owned(),
                            human: Some("`build problem` 或 `build contest` 只能指定一个 ID；批量合并请使用 `build problems`。".to_owned()),
                            exit_code: 2,
                        });
                    }
                    let id = &ids[0];
                    let target = match kind {
                        BuildKind::Problem => Target::Problem(id.clone()),
                        BuildKind::Contest => Target::Contest(id.clone()),
                        BuildKind::Problems => unreachable!(),
                    };
                    let (compiled, doc, report) = publish::check_with_stage_and_template(
                        &ws,
                        &mut engine,
                        &target,
                        doc_kind,
                        doc_lang,
                        None,
                        check_stage,
                        template.as_deref(),
                    )?;
                    if let (Some(path), Some(doc)) = (emit_typst, doc.as_ref()) {
                        write_explicit_file(&ws, path, doc.source.as_bytes())?;
                    }
                    let mut outputs = Vec::new();
                    if let (Some(compiled), true) = (compiled, report.ok) {
                        let pdf = compiled
                            .pdf()
                            .map_err(|e| anyhow::anyhow!("PDF export failed: {}", e[0].message))?;
                        outputs.push(write_output(
                            &ws,
                            out.as_ref(),
                            &publish::default_output(&ws, &target, doc_kind),
                            &pdf,
                        )?);
                    }
                    Ok(finish(cli, Output { report, outputs }))
                }
                BuildKind::Problems => {
                    let opts = publish::MergedBookOptions {
                        title: title.clone(),
                        language: doc_lang,
                        kind: doc_kind,
                        template: template.clone(),
                        cover: *cover,
                    };
                    let unique_ids: Vec<&str> = {
                        let mut seen = std::collections::HashSet::with_capacity(ids.len());
                        ids.iter()
                            .filter_map(|id| seen.insert(id.as_str()).then_some(id.as_str()))
                            .collect()
                    };
                    let default_rel = publish::default_merged_output(unique_ids.len(), &opts);
                    if out.is_none() {
                        ws.check_writable(&default_rel)?;
                    }
                    let push_unique_diag =
                        |existing: &mut Vec<publish::Diagnostic>, diag: publish::Diagnostic| {
                            if !existing.iter().any(|e| {
                                e.severity == diag.severity
                                    && e.code == diag.code
                                    && e.file == diag.file
                                    && e.line == diag.line
                                    && e.column == diag.column
                                    && e.page == diag.page
                                    && e.message == diag.message
                            }) {
                                existing.push(diag);
                            }
                        };
                    let mut check_diagnostics = Vec::new();
                    let mut checks_ok = true;
                    let mut check_compile_ms = 0u64;
                    for id in &unique_ids {
                        let target = Target::Problem((*id).to_owned());
                        let (_, _, check_report) = publish::check_with_stage_and_template(
                            &ws,
                            &mut engine,
                            &target,
                            doc_kind,
                            doc_lang,
                            None,
                            check_stage,
                            template.as_deref(),
                        )?;
                        checks_ok &= check_report.ok;
                        check_compile_ms = check_compile_ms.saturating_add(check_report.compile_ms);
                        for diag in check_report.diagnostics {
                            push_unique_diag(&mut check_diagnostics, diag);
                        }
                    }
                    if !checks_ok {
                        let report = publish::Report {
                            ok: false,
                            stage: check_stage,
                            pages: None,
                            problems: Vec::new(),
                            diagnostics: check_diagnostics,
                            compile_ms: check_compile_ms,
                        };
                        return Ok(finish(
                            cli,
                            Output {
                                report,
                                outputs: Vec::new(),
                            },
                        ));
                    }
                    let doc =
                        publish::document_problems_with_engine(&ws, Some(&engine), ids, &opts)?;
                    if let Some(path) = emit_typst {
                        write_explicit_file(&ws, path, doc.source.as_bytes())?;
                    }
                    engine.reset_files();
                    let (compiled, mut report) = publish::compile(&mut engine, &doc);
                    report.stage = check_stage;
                    for diag in check_diagnostics {
                        push_unique_diag(&mut report.diagnostics, diag);
                    }
                    let mut outputs = Vec::new();
                    if let (Some(compiled), true) = (compiled, report.ok) {
                        let pdf = compiled
                            .pdf()
                            .map_err(|e| anyhow::anyhow!("PDF export failed: {}", e[0].message))?;
                        outputs.push(write_output(&ws, out.as_ref(), &default_rel, &pdf)?);
                    }
                    Ok(finish(cli, Output { report, outputs }))
                }
            }
        }
        Command::Check { what, stage } => {
            let ws = open_workspace(cli)?;
            let target = what.target();
            let mut engine = engine_with_plugins(&ws, &fonts(cli));
            let (_, _, report) = publish::check_with_stage(
                &ws,
                &mut engine,
                &target,
                what.kind(),
                what.language(),
                None,
                stage.into_stage(),
            )?;
            Ok(finish(
                cli,
                Output {
                    report,
                    outputs: Vec::new(),
                },
            ))
        }
        Command::Render {
            what,
            out,
            scale,
            page,
            template,
        } => {
            let ws = open_workspace(cli)?;
            match out {
                Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
                None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
                None => {}
            }
            let target = what.target();
            let mut engine = engine_with_plugins(&ws, &fonts(cli));
            let (compiled, _, report) = publish::check_with_template(
                &ws,
                &mut engine,
                &target,
                what.kind(),
                what.language(),
                None,
                template.as_deref(),
            )?;
            let mut outputs = Vec::new();
            if let Some(compiled) = compiled {
                let pages: Vec<usize> = match page {
                    Some(p) => vec![p.checked_sub(1).context("pages are 1-based")?],
                    None => (0..compiled.page_count()).collect(),
                };
                let dir = match what.kind() {
                    Kind::Statements => format!("build/{}", target.id()),
                    Kind::Editorial => format!("build/{}-editorial", target.id()),
                };
                for index in pages {
                    let png = compiled
                        .render_png(index, *scale)
                        .with_context(|| format!("there is no page {}", index + 1))?;
                    let name = format!("page-{}.png", index + 1);
                    let path = out.as_ref().map(|d| d.join(&name));
                    outputs.push(write_output(
                        &ws,
                        path.as_ref(),
                        &format!("{dir}/{name}"),
                        &png,
                    )?);
                }
            }
            Ok(finish(cli, Output { report, outputs }))
        }
        Command::Search {
            query,
            tags,
            difficulty_min,
            difficulty_max,
            platform,
            group,
            ungrouped,
        } => {
            let ws = open_workspace(cli)?;
            let index = WorkspaceIndex::scan(&ws)?;
            let joined = query.join(" ");
            let text = (!joined.trim().is_empty()).then_some(joined);
            let group_filter = if *ungrouped {
                Some(GroupFilter::Ungrouped)
            } else {
                group.as_ref().map(|g| GroupFilter::Named(g.clone()))
            };
            let q = SearchQuery {
                text,
                tags: tags.clone(),
                difficulty_min: level(*difficulty_min),
                difficulty_max: level(*difficulty_max),
                platform: platform.clone(),
                group: group_filter,
            };
            let problems = index.search_problems(&q);
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "ok": true, "problems": problems }))
                        .expect("serializable")
                );
            } else {
                for p in &problems {
                    let rating = p
                        .difficulty
                        .map_or_else(|| "-".to_owned(), |d| d.level().to_string());
                    let tags_str = if p.tags.is_empty() {
                        "-".to_owned()
                    } else {
                        p.tags.join(",")
                    };
                    let sources_str = if p.sources.is_empty() {
                        "-".to_owned()
                    } else {
                        p.sources
                            .iter()
                            .map(|s| format!("{}:{}", s.platform, s.id))
                            .collect::<Vec<_>>()
                            .join(",")
                    };
                    let mut flags = Vec::new();
                    if p.has_editorial {
                        flags.push("editorial");
                    }
                    if p.has_solutions {
                        flags.push("solutions");
                    }
                    let flags_str = if flags.is_empty() {
                        "-".to_owned()
                    } else {
                        flags.join(",")
                    };
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{}",
                        p.id, p.title, rating, tags_str, sources_str, flags_str
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Show { kind, id } => {
            let ws = open_workspace(cli)?;
            match kind {
                TargetKind::Problem => {
                    let detail = views::problem_detail(&ws, id)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&detail).expect("serializable")
                        );
                    } else {
                        print_problem_detail(&detail);
                    }
                }
                TargetKind::Contest => {
                    let mut engine = engine_with_plugins(&ws, &fonts(cli));
                    let detail = views::contest_detail(&ws, &mut engine, id)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&detail).expect("serializable")
                        );
                    } else {
                        print_contest_detail(&detail);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Group { action } => run_group(cli, action),
        Command::Problem { action } => run_problem(cli, action),
        Command::Contest { action } => run_contest(cli, action),
        Command::Package { action } => run_package(cli, action),
        Command::Import {
            target,
            files,
            id,
            group,
            no_auto_group,
        } => run_import(
            cli,
            target,
            files,
            id.as_deref(),
            group.as_deref(),
            *no_auto_group,
        ),
        Command::Export {
            format,
            kind,
            ids,
            out,
            force,
            with_pdf,
        } => run_export(cli, format, *kind, ids, out.as_ref(), *force, *with_pdf),
        Command::Template { action } => run_template(cli, action),
        Command::Plugin { action } => run_plugin(cli, action),
        Command::Tool { action } => run_tool(cli, action),
        Command::Sync {
            action,
            platform,
            full,
        } => run_sync(cli, action.as_ref(), platform.as_deref(), *full),
        Command::Snippet { action } => trd_cli::run_snippet(cli, action),
        Command::Bundle {
            file,
            snippet,
            include_dirs,
            copy,
            out,
            compact,
        } => trd_cli::run_bundle(
            cli,
            file.as_deref(),
            snippet.as_deref(),
            include_dirs,
            *copy,
            out.as_deref(),
            *compact,
        ),
        Command::Trd { action } => trd_cli::run_trd(cli, action),
        Command::Training { action } => run_training(cli, action),
        Command::Notes { action } => run_notes(cli, action),
        Command::Info { action } => info_cli::run_info(cli, action),
        Command::Env { action } => env_cli::run_env(cli, action),
        Command::Run(args) => practice_cli::run_cpp(cli, args),
        Command::Stress(args) => practice_cli::run_stress(cli, args),
        Command::Practice { action } => practice_cli::run_practice(cli, action),
    }
}

fn run_notes(cli: &Cli, action: &NotesCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        NotesCommand::List { tag, link } => {
            let index = ws.notes_index()?;
            let sessions = notes_mcp::link_sessions(link.as_deref());
            let notes = xcpc_app::notes::select_notes(
                &index,
                "",
                tag.as_deref(),
                link.as_deref(),
                &sessions,
            );
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "ok": true, "notes": notes }))
                        .expect("serializable")
                );
            } else {
                for n in notes {
                    let first = n.body.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                    println!("{}\t{}", n.id, first);
                }
            }
        }
        NotesCommand::Show { id } => {
            let note = ws.read_note(id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "ok": true, "note": note }))
                        .expect("serializable")
                );
            } else {
                println!("{}\n", note.created);
                println!("{}", note.body);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn split_plugin_ref<'a>(raw: &'a str, label: &str) -> Result<(&'a str, &'a str), Fatal> {
    let Some((plugin_id, item_id)) = raw.split_once(':') else {
        return Err(Fatal {
            code: "invalid_arguments",
            message: format!("expected `<plugin>:{label}` format, got {raw:?}"),
            human: Some(format!(
                "参数格式应为 `<plugin>:{label}`，实际收到「{raw}」。"
            )),
            exit_code: 2,
        });
    };
    let plugin_id = plugin_id.trim();
    let item_id = item_id.trim();
    if plugin_id.is_empty() || item_id.is_empty() || item_id.contains(':') {
        return Err(Fatal {
            code: "invalid_arguments",
            message: format!("invalid `<plugin>:{label}` reference: {raw:?}"),
            human: Some(format!("无效的 `<plugin>:{label}` 引用：「{raw}」。")),
            exit_code: 2,
        });
    }
    Ok((plugin_id, item_id))
}

fn run_import(
    cli: &Cli,
    target: &str,
    files: &[PathBuf],
    id: Option<&str>,
    group: Option<&str>,
    no_auto_group: bool,
) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    if target.eq_ignore_ascii_case("xcpc") {
        if files.len() != 1 {
            return Err(Fatal {
                code: "invalid_arguments",
                message: "expected exactly one XCPC `.zip` archive path".to_owned(),
                human: Some("`import xcpc` 需要且仅需要一个 `.zip` 归档路径。".to_owned()),
                exit_code: 2,
            });
        }
        let opts = xcpc_packages::ImportXcpcOptions {
            target_id: id.map(str::to_owned),
            group: group.map(str::to_owned),
            no_auto_group,
            ..Default::default()
        };
        let res = xcpc_packages::import_xcpc_package(&ws, &files[0], &opts)?;
        if cli.json {
            let mut value = serde_json::to_value(&res).expect("serializable");
            value["ok"] = json!(true);
            println!(
                "{}",
                serde_json::to_string_pretty(&value).expect("serializable")
            );
        } else {
            print_xcpc_import_result(&res);
        }
        return Ok(ExitCode::SUCCESS);
    }
    if target.eq_ignore_ascii_case("polygon") {
        if files.len() != 1 {
            return Err(Fatal {
                code: "invalid_arguments",
                message: "expected exactly one Polygon `.zip` archive path".to_owned(),
                human: Some("`import polygon` 需要且仅需要一个 `.zip` 归档路径。".to_owned()),
                exit_code: 2,
            });
        }
        let opts = xcpc_packages::PolygonImportOptions {
            target_id: id.map(str::to_owned),
            group: group.map(str::to_owned),
            no_auto_group,
            ..Default::default()
        };
        let res = xcpc_packages::import_polygon(&ws, &files[0], &opts)?;
        if cli.json {
            let mut value = serde_json::to_value(&res).expect("serializable");
            value["ok"] = json!(true);
            println!(
                "{}",
                serde_json::to_string_pretty(&value).expect("serializable")
            );
        } else {
            print_polygon_import_result(&res);
        }
        return Ok(ExitCode::SUCCESS);
    }

    let (plugin_id, importer_id) = split_plugin_ref(target, "importer")?;
    let mut file_inputs = Vec::with_capacity(files.len());
    for path in files {
        let bytes = std::fs::read(path)
            .with_context(|| format!("reading import file {}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| path.display().to_string());
        let content_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let text = String::from_utf8(bytes).ok();
        file_inputs.push(xcpc_plugin::ImportFileInput {
            name,
            content_base64,
            text,
        });
    }

    let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
    let draft = pm.run_importer(plugin_id, importer_id, &file_inputs)?;
    let report = xcpc_plugin::apply_import_draft(&ws, &draft)?;

    if cli.json {
        let mut value = serde_json::to_value(&report).expect("serializable");
        value["ok"] = json!(true);
        value["plugin_id"] = json!(plugin_id);
        value["importer_id"] = json!(importer_id);
        println!(
            "{}",
            serde_json::to_string_pretty(&value).expect("serializable")
        );
    } else {
        println!(
            "imported {} via {plugin_id}:{importer_id}: created={} skipped={}",
            report.kind,
            report.created_ids.len(),
            report.skipped_ids.len()
        );
        for cid in &report.created_ids {
            println!("  + {cid}");
        }
        for sid in &report.skipped_ids {
            println!("  = {sid} (skipped)");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn build_problem_export_context(
    ws: &Workspace,
    id: &str,
    pdf_base64: Option<String>,
) -> Result<xcpc_plugin::ExportContext, Fatal> {
    let problem = ws.load_problem(id)?;
    let metadata = serde_json::to_value(&problem.meta).unwrap_or_else(|_| json!({}));
    let statement_md = problem
        .statement(Language::Chinese)
        .or_else(|| problem.statements.first())
        .map(|s| s.file.text.clone());
    let editorial_md = problem.editorial.as_ref().map(|e| e.text.clone());
    let samples = problem
        .samples
        .iter()
        .map(|s| xcpc_plugin::DraftSample {
            input: s.input.clone(),
            output: s.output.clone(),
        })
        .collect();
    Ok(xcpc_plugin::ExportContext {
        kind: "problem".to_owned(),
        id: problem.id,
        title: problem.meta.title,
        metadata,
        statement_md,
        editorial_md,
        samples: Some(samples),
        pdf_base64,
        problems: None,
    })
}

fn build_contest_export_context(
    ws: &Workspace,
    id: &str,
    pdf_base64: Option<String>,
) -> Result<xcpc_plugin::ExportContext, Fatal> {
    let contest = ws.load_contest(id)?;
    let metadata = serde_json::to_value(&contest.meta).unwrap_or_else(|_| json!({}));
    let mut problems = Vec::with_capacity(contest.meta.problems.len());
    for item in &contest.meta.problems {
        problems.push(build_problem_export_context(ws, &item.id, None)?);
    }
    Ok(xcpc_plugin::ExportContext {
        kind: "contest".to_owned(),
        id: contest.id,
        title: contest.meta.name,
        metadata,
        statement_md: None,
        editorial_md: None,
        samples: None,
        pdf_base64,
        problems: Some(problems),
    })
}

fn compile_export_pdf_base64(cli: &Cli, ws: &Workspace, target: &Target) -> Result<String, Fatal> {
    let mut engine = engine_with_plugins(ws, &fonts(cli));
    let (compiled, _, report) =
        publish::check(ws, &mut engine, target, Kind::Statements, None, None)?;
    let compiled = compiled.filter(|_| report.ok).ok_or_else(|| Fatal {
        code: "pdf_compile_failed",
        message: "failed to compile statement PDF for export".to_owned(),
        human: Some("导出时编译题面 PDF 失败，请先使用 `xcpc check` 排查错误。".to_owned()),
        exit_code: 1,
    })?;
    let pdf = compiled
        .pdf()
        .map_err(|e| anyhow::anyhow!("PDF export failed: {}", e[0].message))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&pdf))
}

fn run_export(
    cli: &Cli,
    format: &str,
    kind: ExportKind,
    ids: &[String],
    out: Option<&PathBuf>,
    force: bool,
    with_pdf: bool,
) -> Result<ExitCode, Fatal> {
    if format.eq_ignore_ascii_case("xcpc") {
        let ws = open_workspace(cli)?;
        match out {
            Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
            None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
            None => {}
        }
        return match kind {
            ExportKind::Problem | ExportKind::Contest => {
                if ids.len() != 1 {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: "expected exactly one ID for `export problem` / `export contest`"
                            .to_owned(),
                        human: Some(
                            "`export problem` 或 `export contest` 只能指定一个 ID；批量导出请使用 `export xcpc problems <ID>...`。"
                                .to_owned(),
                        ),
                        exit_code: 2,
                    });
                }
                let id = &ids[0];
                let target = match kind {
                    ExportKind::Problem => xcpc_packages::ExportTarget::Problem(id.clone()),
                    ExportKind::Contest => xcpc_packages::ExportTarget::Contest(id.clone()),
                    ExportKind::Problems => unreachable!(),
                };
                let output_path = match out {
                    Some(path) => path.clone(),
                    None => ws
                        .root()
                        .join(xcpc_packages::default_xcpc_export_path(&target)),
                };
                let opts = xcpc_packages::ExportXcpcOptions { output_path };
                let res = xcpc_packages::export_xcpc_package(&ws, &target, &opts)?;
                if cli.json {
                    let mut value = serde_json::to_value(&res).expect("serializable");
                    value["ok"] = json!(true);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&value).expect("serializable")
                    );
                } else {
                    print_export_xcpc_result(&res);
                }
                Ok(ExitCode::SUCCESS)
            }
            ExportKind::Problems => {
                let output_dir = match out {
                    Some(path) => path.clone(),
                    None => ws
                        .root()
                        .join(xcpc_packages::default_batch_xcpc_export_dir()),
                };
                let res =
                    xcpc_packages::export_xcpc_packages_batch(&ws, ids, &output_dir, None, None)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&res).expect("serializable")
                    );
                } else {
                    print_batch_export_xcpc_result(&res);
                }
                if res.ok {
                    Ok(ExitCode::SUCCESS)
                } else {
                    Ok(ExitCode::from(1))
                }
            }
        };
    }

    if let Some(oj_fmt) = ExportFormat::parse(format) {
        let ws = open_workspace(cli)?;
        match out {
            Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
            None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
            None => {}
        }
        let oj_format = oj_fmt.into_oj_format();
        return match kind {
            ExportKind::Problem | ExportKind::Contest => {
                if ids.len() != 1 {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: "expected exactly one ID for `export problem` / `export contest`"
                            .to_owned(),
                        human: Some(
                            "`export problem` 或 `export contest` 只能指定一个 ID；批量导出请使用 `export <format> problems <ID>...`。"
                                .to_owned(),
                        ),
                        exit_code: 2,
                    });
                }
                let id = &ids[0];
                let target = match kind {
                    ExportKind::Problem => xcpc_packages::ExportTarget::Problem(id.clone()),
                    ExportKind::Contest => xcpc_packages::ExportTarget::Contest(id.clone()),
                    ExportKind::Problems => unreachable!(),
                };
                let output_path = match out {
                    Some(path) => path.clone(),
                    None => match kind {
                        ExportKind::Problem => ws
                            .root()
                            .join(format!("build/{id}-{}.zip", oj_format.as_str())),
                        ExportKind::Contest => {
                            ws.root().join(format!("build/{id}-{}", oj_format.as_str()))
                        }
                        ExportKind::Problems => unreachable!(),
                    },
                };
                let plugin_mounts = resolve_data_dir()
                    .ok()
                    .map(|dir| xcpc_plugin::PluginManager::new(dir).list_plugin_template_mounts())
                    .unwrap_or_default();
                let opts = xcpc_packages::ExportOjOptions {
                    format: oj_format,
                    output_path,
                    force,
                    language: None,
                    plugin_mounts,
                };
                let res = xcpc_packages::export_oj_package(&ws, &target, &opts)?;
                if cli.json {
                    let mut value = serde_json::to_value(&res).expect("serializable");
                    value["ok"] = json!(true);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&value).expect("serializable")
                    );
                } else {
                    print_export_oj_result(&res);
                }
                Ok(ExitCode::SUCCESS)
            }
            ExportKind::Problems => {
                let output_path = out.cloned().unwrap_or_default();
                let plugin_mounts = resolve_data_dir()
                    .ok()
                    .map(|dir| xcpc_plugin::PluginManager::new(dir).list_plugin_template_mounts())
                    .unwrap_or_default();
                let opts = xcpc_packages::ExportOjOptions {
                    format: oj_format,
                    output_path,
                    force,
                    language: None,
                    plugin_mounts,
                };
                let res = xcpc_packages::export_oj_packages_batch(&ws, ids, &opts, None, None)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&res).expect("serializable")
                    );
                } else {
                    print_batch_export_oj_result(&res);
                }
                if res.ok {
                    Ok(ExitCode::SUCCESS)
                } else {
                    Ok(ExitCode::from(1))
                }
            }
        };
    }

    let (plugin_id, exporter_id) = split_plugin_ref(format, "exporter")?;
    if matches!(kind, ExportKind::Problems) || ids.len() != 1 {
        return Err(Fatal {
            code: "invalid_arguments",
            message: "plugin exporter expects `export <plugin>:<exporter> <problem|contest> <id>`"
                .to_owned(),
            human: Some(
                "插件导出格式为 `xcpc export <plugin>:<exporter> <problem|contest> <id>`。"
                    .to_owned(),
            ),
            exit_code: 2,
        });
    }
    let id = &ids[0];
    let ws = open_workspace(cli)?;
    let out_dir = out
        .cloned()
        .unwrap_or_else(|| ws.root().join("build").join("exports"));
    reject_if_inside_read_only_workspace(&ws, &out_dir)?;

    let pdf_base64 = if with_pdf {
        let target = match kind {
            ExportKind::Problem => Target::Problem(id.clone()),
            ExportKind::Contest => Target::Contest(id.clone()),
            ExportKind::Problems => unreachable!(),
        };
        Some(compile_export_pdf_base64(cli, &ws, &target)?)
    } else {
        None
    };

    let ctx = match kind {
        ExportKind::Problem => build_problem_export_context(&ws, id, pdf_base64)?,
        ExportKind::Contest => build_contest_export_context(&ws, id, pdf_base64)?,
        ExportKind::Problems => unreachable!(),
    };

    let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
    let output = pm.run_exporter(plugin_id, exporter_id, &ctx)?;
    let written = xcpc_plugin::write_export_output(&ws, &output, &out_dir)?;

    if cli.json {
        let files: Vec<String> = written.iter().map(|p| p.display().to_string()).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "plugin_id": plugin_id,
                "exporter_id": exporter_id,
                "kind": ctx.kind,
                "id": ctx.id,
                "out_dir": out_dir.display().to_string(),
                "files": files,
                "summary": output.summary,
            }))
            .expect("serializable")
        );
    } else {
        if let Some(ref summary) = output.summary {
            println!("{summary}");
        }
        println!(
            "exported {} {} via {plugin_id}:{exporter_id} ({} file(s))",
            ctx.kind,
            ctx.id,
            written.len()
        );
        for p in &written {
            println!("  wrote {}", p.display());
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn parse_tool_input_value(raw: &str) -> serde_json::Value {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw)
        && matches!(
            val,
            serde_json::Value::Number(_) | serde_json::Value::Bool(_)
        )
    {
        return val;
    }
    serde_json::Value::String(raw.to_owned())
}

fn run_tool(cli: &Cli, action: &ToolCommand) -> Result<ExitCode, Fatal> {
    let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
    match action {
        ToolCommand::List => {
            let groups = pm.list_tools();
            if cli.json {
                let items: Vec<serde_json::Value> = groups
                    .iter()
                    .map(|g| {
                        let tools: Vec<serde_json::Value> = g
                            .tools
                            .iter()
                            .map(|t| {
                                let mut tv = serde_json::to_value(t).expect("serializable");
                                tv["ref"] = json!(format!("{}:{}", g.plugin_id, t.id));
                                tv
                            })
                            .collect();
                        json!({
                            "plugin_id": g.plugin_id,
                            "plugin_name": g.plugin_name,
                            "plugin_description": g.plugin_description,
                            "has_ui": g.has_ui,
                            "ui_entry": g.ui_entry,
                            "is_builtin": g.is_builtin,
                            "tools": tools,
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugins": items,
                    }))
                    .expect("serializable")
                );
            } else if groups.is_empty() {
                println!("no enabled tool plugins");
            } else {
                for g in &groups {
                    let ui_tag = if g.has_ui { " [ui]" } else { "" };
                    println!("{} — {}{ui_tag}", g.plugin_id, g.plugin_name);
                    if !g.plugin_description.is_empty() {
                        println!("  {}", g.plugin_description);
                    }
                    for t in &g.tools {
                        let inputs_desc: Vec<String> = t
                            .inputs
                            .iter()
                            .map(|inp| {
                                let req = if inp.required { "*" } else { "" };
                                format!("{}{req}:{}", inp.name, inp.kind)
                            })
                            .collect();
                        let schema_str = if inputs_desc.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", inputs_desc.join(", "))
                        };
                        println!("  {}:{}  {}{schema_str}", g.plugin_id, t.id, t.name);
                        if let Some(ref desc) = t.description
                            && !desc.is_empty()
                        {
                            println!("    {desc}");
                        }
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ToolCommand::Run {
            target,
            inputs,
            input_json,
        } => {
            let (plugin_id, tool_id) = split_plugin_ref(target, "tool")?;
            let mut map = serde_json::Map::new();
            if let Some(raw_json) = input_json {
                let parsed: serde_json::Value =
                    serde_json::from_str(raw_json).map_err(|e| Fatal {
                        code: "invalid_arguments",
                        message: format!("invalid --input-json: {e}"),
                        human: Some(format!("`--input-json` 不是有效的 JSON：{e}")),
                        exit_code: 2,
                    })?;
                let obj = parsed.as_object().ok_or_else(|| Fatal {
                    code: "invalid_arguments",
                    message: "--input-json must be a JSON object".to_owned(),
                    human: Some("`--input-json` 必须是 JSON 对象。".to_owned()),
                    exit_code: 2,
                })?;
                for (k, v) in obj {
                    map.insert(k.clone(), v.clone());
                }
            }
            for pair in inputs {
                let Some((k, v)) = pair.split_once('=') else {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: format!("invalid --input {pair:?}: expected `key=value`"),
                        human: Some(format!(
                            "`--input` 参数格式应为 `key=value`，实际收到「{pair}」。"
                        )),
                        exit_code: 2,
                    });
                };
                let key = k.trim();
                if key.is_empty() {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: format!("empty input key in --input {pair:?}"),
                        human: Some(format!("`--input` 键名不能为空：「{pair}」。")),
                        exit_code: 2,
                    });
                }
                map.insert(key.to_owned(), parse_tool_input_value(v));
            }

            let loaded_perms = pm
                .load_plugin(plugin_id)
                .map(|p| p.info.manifest.permissions);
            let needs_read = loaded_perms
                .as_ref()
                .map(|p| p.workspace_read)
                .unwrap_or(false);
            let needs_write = loaded_perms
                .as_ref()
                .map(|p| p.workspace_write)
                .unwrap_or(false);
            let bridge = if needs_read || needs_write {
                open_workspace_optional(cli)?
                    .map(|ws| Arc::new(xcpc_plugin::StorageWorkspaceBridge::new(ws)))
            } else {
                None
            };
            let ws_reader: Option<Arc<dyn xcpc_plugin::WorkspaceReader>> = if needs_read {
                bridge
                    .as_ref()
                    .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceReader>)
            } else {
                None
            };
            let ws_writer: Option<Arc<dyn xcpc_plugin::WorkspaceWriter>> = if needs_write {
                bridge
                    .as_ref()
                    .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceWriter>)
            } else {
                None
            };

            let result = pm.run_tool_with_writer(
                plugin_id,
                tool_id,
                serde_json::Value::Object(map),
                ws_reader,
                ws_writer,
            )?;

            if cli.json {
                let mut value = serde_json::to_value(&result).expect("serializable");
                value["ok"] = json!(true);
                value["plugin_id"] = json!(plugin_id);
                value["tool_id"] = json!(tool_id);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_tool_result(&result);
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn print_tool_result(result: &xcpc_plugin::ToolExecutionResult) {
    if let Some(ref summary) = result.summary
        && !summary.trim().is_empty()
    {
        println!("{summary}");
    }
    for (idx, block) in result.blocks.iter().enumerate() {
        if idx > 0
            || result
                .summary
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
        {
            println!();
        }
        match block {
            xcpc_plugin::ToolOutputBlock::Text { title, content, .. }
            | xcpc_plugin::ToolOutputBlock::Markdown { title, content } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                println!("{content}");
            }
            xcpc_plugin::ToolOutputBlock::Table {
                title,
                headers,
                rows,
                ..
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                let col_count = headers
                    .len()
                    .max(rows.iter().map(Vec::len).max().unwrap_or(0));
                if col_count == 0 {
                    continue;
                }
                let mut widths = vec![0usize; col_count];
                for (i, h) in headers.iter().enumerate() {
                    widths[i] = widths[i].max(h.chars().count());
                }
                for row in rows {
                    for (i, cell) in row.iter().enumerate() {
                        widths[i] = widths[i].max(cell.chars().count());
                    }
                }
                let format_row = |cells: &[String]| -> String {
                    (0..col_count)
                        .map(|i| {
                            let cell = cells.get(i).map(String::as_str).unwrap_or("");
                            let pad = widths[i].saturating_sub(cell.chars().count());
                            format!("{cell}{}", " ".repeat(pad))
                        })
                        .collect::<Vec<_>>()
                        .join("  ")
                };
                if !headers.is_empty() {
                    println!("{}", format_row(headers));
                    let sep: Vec<String> = widths.iter().map(|&w| "-".repeat(w.max(1))).collect();
                    println!("{}", sep.join("  "));
                }
                for row in rows {
                    println!("{}", format_row(row));
                }
            }
            xcpc_plugin::ToolOutputBlock::Graph {
                title,
                directed,
                weighted,
                nodes,
                edges,
                layout,
                ..
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                let is_directed = directed.unwrap_or(false);
                let is_weighted = weighted.unwrap_or(false);
                println!(
                    "graph: {} node(s), {} edge(s), directed={}, weighted={}, layout={}",
                    nodes.len(),
                    edges.len(),
                    is_directed,
                    is_weighted,
                    layout.as_deref().unwrap_or("default")
                );
                for e in edges {
                    let arrow = if e.directed.unwrap_or(is_directed) {
                        "->"
                    } else {
                        "--"
                    };
                    match (&e.weight, &e.label) {
                        (Some(w), _) => println!("  {} {arrow} {} [w={w}]", e.from, e.to),
                        (None, Some(l)) => println!("  {} {arrow} {} [{l}]", e.from, e.to),
                        (None, None) => println!("  {} {arrow} {}", e.from, e.to),
                    }
                }
            }
            xcpc_plugin::ToolOutputBlock::Svg {
                title,
                svg,
                width,
                height,
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                match (width, height) {
                    (Some(w), Some(h)) => println!("[svg {w}x{h}, {} bytes]", svg.len()),
                    _ => println!("[svg, {} bytes]", svg.len()),
                }
                println!("{svg}");
            }
            xcpc_plugin::ToolOutputBlock::Image {
                title,
                png_base64,
                width,
                height,
            } => {
                if let Some(t) = title {
                    println!("=== {t} ===");
                }
                match (width, height) {
                    (Some(w), Some(h)) => {
                        println!("[image/png {w}x{h}, {} base64 chars]", png_base64.len())
                    }
                    _ => println!("[image/png, {} base64 chars]", png_base64.len()),
                }
            }
        }
    }
}

fn print_polygon_import_result(res: &xcpc_packages::PolygonImportResult) {
    match res.kind {
        xcpc_packages::PolygonImportKind::Problem => {
            if let Some(p) = res.problems.first() {
                println!("已导入题目「{}」（{}）", p.id, p.title);
                let mut extras = Vec::new();
                if p.has_interactor {
                    extras.push("交互题".to_owned());
                }
                if let Some(r) = p.runs.filter(|&r| r > 1) {
                    extras.push(format!("多轮 ×{r}"));
                }
                if p.subtasks_count > 0 {
                    extras.push(format!("子任务 {} 个", p.subtasks_count));
                }
                let extra_str = if extras.is_empty() {
                    String::new()
                } else {
                    format!("，{}", extras.join("，"))
                };
                println!(
                    "  样例 {} 组，测试点 {} 组，生成器 {} 个，解法 {} 个，校验器：{}{extra_str}",
                    p.samples_count,
                    p.tests_count,
                    p.generators_count,
                    p.solutions_count,
                    p.checker
                );
            } else {
                println!("已导入题目（共 0 道）");
            }
        }
        xcpc_packages::PolygonImportKind::Contest => {
            let cid = res.contest_id.as_deref().unwrap_or("-");
            println!("已导入比赛「{cid}」（共 {} 道题）：", res.problems.len());
            for p in &res.problems {
                let label = p.label.as_deref().unwrap_or("-");
                println!(
                    "  {label}\t{}\t{}（样例 {}，测试点 {}）",
                    p.id, p.title, p.samples_count, p.tests_count
                );
            }
        }
    }
    if let Some(ref g) = res.group {
        println!("  分组：{g}");
    }
    print_package_warnings(&res.warnings);
}

fn print_xcpc_import_result(res: &xcpc_packages::ImportXcpcResult) {
    match res.kind {
        xcpc_packages::XcpcPackageKind::Problem => {
            if let Some(p) = res.problems.first() {
                println!(
                    "已导入 XCPC 题目「{}」（{}）：样例 {}，测试 {}，生成器 {}，解法 {}，Checker {}",
                    p.title,
                    p.id,
                    p.samples_count,
                    p.tests_count,
                    p.generators_count,
                    p.solutions_count,
                    p.checker
                );
            }
        }
        xcpc_packages::XcpcPackageKind::Contest => {
            println!(
                "已导入 XCPC 比赛「{}」（共 {} 题）：",
                res.contest_id.as_deref().unwrap_or(""),
                res.problems.len()
            );
            for p in &res.problems {
                let label = p.label.as_deref().unwrap_or("-");
                println!("  {label}\t{}\t{}", p.id, p.title);
            }
        }
    }
    if let Some(ref g) = res.group {
        println!("  分组：{g}");
    }
    print_package_warnings(&res.warnings);
}

fn print_export_xcpc_result(res: &xcpc_packages::ExportXcpcResult) {
    for a in &res.artifacts {
        match a.kind {
            xcpc_packages::XcpcPackageKind::Problem => {
                println!(
                    "已导出 XCPC 题目包：{} -> {}（{} 个文件，{}）",
                    a.id,
                    a.zip_path,
                    a.files_count,
                    format_bytes(a.size_bytes),
                );
            }
            xcpc_packages::XcpcPackageKind::Contest => {
                println!(
                    "已导出 XCPC 比赛包：{} -> {}（{} 道题，{} 个文件，{}）",
                    a.id,
                    a.zip_path,
                    a.problems_count,
                    a.files_count,
                    format_bytes(a.size_bytes),
                );
            }
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_batch_export_xcpc_result(res: &xcpc_packages::BatchExportXcpcResult) {
    println!(
        "批量导出 XCPC 题目包（输出目录：{}）：已导出 {}，失败 {}",
        res.output_dir, res.exported, res.failed
    );
    for item in &res.items {
        match item.status {
            xcpc_packages::BatchExportItemStatus::Exported => {
                println!(
                    "  [导出] {} -> {}（{}）",
                    item.problem_id,
                    item.zip_path.as_deref().unwrap_or("-"),
                    format_bytes(item.size_bytes.unwrap_or(0)),
                );
            }
            xcpc_packages::BatchExportItemStatus::Skipped => {
                println!(
                    "  [跳过] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("已跳过")
                );
            }
            xcpc_packages::BatchExportItemStatus::Failed => {
                println!(
                    "  [失败] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("导出失败")
                );
            }
            xcpc_packages::BatchExportItemStatus::Cancelled => {
                println!("  [取消] {}", item.problem_id);
            }
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_batch_export_oj_result(res: &xcpc_packages::BatchExportOjResult) {
    let format_label = match res.format {
        xcpc_packages::OjFormat::Domjudge => "DOMjudge",
        xcpc_packages::OjFormat::Hydro => "Hydro",
    };
    println!(
        "批量导出 {format_label} 题目包（输出目录：{}）：已导出 {}，跳过 {}，失败 {}",
        res.output_dir, res.exported, res.skipped, res.failed
    );
    for item in &res.items {
        match item.status {
            xcpc_packages::BatchExportItemStatus::Exported => {
                let forced = if item.forced { " [强制导出]" } else { "" };
                println!(
                    "  [导出] {} -> {}（样例 {}，测试点 {}，{}）{forced}",
                    item.problem_id,
                    item.zip_path.as_deref().unwrap_or("-"),
                    item.sample_count,
                    item.secret_count,
                    format_bytes(item.size_bytes.unwrap_or(0)),
                );
            }
            xcpc_packages::BatchExportItemStatus::Skipped => {
                println!(
                    "  [跳过] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("已跳过")
                );
            }
            xcpc_packages::BatchExportItemStatus::Failed => {
                println!(
                    "  [失败] {}：{}",
                    item.problem_id,
                    item.message
                        .as_deref()
                        .or(item.code.as_deref())
                        .unwrap_or("导出失败")
                );
            }
            xcpc_packages::BatchExportItemStatus::Cancelled => {
                println!("  [取消] {}", item.problem_id);
            }
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_export_oj_result(res: &xcpc_packages::ExportOjResult) {
    let format_label = match res.format {
        xcpc_packages::OjFormat::Domjudge => "DOMjudge",
        xcpc_packages::OjFormat::Hydro => "Hydro",
    };
    println!(
        "已导出 {format_label} 题目包（共 {} 个）：",
        res.artifacts.len()
    );
    for a in &res.artifacts {
        let forced = if a.forced { " [强制导出]" } else { "" };
        if let Some(ref label) = a.label {
            println!(
                "  {label}\t{} -> {}（样例 {}，测试点 {}，{}）{forced}",
                a.problem_id,
                a.zip_path,
                a.sample_count,
                a.secret_count,
                format_bytes(a.size_bytes),
            );
        } else {
            println!(
                "  {} -> {}（样例 {}，测试点 {}，{}）{forced}",
                a.problem_id,
                a.zip_path,
                a.sample_count,
                a.secret_count,
                format_bytes(a.size_bytes),
            );
        }
    }
    print_package_warnings(&res.warnings);
}

fn print_package_warnings(warnings: &[xcpc_packages::PackageWarning]) {
    if warnings.is_empty() {
        return;
    }
    println!("警告（{} 条）：", warnings.len());
    for w in warnings {
        if let Some(ref path) = w.path {
            println!("  [{}] {}（{path}）", w.code, w.message);
        } else {
            println!("  [{}] {}", w.code, w.message);
        }
    }
}

fn run_package(cli: &Cli, action: &PackageCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        PackageCommand::Inspect { id } => {
            let insp = xcpc_judge::inspect_package(&ws, id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&insp).expect("serializable")
                );
            } else {
                print_package_inspection(&insp);
            }
            Ok(ExitCode::SUCCESS)
        }
        PackageCommand::Init {
            id,
            grader,
            sample_grader,
            interactive,
            runs,
            subtasks,
        } => {
            if *sample_grader && !*grader {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "`--sample-grader` requires `--grader`".to_owned(),
                    human: Some("`--sample-grader` 必须与 `--grader` 配合使用。".to_owned()),
                    exit_code: 2,
                });
            }
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let opts = xcpc_judge::InitPackageOptions {
                interactive: *interactive,
                grader: *grader,
                sample_grader: *sample_grader,
                runs: *runs,
                subtasks: *subtasks,
            };
            let res = xcpc_judge::init_package_with_options(&ws, id, &opts)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "problem_id": res.problem_id,
                        "created_files": res.created_files,
                        "skipped_files": res.skipped_files,
                        "updated_problem_toml": res.updated_problem_toml,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("已初始化题目「{}」的题目包脚手架", res.problem_id);
                for f in &res.created_files {
                    println!("  新建：{f}");
                }
                for f in &res.skipped_files {
                    println!("  跳过（已存在）：{f}");
                }
                if res.updated_problem_toml {
                    println!("  已更新：problem.toml");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PackageCommand::Build {
            ids,
            strict,
            sanitize,
            tests,
            solutions,
            jobs,
            contest,
        } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            if *sanitize {
                let opts = xcpc_judge::SanitizeOptions {
                    tests: tests.clone(),
                    solutions: solutions.clone(),
                    jobs: *jobs,
                    ..Default::default()
                };
                if ids.len() == 1 {
                    let report = xcpc_judge::sanitize_package(&ws, &ids[0], &opts, None, None)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_sanitizer_report(&report);
                    }
                    if report.ok {
                        Ok(ExitCode::SUCCESS)
                    } else {
                        Ok(ExitCode::from(1))
                    }
                } else {
                    let report = xcpc_judge::sanitize_packages_batch(&ws, ids, &opts, None, None)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_batch_build_report(&report);
                    }
                    if report.ok {
                        Ok(ExitCode::SUCCESS)
                    } else {
                        Ok(ExitCode::from(1))
                    }
                }
            } else {
                if *strict && (!tests.is_empty() || !solutions.is_empty()) {
                    return Err(xcpc_judge::JudgeError::InvalidConfig(
                        "verify mode requires full tests and full solutions (remove --tests / --solutions)"
                            .to_owned(),
                    )
                    .into());
                }
                let opts = xcpc_judge::BuildOptions {
                    mode: if *strict {
                        xcpc_judge::BuildMode::Verify
                    } else {
                        xcpc_judge::BuildMode::Debug
                    },
                    tests: tests.clone(),
                    solutions: solutions.clone(),
                    jobs: *jobs,
                    solution_jobs: *jobs,
                    contest: contest.clone(),
                    ..Default::default()
                };
                if ids.len() == 1 {
                    let report = xcpc_judge::build_package(&ws, &ids[0], &opts, None, None)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_build_report(&report);
                    }
                    let passed = if *strict {
                        report.ok && report.verified
                    } else {
                        report.ok
                    };
                    if passed {
                        Ok(ExitCode::SUCCESS)
                    } else {
                        Ok(ExitCode::from(1))
                    }
                } else {
                    let report = xcpc_judge::build_packages_batch(&ws, ids, &opts, None, None)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).expect("serializable")
                        );
                    } else {
                        print_batch_build_report(&report);
                    }
                    if report.ok {
                        Ok(ExitCode::SUCCESS)
                    } else {
                        Ok(ExitCode::from(1))
                    }
                }
            }
        }
        PackageCommand::Stress {
            id,
            generator,
            args,
            solutions,
            max_iter,
            timeout,
        } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let opts = xcpc_judge::StressOptions {
                generator: generator.clone(),
                args: args.clone(),
                solutions: solutions.clone(),
                max_iter: *max_iter,
                timeout_secs: *timeout,
                ..Default::default()
            };
            let res = xcpc_judge::stress_package(&ws, id, &opts, None)?;
            let ok = !res.found_counterexample;
            if cli.json {
                let value = serde_json::to_value(&res).expect("serializable");
                return Ok(emit_json_outcome(ok, value));
            }
            print_stress_result(&res);
            Ok(exit_code_for_ok(ok))
        }
        PackageCommand::VerifyExternal {
            id,
            files,
            auto_build,
            jobs,
            markdown,
        } => {
            if *auto_build && ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let opts = xcpc_judge::ExternalRunOptions {
                auto_build: *auto_build,
                jobs: *jobs,
                ..Default::default()
            };
            let report =
                xcpc_judge::run_external_solutions_for_problem(&ws, id, files, &opts, None)?;
            let md_written = if let Some(path) = markdown {
                let md = xcpc_judge::render_external_problem_markdown(&report);
                Some(write_explicit_file(&ws, path, md.as_bytes())?)
            } else {
                None
            };
            let ok = external_submissions_ok(&report.submissions);
            if cli.json {
                let mut value = serde_json::to_value(&report).expect("serializable");
                if let Some(ref p) = md_written {
                    value["markdown"] = json!(p);
                }
                return Ok(emit_json_outcome(ok, value));
            }
            print_external_problem_report(&report, md_written.as_deref());
            Ok(exit_code_for_ok(ok))
        }
        PackageCommand::Adopt {
            id,
            file,
            name,
            expect,
            tags,
            main,
        } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let opts = xcpc_judge::AdoptSolutionOptions {
                name: name.clone(),
                expect: expect.clone(),
                tags: tags.clone(),
                is_main: *main,
            };
            let res = xcpc_judge::adopt_external_solution(&ws, id, file, &opts)?;
            if cli.json {
                let mut value = serde_json::to_value(&res).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                println!(
                    "已将验题人代码「{}」加入解法 {}（题目「{}」{}）",
                    res.solution_name,
                    res.dest_rel,
                    res.problem_id,
                    if res.updated_problem_toml {
                        "，已更新 problem.toml"
                    } else {
                        ""
                    }
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn format_score_value(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}

fn print_transcript(tr: &xcpc_judge::InteractionTranscript, indent: &str, max_lines: usize) {
    let mut shown = 0usize;
    for entry in &tr.head {
        if shown >= max_lines {
            break;
        }
        let arrow = match entry.direction {
            xcpc_judge::TranscriptDirection::InteractorToSolution => "→",
            xcpc_judge::TranscriptDirection::SolutionToInteractor => "←",
        };
        let run_prefix = match entry.run {
            Some(r) => format!("[run #{r}] "),
            None => String::new(),
        };
        println!("{indent}{run_prefix}{arrow} {}", entry.text);
        shown += 1;
    }
    if tr.omitted_entries > 0 {
        println!("{indent}...（省略 {} 行交互记录）...", tr.omitted_entries);
    }
    for entry in &tr.tail {
        if shown >= max_lines {
            break;
        }
        let arrow = match entry.direction {
            xcpc_judge::TranscriptDirection::InteractorToSolution => "→",
            xcpc_judge::TranscriptDirection::SolutionToInteractor => "←",
        };
        let run_prefix = match entry.run {
            Some(r) => format!("[run #{r}] "),
            None => String::new(),
        };
        println!("{indent}{run_prefix}{arrow} {}", entry.text);
        shown += 1;
    }
    if !tr.interactor_message.trim().is_empty() {
        println!("{indent}交互器输出：{}", tr.interactor_message.trim());
    }
}

fn print_package_inspection(insp: &xcpc_judge::PackageInspection) {
    let freshness_str = match &insp.freshness {
        xcpc_judge::PackageFreshness::NotAPackage => "仅题面",
        xcpc_judge::PackageFreshness::VerifiedFresh { .. } => "已通过",
        xcpc_judge::PackageFreshness::Stale { .. } => "未检查（改动后还没重新检查）",
        xcpc_judge::PackageFreshness::Unverified { .. } => "未检查",
        xcpc_judge::PackageFreshness::Failed { .. } => "有问题",
    };
    let mut modes = Vec::new();
    if insp.grader.is_some() {
        modes.push("函数实现".to_owned());
    }
    if insp.interactive {
        modes.push("交互题".to_owned());
    }
    if insp.runs > 1 {
        modes.push(format!("多轮 ×{}", insp.runs));
    }
    if !insp.subtasks.is_empty() {
        if let Some(total) = insp.total_score {
            modes.push(format!("子任务（总分 {total}）"));
        } else {
            modes.push(format!("子任务（{} 组）", insp.subtasks.len()));
        }
    }
    let mode_suffix = if modes.is_empty() {
        String::new()
    } else {
        format!("，{}", modes.join("，"))
    };
    println!(
        "题目「{}」：{freshness_str}（评测器：{}{}）",
        insp.problem_id, insp.checker, mode_suffix
    );
    if let Some(ref grader) = insp.files.grader {
        println!("  评测交互库：{grader}");
    }
    if let Some(ref sample_grader) = insp.files.sample_grader {
        println!("  样例交互库：{sample_grader}");
    }
    if !insp.files.grader_headers.is_empty() {
        println!("  头文件：{}", insp.files.grader_headers.join("、"));
    }
    if let Some(ref inter) = insp.files.interactor {
        println!("  交互器：{inter}");
    }
    if let Some(ref val) = insp.files.validator {
        println!("  校验器：{val}");
    }
    if let Some(ref chk) = insp.files.custom_checker {
        println!("  自定义评测器：{chk}");
    }
    println!(
        "  测试点：{} 组，生成器：{} 个，解法：{} 个",
        insp.expanded_tests.len(),
        insp.files.generators.len(),
        insp.solutions.len()
    );

    if !insp.subtasks.is_empty() {
        println!("\n子任务：");
        for st in &insp.subtasks {
            let scoring = match st.scoring {
                xcpc_domain::SubtaskScoring::Min => "全对才得分",
                xcpc_domain::SubtaskScoring::Sum => "按通过比例得分",
            };
            let deps = if st.depends.is_empty() {
                String::new()
            } else {
                format!("，依赖：{}", st.depends.join("、"))
            };
            println!(
                "  #{}：{} 分（{scoring}，{} 组测试点{deps}）",
                st.id, st.score, st.test_count
            );
        }
    }

    if !insp.solutions.is_empty() {
        println!("\n解法配置：");
        for s in &insp.solutions {
            let role = if s.is_main { " [标程]" } else { "" };
            let mut extra = Vec::new();
            if let Some(ref sc) = s.score {
                match sc {
                    xcpc_domain::ScoreExpect::Exact(v) => extra.push(format!("应得分数 {v}")),
                    xcpc_domain::ScoreExpect::Range([lo, hi]) => {
                        extra.push(format!("应得分数 {lo}..={hi}"))
                    }
                }
            }
            if !s.subtasks.is_empty() {
                let parts: Vec<String> = s
                    .subtasks
                    .iter()
                    .map(|(k, v)| match v {
                        xcpc_domain::ExpectVerdict::Single(one) => format!("{k}={one}"),
                        xcpc_domain::ExpectVerdict::Multiple(many) => {
                            format!("{k}={}", many.join("|"))
                        }
                    })
                    .collect();
                extra.push(format!("子任务预期 {{{}}}", parts.join(", ")));
            }
            let extra_str = if extra.is_empty() {
                String::new()
            } else {
                format!("，{}", extra.join("，"))
            };
            println!(
                "  {}{role}（{}）：预期 [{}]{extra_str}",
                s.name,
                s.source_rel,
                s.expected.join("|")
            );
        }
    }

    if !insp.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &insp.next_steps {
            println!("  - {step}");
        }
    }
}

fn print_build_report(report: &xcpc_judge::BuildReport) {
    let mode_str = match report.mode {
        xcpc_judge::BuildMode::Debug => "快速调试",
        xcpc_judge::BuildMode::Verify => "检查",
    };
    let status_str = if report.verified {
        "已通过"
    } else if report.ok {
        "通过"
    } else {
        "有问题"
    };
    let mut mode_tags = Vec::new();
    if report.grader.is_some() {
        mode_tags.push("函数实现".to_owned());
    }
    if report.interactive {
        mode_tags.push("交互题".to_owned());
    }
    if report.runs > 1 {
        mode_tags.push(format!("多轮 ×{}", report.runs));
    }
    if !report.subtasks.is_empty() {
        if let Some(total) = report.total_score {
            mode_tags.push(format!("子任务，总分 {total}"));
        } else {
            mode_tags.push(format!("子任务 {} 组", report.subtasks.len()));
        }
    }
    let extra_tags = if mode_tags.is_empty() {
        String::new()
    } else {
        format!("，{}", mode_tags.join("，"))
    };
    println!(
        "题目「{}」：{}（模式：{}{}，评测器：{}{}）",
        report.problem_id,
        status_str,
        mode_str,
        if report.subset { "，局部运行" } else { "" },
        report.checker,
        extra_tags,
    );
    if let Some(ref grader) = report.grader {
        println!("  评测交互库：{grader}");
    }
    if let Some(ref sample_grader) = report.sample_grader {
        println!("  样例交互库：{sample_grader}");
    }
    if !report.grader_headers.is_empty() {
        println!("  头文件：{}", report.grader_headers.join("、"));
    }
    if let Some(ref c) = report.compiler {
        println!("  编译器：{}（{}）", c.name, c.version);
    }

    // Safety margin summary
    let sm = &report.safety_margin;
    let std_sec = sm.std_max_time_ms as f64 / 1000.0;
    let lim_sec = sm.time_limit_ms as f64 / 1000.0;
    let pct = sm.std_time_ratio * 100.0;
    println!(
        "  安全边际：最大输入 {}，标程最慢 {:.3}s / {:.2}s（{:.1}%），峰值内存 {:.1} MiB / {:.0} MiB",
        format_bytes(sm.max_input_bytes),
        std_sec,
        lim_sec,
        pct,
        sm.std_max_memory_kib as f64 / 1024.0,
        sm.memory_limit_kib as f64 / 1024.0,
    );
    if let (Some(ac_sol), Some(ac_ms), Some(tle_sol), Some(tle_ms)) = (
        &sm.slowest_ac_solution,
        sm.slowest_ac_time_ms,
        &sm.fastest_tle_solution,
        sm.fastest_tle_time_ms,
    ) {
        println!(
            "  耗时余量：最慢 AC 解「{ac_sol}」（{:.3}s）对比最快 TLE 错解「{tle_sol}」（{:.3}s）",
            ac_ms as f64 / 1000.0,
            tle_ms as f64 / 1000.0
        );
    }

    if !report.compile_failures.is_empty() {
        println!("\n编译失败：");
        for cf in &report.compile_failures {
            println!("  {}（{}）：", cf.target, cf.source_path);
            for line in cf.stderr.lines().take(20) {
                println!("    {line}");
            }
        }
    }

    if !report.dirty_inputs.is_empty() {
        println!("\n脏输入检查：");
        for d in &report.dirty_inputs {
            let mut flags = Vec::new();
            if d.has_crlf {
                flags.push("CRLF 换行");
            }
            if d.has_bom {
                flags.push("UTF-8 BOM");
            }
            if d.missing_trailing_newline {
                flags.push("缺少末尾换行");
            }
            println!("  {}：{}", d.path, flags.join("、"));
        }
    }

    let failed_self_tests: Vec<_> = report.self_tests.iter().filter(|st| !st.passed).collect();
    if !failed_self_tests.is_empty() {
        println!("\n自测未通过：");
        for st in failed_self_tests {
            let detail = if st.message.trim().is_empty() {
                String::new()
            } else {
                format!(" — {}", st.message.trim())
            };
            println!(
                "  [{}] {}：预期 {}，实际 {}{detail}",
                st.kind, st.name, st.expected, st.actual
            );
        }
    }

    let validator_failures: Vec<_> = report
        .tests
        .iter()
        .filter(|t| t.validator_ok == Some(false))
        .collect();
    if !validator_failures.is_empty() {
        println!("\n校验器未通过：");
        for t in validator_failures {
            let msg = t
                .validator_message
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("校验失败（无详细输出）");
            println!("  #{} {}：{msg}", t.index, t.name);
        }
    }

    if !report.subtasks.is_empty() {
        println!("\n子任务分组：");
        for st in &report.subtasks {
            let scoring = match st.scoring {
                xcpc_domain::SubtaskScoring::Min => "min",
                xcpc_domain::SubtaskScoring::Sum => "sum",
            };
            let deps = if st.depends.is_empty() {
                String::new()
            } else {
                format!("，依赖 [{}]", st.depends.join(", "))
            };
            println!(
                "  #{}：{} 分（{scoring}，{} 组测试点{deps}）",
                st.id, st.score, st.test_count
            );
        }
    }

    if !report.solutions.is_empty() {
        println!("\n解法结果：");
        for s in &report.solutions {
            let mark = if s.matched {
                "符合预期"
            } else {
                "不符预期"
            };
            let role = if s.is_main { " [标程]" } else { "" };
            let score_part = match (s.total_score, s.max_score) {
                (Some(got), Some(max)) => format!("，得分 {}/{max}", format_score_value(got)),
                (Some(got), None) => format!("，得分 {}", format_score_value(got)),
                _ => String::new(),
            };
            println!(
                "  [{mark}] {}{role}：实际 {}，预期 [{}]{score_part}，通过 {}/{}，最慢 {}ms，峰值 {:.1} MiB",
                s.name,
                s.actual_verdict,
                s.expected.join("|"),
                s.passed_tests,
                s.total_tests,
                s.max_time_ms,
                s.max_memory_kib as f64 / 1024.0,
            );
            if !s.subtask_scores.is_empty() {
                let parts: Vec<String> = s
                    .subtask_scores
                    .iter()
                    .map(|ss| {
                        format!(
                            "#{}: {}/{} ({})",
                            ss.subtask_id,
                            format_score_value(ss.score),
                            ss.max_score,
                            ss.verdict
                        )
                    })
                    .collect();
                println!("    子任务得分：{}", parts.join(" | "));
            }
        }
    }

    let failing_cells: Vec<_> = report
        .matrix
        .iter()
        .filter(|c| c.verdict != xcpc_judge::Verdict::AC)
        .collect();
    if !failing_cells.is_empty() {
        println!("\n非 AC 详情（最多显示 20 项）：");
        for c in failing_cells.iter().take(20) {
            let ratio_str = match c.score_ratio {
                Some(r) if r > 0.0 && r < 1.0 => format!("，得分率 {:.0}%", r * 100.0),
                _ => String::new(),
            };
            let detail = if !c.checker_message.is_empty() {
                format!(" — {}", c.checker_message.trim())
            } else if !c.stderr.is_empty() {
                format!(" — {}", c.stderr.lines().next().unwrap_or("").trim())
            } else {
                String::new()
            };
            println!(
                "  #{} {} × {}：{}（{}ms{ratio_str}）{detail}",
                c.test_index, c.test_name, c.solution, c.verdict, c.cpu_time_ms
            );
            if let Some(ref tr) = c.transcript {
                print_transcript(tr, "    ", 12);
            }
        }
    }

    if !report.gates.is_empty() {
        println!("\n检查项：");
        for g in &report.gates {
            let tag = match g.status {
                xcpc_judge::GateStatus::Pass => "通过",
                xcpc_judge::GateStatus::Fail => "有问题",
                xcpc_judge::GateStatus::Warn => "提醒",
                xcpc_judge::GateStatus::Skip => "跳过",
            };
            if let Some(ref file) = g.file {
                println!("  [{tag}] {}：{}（{file}）", g.title, g.message);
            } else {
                println!("  [{tag}] {}：{}", g.title, g.message);
            }
        }
    }

    if !report.repro_commands.is_empty() {
        println!("\n单步复现：");
        for cmd in &report.repro_commands {
            println!("  {cmd}");
        }
    }

    if !report.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &report.next_steps {
            println!("  - {step}");
        }
    }
}

fn print_stress_result(res: &xcpc_judge::StressResult) {
    if res.found_counterexample {
        println!(
            "对拍「{}」：第 {} 轮发现反例（耗时 {} ms）",
            res.problem_id, res.iterations_run, res.elapsed_ms
        );
        if let Some(ref grader) = res.grader {
            println!("  评测交互库：{grader}");
        }
        if let Some(seed) = res.seed {
            println!("  种子：{seed}");
        }
        if let Some(ref cmd) = res.gen_cmd {
            println!("  生成命令：{cmd}");
        }
        if let Some(ref path) = res.saved_test_path {
            println!("  已保存反例：{path}");
        }
        if let (Some(sol), Some(v)) = (&res.failing_solution, res.verdict) {
            println!("  失败解法：{sol}（{v}）");
        }
        if let Some(ref msg) = res.checker_message {
            println!("  校验器输出：{}", msg.trim());
        }
        if let Some(ref inp) = res.input_preview {
            println!("--- 输入预览 ---\n{inp}");
        }
        if let Some(ref out) = res.std_output_preview {
            println!("--- 标程输出 ---\n{out}");
        }
        if let Some(ref out) = res.solution_output_preview {
            println!("--- 解法输出 ---\n{out}");
        }
        if let Some(ref tr) = res.transcript {
            println!("--- 交互日志 ---");
            print_transcript(tr, "  ", 20);
        }
    } else {
        println!(
            "对拍「{}」：通过（共 {} 轮，耗时 {} ms，未发现反例）",
            res.problem_id, res.iterations_run, res.elapsed_ms
        );
    }
}

fn print_batch_build_report(report: &xcpc_judge::BatchBuildReport) {
    println!(
        "批量检查完成（共 {} 题，耗时 {} ms）：已通过 {}，有问题 {}，跳过 {}",
        report.total, report.elapsed_ms, report.passed, report.failed, report.skipped
    );
    for item in &report.items {
        let tag = match item.status {
            xcpc_judge::BatchBuildItemStatus::Passed => {
                if item.verified {
                    "已通过"
                } else {
                    "通过"
                }
            }
            xcpc_judge::BatchBuildItemStatus::Failed => "有问题",
            xcpc_judge::BatchBuildItemStatus::Skipped => "跳过",
            xcpc_judge::BatchBuildItemStatus::Error => "有问题",
            xcpc_judge::BatchBuildItemStatus::Cancelled => "已取消",
        };
        if let Some(ref msg) = item.message {
            println!(
                "  [{tag}] {}（{}ms）：{msg}",
                item.problem_id, item.elapsed_ms
            );
        } else {
            println!("  [{tag}] {}（{}ms）", item.problem_id, item.elapsed_ms);
        }
    }
}

fn print_sanitizer_report(report: &xcpc_judge::SanitizerReport) {
    let status_str = match report.status {
        xcpc_judge::SanitizerStatus::Passed => "没有发现内存问题",
        xcpc_judge::SanitizerStatus::Failed => "发现内存问题",
        xcpc_judge::SanitizerStatus::Unsupported => "当前编译器不支持内存检查",
    };
    println!(
        "题目「{}」内存检查：{status_str}{}",
        report.problem_id,
        if report.subset {
            "（局部运行）"
        } else {
            ""
        }
    );
    if let Some(ref c) = report.compiler {
        println!("  编译器：{}（{}）", c.name, c.version);
    }
    if let Some(ref reason) = report.unsupported_reason {
        println!("  不支持原因：{reason}");
    }
    if !report.compile_failures.is_empty() {
        println!("\n编译失败：");
        for cf in &report.compile_failures {
            println!("  {}（{}）：", cf.target, cf.source_path);
            for line in cf.stderr.lines().take(20) {
                println!("    {line}");
            }
        }
    }
    if !report.targets.is_empty() {
        println!("\n检查目标：");
        for t in &report.targets {
            let tag = if t.passed { "通过" } else { "失败" };
            println!(
                "  [{tag}] {}（{}）：运行 {} 次，发现 {} 处异常",
                t.target, t.source_path, t.checked_runs, t.findings_count
            );
        }
    }
    if !report.findings.is_empty() {
        println!("\n发现异常（{} 处）：", report.findings.len());
        for f in &report.findings {
            let test_ctx = match (f.test_index, f.test_name.as_deref()) {
                (Some(idx), Some(name)) => format!("（测试 #{idx} {name}）"),
                (Some(idx), None) => format!("（测试 #{idx}）"),
                _ => String::new(),
            };
            println!("  {}{test_ctx}：{}", f.target, f.summary);
            for frame in f.stack_summary.iter().take(6) {
                println!("    {frame}");
            }
        }
    }
    if !report.diagnostics.is_empty() {
        println!("\n诊断信息：");
        for d in &report.diagnostics {
            println!("  - {d}");
        }
    }
    if !report.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &report.next_steps {
            println!("  - {step}");
        }
    }
}

fn print_external_submission_line(s: &xcpc_judge::ExternalSubmissionResult) {
    let prefix = match (&s.tester, &s.problem_label) {
        (Some(t), Some(l)) => format!("{t}/{l}\t"),
        (Some(t), None) => format!("{t}\t"),
        (None, Some(l)) => format!("{l}\t"),
        (None, None) => String::new(),
    };
    let ratio = s
        .ratio_vs_std
        .map(|r| {
            if r >= 2.0 {
                format!("（比标程慢 {r:.1} 倍）")
            } else {
                "（与标程相近）".to_owned()
            }
        })
        .unwrap_or_default();
    let score = match (s.total_score, s.max_score) {
        (Some(got), Some(max)) => format!("，得分 {}/{max}", format_score_value(got)),
        (Some(got), None) => format!("，得分 {}", format_score_value(got)),
        _ => String::new(),
    };
    println!(
        "  {prefix}{}：{}，通过 {}/{}{score}，最慢 {}ms{ratio}",
        s.file_name, s.verdict, s.passed_tests, s.total_tests, s.max_time_ms
    );
    if let Some(ref ce) = s.compile_error {
        if let Some(first_line) = ce.lines().find(|l| !l.trim().is_empty()) {
            println!("    编译错误：{}", first_line.trim());
        }
    } else if let Some(ref ff) = s.first_failure {
        let msg = if ff.message.trim().is_empty() {
            String::new()
        } else {
            format!(" — {}", ff.message.trim())
        };
        println!(
            "    首个失败：#{} {}（{}）{msg}",
            ff.test_index, ff.test_name, ff.verdict
        );
    }
}

fn print_external_problem_report(
    report: &xcpc_judge::ExternalProblemReport,
    markdown_path: Option<&str>,
) {
    println!(
        "题目「{}」验题人代码试跑（共 {} 份）：",
        report.problem_id,
        report.submissions.len()
    );
    for s in &report.submissions {
        print_external_submission_line(s);
    }
    if let Some(path) = markdown_path {
        println!("已导出检查报告：{path}");
    }
}

fn print_external_contest_report(
    report: &xcpc_judge::ExternalContestReport,
    markdown_path: Option<&str>,
) {
    let mode = match report.mode {
        xcpc_judge::ExternalContestMode::SingleDirectory => "单目录",
        xcpc_judge::ExternalContestMode::MultiTester => "多位验题人",
    };
    println!(
        "比赛「{}」（{}）验题人代码试跑（{mode}，共 {} 份）：",
        report.contest_id,
        report.contest_title,
        report.submissions.len()
    );
    if !report.testers.is_empty() {
        println!("  验题人：{}", report.testers.join("、"));
    }
    for s in &report.submissions {
        print_external_submission_line(s);
    }
    if !report.unmatched.is_empty() {
        println!("\n未匹配文件（{} 份，已跳过）：", report.unmatched.len());
        for u in &report.unmatched {
            if let Some(ref t) = u.tester {
                println!("  [{t}] {}：{}", u.file_path, u.reason);
            } else {
                println!("  {}：{}", u.file_path, u.reason);
            }
        }
    }
    if let Some(path) = markdown_path {
        println!("已导出检查报告：{path}");
    }
}

fn print_contest_audit_report(
    report: &xcpc_judge::ContestAuditReport,
    markdown_path: Option<&str>,
) {
    let s = &report.summary;
    let unchecked_count = s.stale_count + s.unbuilt_count;
    let ready = if s.ready_for_freeze {
        "可以定稿".to_owned()
    } else if s.failed_count > 0 {
        format!("{} 题有问题", s.failed_count)
    } else if unchecked_count > 0 {
        format!("{unchecked_count} 题未检查")
    } else {
        "存在问题".to_owned()
    };
    println!(
        "比赛「{}」（{}）检查结果：{ready}（共 {} 题：已通过 {} / 未检查 {} / 有问题 {} / 仅题面 {}）",
        report.contest_id,
        report.contest_title,
        s.total_problems,
        s.fresh_count,
        unchecked_count,
        s.failed_count,
        s.statement_only_count
    );
    println!(
        "  检查汇总：问题 {} 项，提醒 {} 项；内存检查：通过 {} / 发现问题 {} / 未检查 {}",
        s.error_risk_count,
        s.warning_risk_count,
        s.sanitizer_passed_count,
        s.sanitizer_failed_count,
        s.sanitizer_not_run_count
    );
    if !report.problems.is_empty() {
        println!("\n逐题总览：");
        println!(
            "  题号\t题目 ID\t状态\t标程耗时占比\t单点最大体积\t独立AC/错解\t内存检查\t题面告警(E/W)"
        );
        for row in &report.problems {
            let ratio = match (row.std_max_time_ms, row.time_limit_ms, row.std_time_ratio) {
                (Some(std_ms), Some(tl_ms), Some(r)) => format!(
                    "{:.2}s/{:.2}s({:.0}%)",
                    std_ms as f64 / 1000.0,
                    tl_ms as f64 / 1000.0,
                    r * 100.0
                ),
                _ => "-".to_owned(),
            };
            let max_file = if row.max_test_file_bytes > 0 {
                format_bytes(row.max_test_file_bytes)
            } else {
                "-".to_owned()
            };
            println!(
                "  {}\t{}\t{}\t{}\t{}\t{}/{}\t{}\t{}/{}",
                row.label,
                row.problem_id,
                row.verification_status.label_zh(),
                ratio,
                max_file,
                row.independent_ac_count,
                row.wrong_solution_count,
                row.sanitizer_status.label_zh(),
                row.lint_error_count,
                row.lint_warning_count,
            );
        }
    }
    if !report.risk_flags.is_empty() {
        println!("\n问题与提醒（{} 项）：", report.risk_flags.len());
        for flag in &report.risk_flags {
            let tag = match flag.level {
                xcpc_judge::AuditRiskLevel::Error => "问题",
                xcpc_judge::AuditRiskLevel::Warning => "提醒",
            };
            println!("  [{tag}] {}", flag.message);
        }
    }
    if !report.next_steps.is_empty() {
        println!("\n下一步建议：");
        for step in &report.next_steps {
            println!("  - {step}");
        }
    }
    if let Some(path) = markdown_path {
        println!("已导出检查报告：{path}");
    }
}

fn run_group(cli: &Cli, action: &GroupCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        GroupCommand::List => {
            let (groups, ungrouped_count) = ws.list_groups()?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "groups": groups,
                        "ungrouped_count": ungrouped_count,
                    }))
                    .expect("serializable")
                );
            } else {
                for g in &groups {
                    if g.declared {
                        println!("{}\t{}", g.name, g.count);
                    } else {
                        println!("{}\t{}\t[undeclared]", g.name, g.count);
                    }
                }
                println!("(ungrouped)\t{ungrouped_count}");
            }
            Ok(ExitCode::SUCCESS)
        }
        GroupCommand::Create { name } => {
            let norm = ws.create_group(name)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "name": norm,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("created group {norm}");
            }
            Ok(ExitCode::SUCCESS)
        }
        GroupCommand::Rename { old_name, new_name } => {
            let report = ws.rename_group(old_name, new_name)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "old_name": report.old_name,
                        "new_name": report.new_name,
                        "updated_problems": report.updated_problems,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "renamed group {} -> {} ({} problem(s) updated)",
                    report.old_name, report.new_name, report.updated_problems
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        GroupCommand::Delete { name } => {
            let report = ws.delete_group(name)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "name": report.name,
                        "ungrouped_problems": report.ungrouped_problems,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "deleted group {} ({} problem(s) moved to ungrouped)",
                    report.name, report.ungrouped_problems
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        GroupCommand::Reorder { order } => {
            let groups = ws.reorder_groups(order)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "groups": groups,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("reordered groups: {}", groups.join(", "));
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn finish_batch(cli: &Cli, report: &BatchReport, verb: &str) -> ExitCode {
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(report).expect("serializable")
        );
    } else {
        println!(
            "{verb}: total={} succeeded={} skipped={} failed={}",
            report.total, report.succeeded, report.skipped, report.failed
        );
        for item in &report.items {
            let tag = match item.status {
                BatchItemStatus::Ok => "ok",
                BatchItemStatus::Skipped => "skipped",
                BatchItemStatus::Failed => "failed",
            };
            if let Some(ref msg) = item.message {
                println!("  [{tag}] {}: {msg}", item.id);
            } else if let Some(ref code) = item.code {
                println!("  [{tag}] {}: {code}", item.id);
            } else {
                println!("  [{tag}] {}", item.id);
            }
        }
    }
    if report.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn run_problem(cli: &Cli, action: &ProblemCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        ProblemCommand::Duplicate {
            source_id,
            new_id,
            title,
        } => {
            let problem = ws.duplicate_problem(source_id, new_id, title.as_deref())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source_id": source_id,
                        "id": problem.id,
                        "title": problem.meta.title,
                        "path": problem.dir,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "duplicated problem {source_id} -> {} ({})",
                    problem.id, problem.dir
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        ProblemCommand::Group { clear, args } => {
            let (group, ids): (Option<&str>, &[String]) = if *clear {
                (None, args.as_slice())
            } else {
                if args.len() < 2 {
                    return Err(Fatal {
                        code: "invalid_arguments",
                        message: "expected `<GROUP> <ID>...` (or `--clear <ID>...`)".to_owned(),
                        human: Some(
                            "请提供分组名称和至少一个题目 ID（或使用 `--clear <ID>...` 清空分组）。"
                                .to_owned(),
                        ),
                        exit_code: 2,
                    });
                }
                (Some(args[0].as_str()), &args[1..])
            };
            let report = ws.batch_set_group(ids, group)?;
            Ok(finish_batch(cli, &report, "problem group"))
        }
        ProblemCommand::Tag { add, remove, ids } => {
            if add.is_empty() && remove.is_empty() {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "specify at least one `--add <TAG>` or `--remove <TAG>`".to_owned(),
                    human: Some("请至少指定一个 `--add <TAG>` 或 `--remove <TAG>`。".to_owned()),
                    exit_code: 2,
                });
            }
            let report = ws.batch_edit_tags(ids, add, remove)?;
            Ok(finish_batch(cli, &report, "problem tag"))
        }
        ProblemCommand::Difficulty { clear, args } => {
            let (difficulty, ids) = parse_difficulty_args(*clear, args)?;
            let report = ws.batch_set_difficulty(ids, difficulty)?;
            Ok(finish_batch(cli, &report, "problem difficulty"))
        }
        ProblemCommand::Delete { ids, yes } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            if !*yes {
                confirm_or_fail(cli, "problem", &ids.join(", "), ConfirmExpect::Yes)?;
            }
            let report = ws.batch_delete_problems(ids)?;
            Ok(finish_batch(cli, &report, "problem delete"))
        }
        ProblemCommand::FromUrl { url, id, title } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let data_dir = resolve_data_dir()?;
            let engine = xcpc_sync::SyncEngine::default_for_data_dir(data_dir);
            let Some(resolved) = engine.resolve_problem_url(url)? else {
                return Err(Fatal {
                    code: "unsupported_url",
                    message: format!("no enabled oj_source plugin could parse URL: {url}"),
                    human: Some(format!(
                        "无法解析该链接「{url}」：当前已启用的 OJ 插件均不支持此 URL。"
                    )),
                    exit_code: 2,
                });
            };

            if let Some(existing_id) =
                ws.find_problem_by_source(&resolved.platform, &resolved.problem_key)?
            {
                let existing = ws.load_problem(&existing_id)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "already_exists": true,
                            "id": existing.id,
                            "title": existing.meta.title,
                            "path": existing.dir,
                            "platform": resolved.platform,
                            "problem_key": resolved.problem_key,
                            "url": resolved.url,
                            "difficulty": existing.meta.difficulty,
                            "tags": existing.meta.tags,
                            "sources": existing.meta.sources,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!(
                        "problem already exists: {} ({}) [{}:{}]",
                        existing.id, existing.dir, resolved.platform, resolved.problem_key
                    );
                }
                return Ok(ExitCode::SUCCESS);
            }

            let slug = id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&resolved.suggested_slug);
            let final_title = title
                .as_deref()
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
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "already_exists": false,
                        "id": created.id,
                        "title": created.meta.title,
                        "path": created.dir,
                        "platform": resolved.platform,
                        "problem_key": resolved.problem_key,
                        "url": resolved.url,
                        "difficulty": created.meta.difficulty,
                        "tags": created.meta.tags,
                        "sources": created.meta.sources,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "created problem {} ({}) [{}:{}]",
                    created.id, created.dir, resolved.platform, resolved.problem_key
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn resolve_data_dir() -> Result<PathBuf, Fatal> {
    xcpc_sync::default_data_dir().ok_or_else(|| Fatal {
        code: "invalid_data_dir",
        message: "cannot determine XCPC data directory; set XCPC_DATA_DIR".to_owned(),
        human: Some("无法定位全局数据目录，请设置环境变量 XCPC_DATA_DIR。".to_owned()),
        exit_code: 2,
    })
}

fn plugin_summary_json(p: &xcpc_plugin::InstalledPlugin) -> serde_json::Value {
    json!({
        "id": p.manifest.id,
        "name": p.manifest.name,
        "version": p.manifest.version,
        "description": p.manifest.description,
        "origin": p.origin,
        "enabled": p.enabled,
        "pending_trust": p.pending_trust,
        "overrides_builtin": p.overrides_builtin,
        "has_network": p.has_network,
        "source_repo": p.source_repo,
        "capabilities": p.manifest.capabilities,
        "domains": p.manifest.permissions.domains,
        "has_ui": p.manifest.ui_entry.is_some(),
        "is_linked": p.is_linked,
        "link_target": p.link_target.as_ref().map(|d| d.display().to_string()),
        "last_error": p.last_error,
        "local_dir": p.local_dir.as_ref().map(|d| d.display().to_string()),
    })
}

fn format_plugin_origin(origin: xcpc_plugin::PluginOrigin) -> &'static str {
    match origin {
        xcpc_plugin::PluginOrigin::Builtin => "builtin",
        xcpc_plugin::PluginOrigin::LocalOverride => "local_override",
        xcpc_plugin::PluginOrigin::Local => "local",
    }
}

fn format_plugin_capability(cap: xcpc_plugin::PluginCapability) -> &'static str {
    match cap {
        xcpc_plugin::PluginCapability::OjSource => "oj_source",
        xcpc_plugin::PluginCapability::Tool => "tool",
        xcpc_plugin::PluginCapability::Commands => "commands",
        xcpc_plugin::PluginCapability::Importer => "importer",
        xcpc_plugin::PluginCapability::Exporter => "exporter",
        xcpc_plugin::PluginCapability::Credentials => "credentials",
        xcpc_plugin::PluginCapability::Template => "template",
        xcpc_plugin::PluginCapability::TrainingPack => "training_pack",
        xcpc_plugin::PluginCapability::InfoSource => "info_source",
        xcpc_plugin::PluginCapability::KnowledgePack => "knowledge_pack",
    }
}

fn plugin_command_is_mutating(action: &PluginCommand) -> bool {
    match action {
        PluginCommand::List | PluginCommand::Check { .. } | PluginCommand::Test { .. } => false,
        PluginCommand::Repo { action } => matches!(
            action,
            PluginRepoCommand::Add { .. } | PluginRepoCommand::Remove { .. }
        ),
        PluginCommand::Install { .. }
        | PluginCommand::Uninstall { .. }
        | PluginCommand::Enable { .. }
        | PluginCommand::Disable { .. }
        | PluginCommand::Trust { .. }
        | PluginCommand::Export { .. }
        | PluginCommand::Init { .. }
        | PluginCommand::Link { .. }
        | PluginCommand::Unlink { .. }
        | PluginCommand::Pack { .. }
        | PluginCommand::SyncWorkspace { .. } => true,
    }
}

fn run_plugin(cli: &Cli, action: &PluginCommand) -> Result<ExitCode, Fatal> {
    if cli.read_only && plugin_command_is_mutating(action) {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    match action {
        PluginCommand::List => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            let plugins = pm.list_plugins()?;
            if cli.json {
                let items: Vec<_> = plugins.iter().map(plugin_summary_json).collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugins": items,
                    }))
                    .expect("serializable")
                );
            } else {
                for p in &plugins {
                    let state = if p.enabled { "enabled" } else { "disabled" };
                    let caps = if p.manifest.capabilities.is_empty() {
                        "-".to_owned()
                    } else {
                        p.manifest
                            .capabilities
                            .iter()
                            .map(|c| format_plugin_capability(*c))
                            .collect::<Vec<_>>()
                            .join(",")
                    };
                    let domains = if p.manifest.permissions.domains.is_empty() {
                        "-".to_owned()
                    } else {
                        p.manifest.permissions.domains.join(",")
                    };
                    let trust_flag = if p.pending_trust {
                        "\t[pending-trust]"
                    } else {
                        ""
                    };
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}{}",
                        p.manifest.id,
                        p.manifest.version,
                        format_plugin_origin(p.origin),
                        state,
                        caps,
                        domains,
                        p.manifest.name,
                        trust_flag,
                    );
                    if let Some(ref err) = p.last_error {
                        println!("  last_error: {err}");
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Install { target } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            let candidate = std::path::Path::new(target);
            let installed = if candidate.exists() {
                if candidate.is_dir() {
                    pm.install_from_dir(candidate)?
                } else if candidate.is_file() {
                    pm.install_from_zip(candidate)?
                } else {
                    return Err(xcpc_plugin::PluginError::InvalidPackage(format!(
                        "plugin path is not a directory or file: {target}"
                    ))
                    .into());
                }
            } else if target.contains('/')
                || target.contains('\\')
                || target.starts_with('.')
                || target.ends_with(".zip")
            {
                return Err(xcpc_plugin::PluginError::InvalidPackage(format!(
                    "plugin path does not exist: {target}"
                ))
                .into());
            } else {
                pm.install_from_repos(target, &xcpc_plugin::UreqHttpClient::new())?
            };
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugin": plugin_summary_json(&installed),
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "installed plugin {} ({}) [{}]",
                    installed.manifest.id,
                    installed.manifest.version,
                    format_plugin_origin(installed.origin)
                );
                if installed.pending_trust {
                    println!(
                        "  pending trust: run `xcpc plugin trust {}` to allow execution",
                        installed.manifest.id
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Uninstall { id } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            let removed = pm.uninstall_plugin(id)?;
            if !removed {
                return Err(Fatal {
                    code: "PLUGIN_NOT_REMOVABLE",
                    message: format!(
                        "plugin '{id}' is not a locally installed or linked plugin (built-in plugins cannot be uninstalled)"
                    ),
                    human: Some(format!("插件「{id}」不是本地安装或链接的插件，无法卸载")),
                    exit_code: 2,
                });
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "uninstalled": true,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("uninstalled plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Enable { id } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            pm.set_enabled(id, true)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "enabled": true,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("enabled plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Disable { id } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            pm.set_enabled(id, false)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "enabled": false,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("disabled plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Trust { id } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            pm.trust_plugin(id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "trusted": true,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("trusted plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Export { id } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            let dest = pm.export_builtin_copy(id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "path": dest.display().to_string(),
                    }))
                    .expect("serializable")
                );
            } else {
                println!("exported plugin {id} to {}", dest.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Init { dir, kind, vite } => {
            let is_declarative = matches!(
                kind,
                PluginScaffoldKind::Template
                    | PluginScaffoldKind::TrainingPack
                    | PluginScaffoldKind::KnowledgePack
            );
            let use_vite = *vite && !is_declarative;
            let files: Vec<&str> = if use_vite {
                xcpc_plugin::init_plugin_scaffold_vite(dir, kind.into_scaffold_kind())?;
                match kind {
                    PluginScaffoldKind::Oj => vec![
                        "package.json",
                        "vite.config.ts",
                        "tsconfig.json",
                        ".gitignore",
                        "manifest.toml",
                        "src/index.ts",
                    ],
                    PluginScaffoldKind::Tool => vec![
                        "package.json",
                        "vite.config.ts",
                        "tsconfig.json",
                        ".gitignore",
                        "manifest.toml",
                        "index.html",
                        "src/index.ts",
                        "src/main.ts",
                        "src/style.css",
                    ],
                    PluginScaffoldKind::InfoSource => vec![
                        "package.json",
                        "vite.config.ts",
                        "tsconfig.json",
                        ".gitignore",
                        "manifest.toml",
                        "src/index.ts",
                    ],
                    PluginScaffoldKind::Template
                    | PluginScaffoldKind::TrainingPack
                    | PluginScaffoldKind::KnowledgePack => {
                        unreachable!()
                    }
                }
            } else {
                xcpc_plugin::init_plugin_scaffold(dir, kind.into_scaffold_kind())?;
                match kind {
                    PluginScaffoldKind::Oj => vec!["manifest.toml", "index.js"],
                    PluginScaffoldKind::Tool => vec!["manifest.toml", "index.js", "ui.html"],
                    PluginScaffoldKind::Template => {
                        vec!["manifest.toml", "templates/sample.typ", "assets/badge.svg"]
                    }
                    PluginScaffoldKind::TrainingPack => vec![
                        "manifest.toml",
                        "trees/starter.toml",
                        "achievements/starter.toml",
                    ],
                    PluginScaffoldKind::InfoSource => {
                        vec!["manifest.toml", "nav/starter.toml", "README.md"]
                    }
                    PluginScaffoldKind::KnowledgePack => vec![
                        "manifest.toml",
                        "pack/pack.toml",
                        "pack/LICENSE",
                        "pack/docs/index.md",
                    ],
                }
            };
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "dir": dir.display().to_string(),
                        "kind": kind.as_str(),
                        "vite": use_vite,
                        "files": files,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "scaffolded {} plugin{} in {}",
                    kind.as_str(),
                    if use_vite { " (vite)" } else { "" },
                    dir.display()
                );
                for f in files {
                    println!("  {f}");
                }
                if use_vite {
                    println!("\nNext steps:");
                    println!("  cd {}", dir.display());
                    println!("  npm install");
                    println!("  npm run build");
                    println!("  xcpc plugin check dist");
                    println!("  xcpc plugin link dist");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Link { dir } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            let linked = pm.link_plugin_dir(dir)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugin": plugin_summary_json(&linked),
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "linked plugin {} -> {}",
                    linked.manifest.id,
                    linked
                        .link_target
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| dir.display().to_string())
                );
                if linked.pending_trust {
                    println!(
                        "  pending trust: run `xcpc plugin trust {}` to allow execution",
                        linked.manifest.id
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Unlink { id } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            let removed = pm.unlink_plugin(id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "removed": removed,
                    }))
                    .expect("serializable")
                );
            } else if removed {
                println!("unlinked plugin {id}");
            } else {
                println!("plugin {id} was not linked");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Check { dir } => {
            let report = xcpc_plugin::check_plugin_dir(dir);
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serializable")
                );
            } else if report.ok {
                println!(
                    "ok: plugin {} ({}) — exports: [{}]{}",
                    report.plugin_id.as_deref().unwrap_or("?"),
                    report.version.as_deref().unwrap_or("?"),
                    report.exports.join(", "),
                    if report.has_ui { " + ui.html" } else { "" }
                );
            } else {
                eprintln!(
                    "check failed for {} ({} issue(s)):",
                    dir.display(),
                    report.issues.len()
                );
                for issue in &report.issues {
                    eprintln!("  [{}] {}: {}", issue.severity, issue.code, issue.message);
                }
            }
            if report.ok {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
        PluginCommand::Pack { dir, output } => {
            let report = xcpc_plugin::pack_plugin_dir(dir, output.as_deref())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugin_id": report.plugin_id,
                        "version": report.version,
                        "output_path": report.output_path.display().to_string(),
                        "sha256": report.sha256,
                        "size_bytes": report.size_bytes,
                        "files": report.files,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "packed {} ({}) -> {} ({} bytes)",
                    report.plugin_id,
                    report.version,
                    report.output_path.display(),
                    report.size_bytes
                );
                println!("  sha256: {}", report.sha256);
                println!("  files:  {}", report.files.join(", "));
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Test { dir, action, args } => {
            let manifest = xcpc_plugin::PluginManifest::from_file(&dir.join("manifest.toml"))?;
            let (resolved_action, resolved_args) = match action {
                Some(a) => (a.clone(), args.clone().unwrap_or_default()),
                None => {
                    let is_tool_only = manifest.has_capability(xcpc_plugin::PluginCapability::Tool)
                        && !manifest.has_capability(xcpc_plugin::PluginCapability::OjSource);
                    if is_tool_only {
                        let first_tool = manifest
                            .tools
                            .first()
                            .map(|t| t.id.as_str())
                            .unwrap_or("hello");
                        let default_args =
                            serde_json::to_string(&json!([first_tool, {}])).expect("serializable");
                        ("runTool".to_owned(), args.clone().unwrap_or(default_args))
                    } else {
                        (
                            "verify".to_owned(),
                            args.clone()
                                .unwrap_or_else(|| r#"{"handle":"test"}"#.to_owned()),
                        )
                    }
                }
            };
            let ws_bridge = open_workspace(cli)
                .ok()
                .map(|ws| Arc::new(xcpc_plugin::StorageWorkspaceBridge::new(ws)));
            let ws_reader: Option<Arc<dyn xcpc_plugin::WorkspaceReader>> = ws_bridge
                .as_ref()
                .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceReader>);
            let ws_writer: Option<Arc<dyn xcpc_plugin::WorkspaceWriter>> = if cli.read_only {
                None
            } else {
                ws_bridge
                    .as_ref()
                    .map(|b| Arc::clone(b) as Arc<dyn xcpc_plugin::WorkspaceWriter>)
            };
            let report = xcpc_plugin::test_plugin_dir_with_writer(
                dir,
                &resolved_action,
                &resolved_args,
                Arc::new(xcpc_plugin::UreqHttpClient::new()),
                Arc::new(xcpc_plugin::SystemKeyringStore::new()),
                ws_reader,
                ws_writer,
            )?;
            if cli.json {
                let mut val = serde_json::to_value(&report).expect("serializable");
                val["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&val).expect("serializable")
                );
            } else {
                println!(
                    "plugin {} :: {} ({} ms)",
                    report.plugin_id, report.action, report.duration_ms
                );
                for log in &report.logs {
                    println!("  [{}] {}", log.level, log.message);
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report.result).expect("serializable")
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Repo { action } => {
            let pm = xcpc_plugin::PluginManager::new(resolve_data_dir()?);
            match action {
                PluginRepoCommand::List => {
                    let repos = pm.list_repos()?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "repos": repos,
                            }))
                            .expect("serializable")
                        );
                    } else if repos.is_empty() {
                        println!("no plugin repositories configured");
                    } else {
                        for r in &repos {
                            if let Some(ref name) = r.name {
                                println!("{}\t{}", r.url, name);
                            } else {
                                println!("{}", r.url);
                            }
                        }
                    }
                    Ok(ExitCode::SUCCESS)
                }
                PluginRepoCommand::Catalog { query } => {
                    let catalog = pm.fetch_all_repo_catalogs(&xcpc_plugin::UreqHttpClient::new())?;
                    let needle = query
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_ascii_lowercase);
                    let filtered: Vec<_> = catalog
                        .plugins
                        .into_iter()
                        .filter(|item| match &needle {
                            None => true,
                            Some(q) => {
                                item.entry.id.to_ascii_lowercase().contains(q)
                                    || item.entry.name.to_ascii_lowercase().contains(q)
                                    || item.entry.description.to_ascii_lowercase().contains(q)
                            }
                        })
                        .collect();
                    if cli.json {
                        let items: Vec<_> = filtered
                            .iter()
                            .map(|item| {
                                json!({
                                    "repo_url": item.repo_url,
                                    "repo_name": item.repo_name,
                                    "id": item.entry.id,
                                    "name": item.entry.name,
                                    "version": item.entry.version,
                                    "description": item.entry.description,
                                    "download_url": item.entry.download_url,
                                    "sha256": item.entry.sha256,
                                    "capabilities": item.entry.capabilities,
                                    "has_ui": item.entry.has_ui,
                                    "official": item.entry.official,
                                    "permissions": item.entry.permissions,
                                })
                            })
                            .collect();
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "plugins": items,
                                "errors": catalog.errors,
                            }))
                            .expect("serializable")
                        );
                    } else {
                        if filtered.is_empty() {
                            println!("no plugins found in subscribed repositories");
                        } else {
                            for item in &filtered {
                                println!(
                                    "{}\t{}\t{}\t{}\t{}",
                                    item.entry.id,
                                    item.entry.version,
                                    item.repo_name,
                                    item.entry.name,
                                    item.entry.description
                                );
                            }
                        }
                        for err in &catalog.errors {
                            eprintln!(
                                "warning: failed to fetch repo {}: {}",
                                err.repo_url, err.error
                            );
                        }
                    }
                    Ok(ExitCode::SUCCESS)
                }
                PluginRepoCommand::Add { url, name } => {
                    pm.add_repo(url, name.clone())?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "url": url.trim(),
                                "name": name,
                            }))
                            .expect("serializable")
                        );
                    } else {
                        println!("added plugin repo {}", url.trim());
                    }
                    Ok(ExitCode::SUCCESS)
                }
                PluginRepoCommand::Remove { url } => {
                    let removed = pm.remove_repo(url)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "url": url,
                                "removed": removed,
                            }))
                            .expect("serializable")
                        );
                    } else if removed {
                        println!("removed plugin repo {url}");
                    } else {
                        println!("plugin repo not found: {url}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
            }
        }
        PluginCommand::SyncWorkspace { trust } => {
            let ws = open_workspace(cli)?;
            let data_dir = resolve_data_dir()?;
            let diff = xcpc_app::workspace_config::compute_missing_extensions(&ws, &data_dir)
                .map_err(|msg| Fatal {
                    code: "invalid_profile",
                    message: msg,
                    human: None,
                    exit_code: 2,
                })?;

            let pm = xcpc_plugin::PluginManager::new(data_dir);
            let mut added_repos = Vec::new();
            for repo in &diff.missing_repos {
                let name = (!repo.name.trim().is_empty()).then(|| repo.name.clone());
                pm.add_repo(&repo.url, name)?;
                added_repos.push(repo.url.clone());
            }

            let http = xcpc_plugin::UreqHttpClient::new();
            let mut installed = Vec::new();
            let mut trusted = Vec::new();
            let mut pending_trust = Vec::new();
            let mut failed: Vec<serde_json::Value> = Vec::new();

            for plugin in &diff.missing_plugins {
                match pm.install_from_repos(&plugin.id, &http) {
                    Ok(item) => {
                        let pid = item.manifest.id.clone();
                        if item.pending_trust {
                            if *trust {
                                pm.trust_plugin(&pid)?;
                                trusted.push(pid.clone());
                                if !plugin.enabled {
                                    let _ = pm.set_enabled(&pid, false);
                                }
                            } else {
                                pending_trust.push(pid.clone());
                            }
                        } else if !plugin.enabled {
                            let _ = pm.set_enabled(&pid, false);
                        }
                        installed.push(pid);
                    }
                    Err(e) => {
                        failed.push(json!({
                            "id": plugin.id,
                            "code": e.code(),
                            "message": e.to_string(),
                        }));
                    }
                }
            }

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": failed.is_empty(),
                        "active": diff.active,
                        "added_repos": added_repos,
                        "installed": installed,
                        "trusted": trusted,
                        "pending_trust": pending_trust,
                        "failed": failed,
                    }))
                    .expect("serializable")
                );
            } else if !diff.active {
                println!("Workspace does not have .xcpc/profile.toml.");
            } else if added_repos.is_empty() && diff.missing_plugins.is_empty() {
                println!("All workspace-declared extensions are already installed.");
            } else {
                for url in &added_repos {
                    println!("added repo: {url}");
                }
                for id in &installed {
                    println!("installed plugin: {id}");
                }
                for id in &trusted {
                    println!("trusted plugin: {id}");
                }
                if !pending_trust.is_empty() {
                    println!(
                        "pending trust (re-run with --trust or run `xcpc plugin trust <id>`): {}",
                        pending_trust.join(", ")
                    );
                }
                for f in &failed {
                    eprintln!(
                        "failed to install {}: {}",
                        f["id"].as_str().unwrap_or(""),
                        f["message"].as_str().unwrap_or("")
                    );
                }
            }
            if failed.is_empty() {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
    }
}

fn run_sync(
    cli: &Cli,
    action: Option<&SyncCommand>,
    platform: Option<&str>,
    full: bool,
) -> Result<ExitCode, Fatal> {
    if cli.read_only {
        let is_mutating = match action {
            None => true,
            Some(SyncCommand::Handle { handle, clear, .. }) => *clear || handle.is_some(),
        };
        if is_mutating {
            return Err(xcpc_storage::Error::ReadOnly.into());
        }
    }
    let data_dir = resolve_data_dir()?;
    match action {
        Some(SyncCommand::Handle {
            platform,
            handle,
            clear,
        }) => {
            let platform_norm = platform.trim().to_ascii_lowercase();
            if platform_norm.is_empty() {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "platform ID cannot be empty".to_owned(),
                    human: Some("平台 ID 不能为空。".to_owned()),
                    exit_code: 2,
                });
            }
            let mut config = xcpc_sync::SyncConfig::load(&data_dir)?;
            if *clear {
                config.set_handle(&platform_norm, "");
                config.save(&data_dir)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "platform": platform_norm,
                            "handle": serde_json::Value::Null,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("cleared handle for {platform_norm}");
                }
            } else if let Some(h) = handle {
                config.set_handle(&platform_norm, h);
                config.save(&data_dir)?;
                let saved = config.handle_for(&platform_norm).map(str::to_owned);
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "platform": platform_norm,
                            "handle": saved,
                        }))
                        .expect("serializable")
                    );
                } else if let Some(ref val) = saved {
                    println!("set {platform_norm} handle to {val}");
                } else {
                    println!("cleared handle for {platform_norm}");
                }
            } else {
                let current = config.handle_for(&platform_norm).map(str::to_owned);
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "platform": platform_norm,
                            "handle": current,
                        }))
                        .expect("serializable")
                    );
                } else if let Some(val) = current {
                    println!("{platform_norm}\t{val}");
                } else {
                    println!("{platform_norm}\t(not set)");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        None => {
            let engine = xcpc_sync::SyncEngine::default_for_data_dir(data_dir);
            let report = engine.sync(&xcpc_sync::SyncOptions {
                platform: platform.map(str::to_owned),
                full,
            })?;
            let all_ok = report.platforms.iter().all(|p| p.ok);
            if cli.json {
                let mut val = serde_json::to_value(&report).expect("serializable");
                val["ok"] = json!(all_ok);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&val).expect("serializable")
                );
            } else if report.platforms.is_empty() {
                println!(
                    "no enabled oj_source platforms with configured handles (synced_at: {})",
                    report.synced_at
                );
            } else {
                println!("synced at {}:", report.synced_at);
                for p in &report.platforms {
                    if p.ok {
                        println!(
                            "  [ok] {} ({}): submissions={} rating_history={} contests={} account={} summary={}",
                            p.platform,
                            p.handle,
                            p.submissions_synced,
                            p.rating_history_synced,
                            p.contests_synced,
                            p.account_synced,
                            p.summary_synced,
                        );
                    } else {
                        println!(
                            "  [error] {} ({}): {}",
                            p.platform,
                            p.handle,
                            p.error.as_deref().unwrap_or("sync failed")
                        );
                    }
                }
            }
            if all_ok {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
    }
}

fn run_training(cli: &Cli, action: &TrainingCommand) -> Result<ExitCode, Fatal> {
    match action {
        TrainingCommand::Status { problem_id, status } => {
            let ws = open_workspace(cli)?;
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let log_status = status.into_log_status();
            if let Some(board) = xcpc_domain::parse_board_problem_ref(problem_id) {
                let entry = TrainingLogEntry::for_problem(
                    xcpc_sync::now_rfc3339_utc(),
                    None,
                    Some(board.clone()),
                    log_status,
                );
                ws.append_training_log(&entry)?;
                let logs = ws.read_training_logs()?;
                let derived =
                    xcpc_domain::resolve_manual_status(&logs, "", std::slice::from_ref(&board))
                        .unwrap_or_default();
                let id = format!("board:{}", board.id);
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "problem_id": id,
                            "recorded": log_status,
                            "status": derived,
                            "at": entry.at,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("{id}\trecorded={log_status}\tstatus={derived}");
                }
                return Ok(ExitCode::SUCCESS);
            }
            let problem = ws.load_problem(problem_id)?;
            let entry = TrainingLogEntry::for_problem(
                xcpc_sync::now_rfc3339_utc(),
                Some(problem.id.clone()),
                problem.meta.sources.first().cloned(),
                log_status,
            );
            ws.append_training_log(&entry)?;

            let synced = match resolve_data_dir() {
                Ok(data_dir) => match xcpc_sync::SyncDb::open_read_only(&data_dir)? {
                    Some(db) => db.get_problem_sync_status(&problem.meta.sources)?,
                    None => SyncedProblemStatus::default(),
                },
                _ => SyncedProblemStatus::default(),
            };
            let derived =
                ws.derive_problem_training_status(&problem.id, &problem.meta.sources, synced)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "problem_id": problem.id,
                        "recorded": log_status,
                        "status": derived,
                        "synced": {
                            "ac": synced.ac,
                            "attempted": synced.attempted,
                        },
                        "at": entry.at,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "{}\trecorded={}\tstatus={}",
                    problem.id, log_status, derived
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Dashboard {
            window,
            year,
            min_difficulty,
        } => {
            let data_dir = resolve_data_dir()?;
            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let config = xcpc_sync::SyncConfig::load(&data_dir)?;
            let ws = open_workspace_optional(cli)?;
            let query = xcpc_sync::TrainingDashboardQuery {
                window: window.into_time_window(),
                heatmap_year: *year,
                tag_min_difficulty: level(*min_difficulty),
                platform: None,
                now_unix: None,
            };
            let resolver = xcpc_sync::DifficultyResolver::from_data_dir(&data_dir);
            let dashboard = xcpc_sync::compute_training_dashboard_with_resolver(
                &db,
                &config,
                ws.as_ref(),
                &query,
                &resolver,
            )?;

            if cli.json {
                let mut value = serde_json::to_value(&dashboard).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_training_dashboard(&dashboard);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Contests { platform, all } => {
            let data_dir = resolve_data_dir()?;
            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let query = xcpc_sync::ContestsQuery {
                platform: platform.clone(),
                include_finished: *all,
                now_unix: None,
            };
            let contests = xcpc_sync::query_contests(&db, &query)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "count": contests.len(),
                        "contests": contests,
                    }))
                    .expect("serializable")
                );
            } else {
                print_training_contests(&contests);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Submissions {
            by_problem,
            unsolved,
            platform,
            verdict,
            min_difficulty,
            max_difficulty,
            tag,
            search,
            limit,
            offset,
        } => {
            let data_dir = resolve_data_dir()?;
            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let resolver = xcpc_sync::DifficultyResolver::from_data_dir(&data_dir);
            let ws = open_workspace_optional(cli)?;
            let query = xcpc_sync::SubmissionsQuery {
                by_problem: *by_problem,
                platform: platform.clone(),
                problem_key: None,
                verdict: verdict.clone(),
                unsolved_only: *unsolved,
                min_difficulty: level(*min_difficulty),
                max_difficulty: level(*max_difficulty),
                tag: tag.clone(),
                search: search.clone(),
                limit: *limit,
                offset: *offset,
            };
            let page =
                xcpc_sync::query_submissions_with_resolver(&db, ws.as_ref(), &query, &resolver)?;

            if cli.json {
                let mut value = serde_json::to_value(&page).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_training_submissions(&page, *by_problem);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Log {
            problem,
            title,
            status,
            difficulty,
            tags,
            platform,
            url,
            at,
            note,
        } => {
            let ws = open_workspace(cli)?;
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let data_dir = resolve_data_dir()?;
            let cleaned_tags: Vec<String> = tags
                .iter()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            let req = xcpc_sync::ManualLogRequest {
                problem_id: problem.clone(),
                title: title.clone(),
                url: url.clone(),
                platform: platform.clone(),
                difficulty: level(*difficulty),
                tags: cleaned_tags,
                status: status.into_log_status(),
                at: at.clone(),
                note: note.clone(),
                ..Default::default()
            };
            let res = xcpc_sync::log_training_record(&ws, &data_dir, None, &req)?;
            if cli.json {
                let mut value = serde_json::to_value(&res).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                let label = res
                    .entry
                    .title
                    .as_deref()
                    .or(res.entry.problem_id.as_deref())
                    .or(res.entry.url.as_deref())
                    .unwrap_or("(untitled)");
                let lib = res
                    .library_problem_id
                    .as_deref()
                    .map(|id| format!("\tlibrary_problem_id={id}"))
                    .unwrap_or_default();
                println!(
                    "{}\tstatus={}\tat={}{}",
                    label, res.entry.status, res.entry.at, lib
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Progression { preset } => {
            let data_dir = resolve_data_dir()?;
            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let ws = open_workspace_optional(cli)?;
            let (plugin_presets, plugin_overlays, plugin_sheets) =
                xcpc_sync::load_plugin_progression_packs(&data_dir);
            let difficulty_resolver = Some(xcpc_sync::DifficultyResolver::from_data_dir(&data_dir));
            let opts = xcpc_sync::ProgressionOptions {
                preset_override: preset
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                workspace_key: Some(xcpc_sync::progression_workspace_key(ws.as_ref())),
                plugin_presets,
                plugin_overlays,
                plugin_sheets,
                tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
                now_unix: Some(xcpc_sync::current_unix_secs()),
                verified_snippets_override: None,
                difficulty_resolver,
                ..Default::default()
            };
            let progression = xcpc_sync::compute_progression(&db, ws.as_ref(), &opts)?;

            if cli.json {
                let mut value = serde_json::to_value(&progression).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_training_progression(&progression);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::SkillSet { node_id, status } => {
            let ws = open_workspace(cli)?;
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let node_id = node_id.trim();
            if node_id.is_empty() {
                return Err(Fatal {
                    code: "invalid",
                    message: "skill node ID cannot be empty".to_owned(),
                    human: None,
                    exit_code: 2,
                });
            }
            let data_dir = resolve_data_dir()?;
            let (plugin_presets, plugin_overlays, plugin_sheets) =
                xcpc_sync::load_plugin_progression_packs(&data_dir);
            let ws_config = xcpc_sync::read_progression_config(&ws)?;
            let resolved = xcpc_sync::resolve_progression_definitions(
                None,
                &plugin_presets,
                &plugin_overlays,
                &ws_config,
            )?;
            let known_node = resolved.tree.nodes.iter().any(|n| n.id == node_id)
                || plugin_presets
                    .iter()
                    .any(|p| p.tree.nodes.iter().any(|n| n.id == node_id));
            if !known_node {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("unknown skill node '{node_id}' in active skill tree"),
                    human: None,
                    exit_code: 2,
                });
            }
            let manual_status = status.into_manual_status();
            xcpc_sync::set_skill_node_manual_status(&ws, node_id, manual_status)?;

            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let difficulty_resolver = Some(xcpc_sync::DifficultyResolver::from_data_dir(&data_dir));
            let opts = xcpc_sync::ProgressionOptions {
                preset_override: None,
                workspace_key: Some(xcpc_sync::progression_workspace_key(Some(&ws))),
                plugin_presets,
                plugin_overlays,
                plugin_sheets,
                tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
                now_unix: Some(xcpc_sync::current_unix_secs()),
                verified_snippets_override: None,
                difficulty_resolver,
                ..Default::default()
            };
            let progression = xcpc_sync::compute_progression(&db, Some(&ws), &opts)?;
            let updated_node = progression.nodes.iter().find(|n| n.id == node_id).cloned();

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "node_id": node_id,
                        "status": manual_status.to_string(),
                        "node": updated_node,
                        "progression": progression,
                    }))
                    .expect("serializable")
                );
            } else if let Some(node) = updated_node {
                let suffix = if node.self_assessed {
                    " (self-assessed)"
                } else {
                    ""
                };
                println!(
                    "{}\tmanual={}\tlevel={}{}",
                    node.id, manual_status, node.level, suffix
                );
            } else {
                println!("{node_id}\tmanual={manual_status}");
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::DomainSet { domain_id, status } => {
            let ws = open_workspace(cli)?;
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let domain_id = domain_id.trim();
            if domain_id.is_empty() {
                return Err(Fatal {
                    code: "invalid",
                    message: "skill domain ID cannot be empty".to_owned(),
                    human: None,
                    exit_code: 2,
                });
            }
            let data_dir = resolve_data_dir()?;
            let (plugin_presets, plugin_overlays, plugin_sheets) =
                xcpc_sync::load_plugin_progression_packs(&data_dir);
            let ws_config = xcpc_sync::read_progression_config(&ws)?;
            let resolved = xcpc_sync::resolve_progression_definitions(
                None,
                &plugin_presets,
                &plugin_overlays,
                &ws_config,
            )?;
            if !resolved.tree.domains.iter().any(|d| d.id == domain_id) {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("unknown skill domain '{domain_id}' in active skill tree"),
                    human: None,
                    exit_code: 2,
                });
            }
            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let difficulty_resolver = Some(xcpc_sync::DifficultyResolver::from_data_dir(&data_dir));
            let opts = xcpc_sync::ProgressionOptions {
                preset_override: None,
                workspace_key: Some(xcpc_sync::progression_workspace_key(Some(&ws))),
                plugin_presets,
                plugin_overlays,
                plugin_sheets,
                tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
                now_unix: Some(xcpc_sync::current_unix_secs()),
                verified_snippets_override: None,
                difficulty_resolver,
                ..Default::default()
            };
            let manual_status = status.into_manual_status();
            let current_nodes = if manual_status == xcpc_domain::SkillManualStatus::Proficient {
                Some(xcpc_sync::compute_progression(&db, Some(&ws), &opts)?.nodes)
            } else {
                None
            };
            let (_states, affected) = xcpc_sync::set_domain_skill_status(
                &ws,
                &resolved.tree,
                current_nodes.as_deref(),
                domain_id,
                manual_status,
            )?;
            let progression = xcpc_sync::compute_progression(&db, Some(&ws), &opts)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "domain_id": domain_id,
                        "status": manual_status.to_string(),
                        "affected_nodes": affected,
                        "progression": progression,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "{domain_id}\tmanual={manual_status}\taffected={}",
                    affected.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingCommand::Sheets { action } => run_training_sheets(cli, action),
        TrainingCommand::Difficulty { clear, args } => {
            let ws = open_workspace(cli)?;
            let (difficulty, keys) = parse_difficulty_args(*clear, args)?;
            ws.set_training_difficulty(keys, difficulty)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &json!({ "ok": true, "keys": keys, "difficulty": difficulty })
                    )
                    .expect("serializable")
                );
            } else {
                let label = difficulty.map_or("cleared", Difficulty::label_en);
                println!("{label}: {}", keys.join(", "));
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// Parses `<LEVEL> <ID>...` (or `--clear <ID>...`) for the difficulty commands.
fn parse_difficulty_args(
    clear: bool,
    args: &[String],
) -> Result<(Option<Difficulty>, &[String]), Fatal> {
    if clear {
        return Ok((None, args));
    }
    let level = args.first().and_then(|a| a.trim().parse::<i64>().ok());
    match (level.and_then(Difficulty::from_level), args.len() >= 2) {
        (Some(d), true) => Ok((Some(d), &args[1..])),
        _ => Err(Fatal {
            code: "invalid_arguments",
            message: "expected `<1-5> <ID>...` (or `--clear <ID>...`)".to_owned(),
            human: Some(
                "请提供难度（1 很简单 … 5 很难）和至少一个题目（或使用 `--clear <ID>...` 清除难度）。"
                    .to_owned(),
            ),
            exit_code: 2,
        }),
    }
}

/// A CLI difficulty level (`1..=5`, already range-checked by clap).
fn level(v: Option<u8>) -> Option<Difficulty> {
    v.and_then(|v| Difficulty::from_level(i64::from(v)))
}

fn run_training_sheets(cli: &Cli, action: &TrainingSheetsCommand) -> Result<ExitCode, Fatal> {
    match action {
        TrainingSheetsCommand::List => {
            let data_dir = resolve_data_dir()?;
            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let ws = open_workspace_optional(cli)?;
            let (plugin_presets, plugin_overlays, plugin_sheets) =
                xcpc_sync::load_plugin_progression_packs(&data_dir);
            let opts = xcpc_sync::ProgressionOptions {
                preset_override: None,
                workspace_key: Some(xcpc_sync::progression_workspace_key(ws.as_ref())),
                plugin_presets,
                plugin_overlays,
                plugin_sheets,
                tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
                now_unix: Some(xcpc_sync::current_unix_secs()),
                verified_snippets_override: None,
                difficulty_resolver: None,
                ..Default::default()
            };
            let progression = xcpc_sync::compute_progression(&db, ws.as_ref(), &opts)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "count": progression.sheets.len(),
                        "sheets": progression.sheets,
                    }))
                    .expect("serializable")
                );
            } else {
                print_problem_sheets_list(&progression.sheets);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingSheetsCommand::Show { sheet_id } => {
            let data_dir = resolve_data_dir()?;
            let db = xcpc_sync::SyncDb::open_read_only_or_empty(&data_dir)?;
            let ws = open_workspace_optional(cli)?;
            let (plugin_presets, plugin_overlays, plugin_sheets) =
                xcpc_sync::load_plugin_progression_packs(&data_dir);
            let opts = xcpc_sync::ProgressionOptions {
                preset_override: None,
                workspace_key: Some(xcpc_sync::progression_workspace_key(ws.as_ref())),
                plugin_presets,
                plugin_overlays,
                plugin_sheets,
                tz_offset_secs: Some(xcpc_sync::local_tz_offset_secs()),
                now_unix: Some(xcpc_sync::current_unix_secs()),
                verified_snippets_override: None,
                difficulty_resolver: None,
                ..Default::default()
            };
            let progression = xcpc_sync::compute_progression(&db, ws.as_ref(), &opts)?;
            let target = sheet_id.trim();
            let Some(sheet) = progression.sheets.into_iter().find(|s| s.id == target) else {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("problem sheet '{target}' not found"),
                    human: None,
                    exit_code: 2,
                });
            };
            if cli.json {
                let mut value = serde_json::to_value(&sheet).expect("serializable");
                value["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_problem_sheet_detail(&sheet);
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingSheetsCommand::Create {
            id,
            name,
            name_en,
            description,
        } => {
            let ws = open_workspace(cli)?;
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let localized_name = match name_en.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(en) => xcpc_domain::LocalizedText::bilingual(name.trim(), en),
                None => xcpc_domain::LocalizedText::Plain(name.trim().to_owned()),
            };
            let localized_desc = description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| xcpc_domain::LocalizedText::Plain(s.to_owned()));
            let created =
                xcpc_sync::create_workspace_sheet(&ws, id.trim(), localized_name, localized_desc)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "sheet": created,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "created workspace problem sheet '{}' ({})",
                    created.id,
                    created.name.resolve("en")
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        TrainingSheetsCommand::AddItem {
            sheet_id,
            section_id,
            platform,
            problem_key,
            problem_id,
            title,
            url,
            optional,
            note,
        } => {
            let ws = open_workspace(cli)?;
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let item = xcpc_domain::ProblemSheetItemDef {
                platform: platform
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                problem_key: problem_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                problem_id: problem_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                title: title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                url: url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                rating: None,
                required: !*optional,
                note: note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| xcpc_domain::LocalizedText::Plain(s.to_owned())),
            };
            let sheet_id = sheet_id.trim();
            let section_id = section_id.trim();
            if let Some(existing) = xcpc_sync::read_workspace_sheet(&ws, sheet_id)?
                && !existing.sections.iter().any(|s| s.id == section_id)
            {
                xcpc_sync::upsert_workspace_sheet_section(
                    &ws,
                    sheet_id,
                    xcpc_domain::ProblemSheetSectionDef {
                        id: section_id.to_owned(),
                        name: xcpc_domain::LocalizedText::Plain(section_id.to_owned()),
                        description: None,
                        skill_nodes: Vec::new(),
                        items: Vec::new(),
                    },
                )?;
            }
            let updated = xcpc_sync::add_workspace_sheet_item(&ws, sheet_id, section_id, item)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "sheet": updated,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "added item to '{}/{}' (sections={})",
                    updated.id,
                    section_id.trim(),
                    updated.sections.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn sheet_source_label(source: xcpc_domain::SheetSourceKind) -> &'static str {
    match source {
        xcpc_domain::SheetSourceKind::Builtin => "builtin",
        xcpc_domain::SheetSourceKind::Plugin => "plugin",
        xcpc_domain::SheetSourceKind::Workspace => "workspace",
    }
}

fn print_training_progression(p: &xcpc_sync::TrainingProgression) {
    println!(
        "Training Progression (preset={}: {})",
        p.active_preset_id,
        p.active_preset_name.resolve("en")
    );
    if let Some(notice) = &p.fallback_notice {
        println!("Notice: {}", notice.resolve("en"));
    }
    let s = &p.tree_summary;
    println!(
        "\nSkill Tree: {}/{} lit (proficient={}, familiar={}, novice={}, learning={}, snippets={})",
        s.lit_nodes,
        s.total_nodes,
        s.proficient_nodes,
        s.familiar_nodes,
        s.novice_nodes,
        s.learning_nodes,
        s.verified_snippets_total,
    );
    for d in &p.domains {
        println!(
            "  {:<10} {:<24} {}/{} lit (proficient={}, solves={}, snippets={})",
            d.id,
            d.name.resolve("en"),
            d.lit_nodes,
            d.total_nodes,
            d.proficient_nodes,
            d.unique_solves,
            d.verified_snippets,
        );
    }
    if !p.recommended_problems.is_empty() {
        println!("\nRecommended Problems:");
        for rp in &p.recommended_problems {
            let tag = if rp.required { "required" } else { "optional" };
            let reason = match rp.reason {
                xcpc_sync::RecommendationReason::InProgress => {
                    format!("in progress, {}% proficiency", rp.proficiency)
                }
                xcpc_sync::RecommendationReason::Ready => "prerequisites ready".to_owned(),
            };
            println!(
                "  [{}/{}] {} ({}) - {} ({})",
                rp.domain_id, rp.node_id, rp.title, tag, reason, rp.sheet_id,
            );
        }
    } else if !p.recommended_next_ids.is_empty() {
        println!(
            "\nRecommended Next: {}",
            p.recommended_next_ids
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !p.sheets.is_empty() {
        println!("\nProblem Sheets:");
        for sh in &p.sheets {
            let attr = sh
                .attribution
                .as_ref()
                .map(|a| match &a.license {
                    Some(lic) => format!("  by {} ({lic})", a.author),
                    None => format!("  by {}", a.author),
                })
                .unwrap_or_default();
            println!(
                "  {:<22} [{}] {}/{} items ({}/{} sections){}",
                sh.id,
                sheet_source_label(sh.source),
                sh.solved_items,
                sh.total_items,
                sh.completed_sections,
                sh.total_sections,
                attr,
            );
        }
    }
    let a = &p.achievement_summary;
    println!(
        "\nAchievements: {}/{} unlocked (tiers {}/{}, unread={})",
        a.unlocked_count, a.total_count, a.earned_tiers, a.total_tiers, a.unread_count,
    );
    for ach in &p.achievements {
        if ach.unlocked {
            let date = ach.unlocked_date.as_deref().unwrap_or("-");
            let trigger = ach
                .trigger_label
                .as_deref()
                .map(|t| format!(" [{t}]"))
                .unwrap_or_default();
            println!(
                "  [T{}/{}] {:<20} {} ({}){}",
                ach.current_tier,
                ach.max_tier,
                ach.id,
                ach.title.resolve("en"),
                date,
                trigger
            );
        }
    }
}

fn print_problem_sheets_list(sheets: &[xcpc_sync::ProblemSheetState]) {
    if sheets.is_empty() {
        println!("No active problem sheets.");
        return;
    }
    println!("Problem Sheets ({}):", sheets.len());
    for sh in sheets {
        let attr = sh
            .attribution
            .as_ref()
            .map(|a| match &a.license {
                Some(lic) => format!("  [{} / {lic}]", a.author),
                None => format!("  [{}]", a.author),
            })
            .unwrap_or_default();
        println!(
            "  {:<22} {:<9} {:<28} {}/{} items (req {}/{}, sections {}/{}){}",
            sh.id,
            sheet_source_label(sh.source),
            sh.name.resolve("en"),
            sh.solved_items,
            sh.total_items,
            sh.solved_required_items,
            sh.required_items,
            sh.completed_sections,
            sh.total_sections,
            attr,
        );
    }
}

fn print_problem_sheet_detail(sh: &xcpc_sync::ProblemSheetState) {
    println!(
        "{} ({}) [{}]",
        sh.name.resolve("en"),
        sh.id,
        sheet_source_label(sh.source)
    );
    if let Some(desc) = &sh.description {
        let text = desc.resolve("en");
        if !text.is_empty() {
            println!("{text}");
        }
    }
    println!(
        "Progress: {}/{} items solved (required {}/{}, sections {}/{})",
        sh.solved_items,
        sh.total_items,
        sh.solved_required_items,
        sh.required_items,
        sh.completed_sections,
        sh.total_sections,
    );
    for sec in &sh.sections {
        let nodes = if sec.skill_nodes.is_empty() {
            String::new()
        } else {
            format!("  [nodes: {}]", sec.skill_nodes.join(", "))
        };
        println!(
            "\n## {} ({})  {}/{} ({}%){}",
            sec.name.resolve("en"),
            sec.id,
            sec.solved_items,
            sec.total_items,
            sec.proficiency,
            nodes,
        );
        for item in &sec.items {
            let mark = if item.solved { "x" } else { " " };
            let req = if item.required { "" } else { " [optional]" };
            let oj = if item.solved_by_oj { " (OJ)" } else { "" };
            let url = item
                .url
                .as_deref()
                .map(|u| format!("  {u}"))
                .unwrap_or_default();
            println!("  [{mark}] {}{}{}{}", item.title, req, oj, url);
        }
    }
    if let Some(attr) = &sh.attribution {
        println!("\nAttribution:");
        println!("  Author:  {}", attr.author);
        if let Some(lic) = &attr.license {
            println!("  License: {lic}");
        }
        if let Some(src) = &attr.source_url {
            println!("  Source:  {src}");
        }
        if let Some(home) = &attr.homepage_url {
            println!("  Home:    {home}");
        }
        if let Some(notice) = &attr.notice {
            let text = notice.resolve("en");
            if !text.is_empty() {
                println!("  Notice:  {text}");
            }
        }
    }
}

fn print_training_dashboard(d: &xcpc_sync::TrainingDashboard) {
    let synced = d.last_synced_at.as_deref().unwrap_or("never");
    println!(
        "Training Dashboard (window={}, heatmap={}, last_sync={})",
        d.window, d.heatmap_year, synced
    );

    if !d.accounts.is_empty() {
        println!("\nAccounts:");
        for acc in &d.accounts {
            let rating_str = match (acc.rating, acc.max_rating) {
                (Some(r), Some(m)) if m != r => format!("{r} (max {m})"),
                (Some(r), _) => format!("{r}"),
                (None, _) => "-".to_owned(),
            };
            let rank_str = acc
                .rank
                .as_deref()
                .map(|r| format!(" [{r}]"))
                .unwrap_or_default();
            println!(
                "  {:<12} {:<16} rating={:<16} ac={:<6} sub={}{}",
                acc.platform,
                acc.handle,
                rating_str,
                acc.solved_count,
                acc.submission_count,
                rank_str
            );
        }
    }

    let k = &d.kpi;
    println!("\nSummary:");
    println!(
        "  Today: {} AC / {} sub | Week: {} AC / {} sub | Month: {} AC / {} sub",
        k.today_ac,
        k.today_submissions,
        k.week_ac,
        k.week_submissions,
        k.month_ac,
        k.month_submissions
    );
    println!(
        "  Window ({}): {} AC / {} sub | Total: {} AC / {} sub",
        d.window, k.window_ac, k.window_submissions, k.total_ac, k.total_submissions
    );
    println!(
        "  Streak: {}d (longest {}d) | Unsolved attempted: {} | Library backlog: {} todo, {} attempted",
        k.streak_days,
        k.longest_streak_days,
        k.unsolved_attempted_count,
        k.library_todo_count,
        k.library_attempted_count
    );

    let dist = &d.difficulty_distribution;
    let mut levels: Vec<String> = Difficulty::ALL
        .into_iter()
        .filter(|l| dist.levels[l.index()] > 0)
        .map(|l| format!("{}={}", l.label_en(), dist.levels[l.index()]))
        .collect();
    if dist.unrated > 0 {
        levels.push(format!("Unrated={}", dist.unrated));
    }
    if !levels.is_empty() {
        println!("\nDifficulty:");
        println!("  {}", levels.join(", "));
    }

    if !d.tag_distribution.is_empty() {
        println!("\nTop Tags:");
        for t in d.tag_distribution.iter().take(10) {
            println!("  {:<24} {}", t.tag, t.ac_count);
        }
    }
}

fn print_training_contests(contests: &[xcpc_sync::ContestCalendarItem]) {
    if contests.is_empty() {
        println!("no contests found");
        return;
    }
    for c in contests {
        let start = xcpc_sync::unix_secs_to_rfc3339_utc(c.start_time);
        let dur_min = c.duration_sec.max(0) / 60;
        let dur = if dur_min % 60 == 0 {
            format!("{}h", dur_min / 60)
        } else {
            format!("{}h{}m", dur_min / 60, dur_min % 60)
        };
        let url = c.url.as_deref().unwrap_or("");
        println!(
            "{:<9} {:<11} {} ({:<6}) {}\t{}",
            c.status, c.platform, start, dur, c.name, url
        );
    }
}

fn print_training_submissions(page: &xcpc_sync::SubmissionsPage, by_problem: bool) {
    if page.items.is_empty() {
        println!("no submissions found (total=0)");
        return;
    }
    let from = page.offset + 1;
    let to = page.offset + page.items.len();
    println!("showing {from}-{to} of {}", page.total);
    for row in &page.items {
        let ts = xcpc_sync::unix_secs_to_rfc3339_utc(row.submitted_at);
        let rating = row
            .difficulty
            .map_or_else(|| "-".to_owned(), |d| d.level().to_string());
        let title = row.problem_title.as_deref().unwrap_or("");
        let lib = row
            .library_problem_id
            .as_deref()
            .map(|id| format!(" [lib:{id}]"))
            .unwrap_or_default();
        if by_problem {
            let state = if row.solved { "SOLVED" } else { &row.verdict };
            println!(
                "{}  {:<10} {:<12} {:<5} {:<7} ({} tries) {}{}",
                ts, row.platform, row.problem_key, rating, state, row.attempt_count, title, lib
            );
        } else {
            println!(
                "{}  {:<10} {:<12} {:<5} {:<7} {}{}",
                ts, row.platform, row.problem_key, rating, row.verdict, title, lib
            );
        }
    }
}

fn run_template(cli: &Cli, action: &TemplateCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        TemplateCommand::List => {
            let engine = engine_with_plugins(&ws, &fonts(cli));
            let templates = publish::list_templates(&ws, &engine);
            let presets = xcpc_engine::list_presets();
            let default_tpl = ws
                .default_template()
                .unwrap_or_else(|| "olymp-classic".into());
            let default_editorial_tpl = ws.default_editorial_template();
            let workspace_options = ws.workspace_template_options();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "default": default_tpl,
                        "default_editorial": default_editorial_tpl,
                        "workspace_options": workspace_options,
                        "templates": templates,
                        "presets": presets,
                    }))
                    .expect("serializable")
                );
            } else {
                for tpl in &templates {
                    let is_def = tpl.id == default_tpl;
                    let is_ed = default_editorial_tpl.as_deref() == Some(tpl.id.as_str());
                    let mark = match (is_def, is_ed) {
                        (true, true) => "*E",
                        (true, false) => "* ",
                        (false, true) => " E",
                        (false, false) => "  ",
                    };
                    println!(
                        "{mark}\t{}\t{}\t{}\t{} field(s)",
                        tpl.id,
                        tpl.path,
                        tpl.name.resolve("zh-CN"),
                        tpl.schema.fields.len()
                    );
                }
                if !presets.is_empty() {
                    println!("\npresets:");
                    for p in &presets {
                        println!(
                            "  {}\t{}\t{}",
                            p.id,
                            p.name.resolve("zh-CN"),
                            p.description.resolve("zh-CN")
                        );
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Schema { name } => {
            let engine = engine_with_plugins(&ws, &fonts(cli));
            let info = if let Some((pid, tid)) = xcpc_domain::parse_plugin_template_ref(name) {
                publish::inspect_plugin_template(&engine, pid, tid)
            } else {
                publish::inspect_template(&ws, &engine, name)
            };
            let Some(info) = info else {
                return Err(xcpc_storage::Error::NotFound(format!("template {name:?}")).into());
            };
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "template": info,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("{} ({})", info.name.resolve("zh-CN"), info.id);
                if let Some(desc) = &info.description {
                    println!("{}", desc.resolve("zh-CN"));
                }
                for f in &info.schema.fields {
                    println!(
                        "  {}\t{:?}\t{:?}\t{}",
                        f.key,
                        f.scope,
                        f.field_type,
                        f.label.resolve("zh-CN")
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Add { preset, name } => {
            let rel = ws.install_preset_template(preset, name.as_deref())?;
            let id = name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(preset.as_str());
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "preset": preset,
                        "id": id,
                        "path": rel,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("installed preset {preset} -> {rel}");
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Fork { source, new_name } => {
            let rel = publish::fork_template(&ws, source, new_name)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                        "id": new_name,
                        "path": rel,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("forked template {source} -> {rel}");
            }
            Ok(ExitCode::SUCCESS)
        }
        TemplateCommand::Eject { target, name } => {
            let normalized = if target.trim().starts_with("plugin:") {
                target.trim().to_owned()
            } else {
                format!("plugin:{}", target.trim())
            };
            let Some((pid, tid)) = xcpc_domain::parse_plugin_template_ref(&normalized) else {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: format!(
                        "invalid plugin template reference '{target}' (expected plugin:<plugin_id>/<template_id>)"
                    ),
                    human: Some(format!(
                        "无效的插件模板引用「{target}」，请使用 `plugin:<plugin_id>/<template_id>` 格式。"
                    )),
                    exit_code: 2,
                });
            };
            let engine = engine_with_plugins(&ws, &fonts(cli));
            let (ejected_id, rel) =
                publish::eject_plugin_template(&ws, &engine, pid, tid, name.as_deref())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": normalized,
                        "id": ejected_id,
                        "path": rel,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("ejected template {normalized} -> {rel}");
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn run_contest(cli: &Cli, action: &ContestCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        ContestCommand::Compose {
            id,
            problems,
            name,
            location,
            date,
            author,
            language,
            template,
            cover,
            blank_pages,
            show_metadata,
        } => {
            let patch = ContestMetaPatch {
                name: name.clone(),
                location: location.clone().map_or(Patch::Keep, Patch::Set),
                date: date.clone().map_or(Patch::Keep, Patch::Set),
                author: author.clone().map_or(Patch::Keep, Patch::Set),
                language: language.map(Lang::into_language),
                template: template.clone().map_or(Patch::Keep, Patch::Set),
                show_metadata: *show_metadata,
                cover: cover.map_or(Patch::Keep, Patch::Set),
                blank_pages: *blank_pages,
                ..Default::default()
            };
            let has_patch = patch != ContestMetaPatch::default();
            let contest = ws.compose_contest(id, problems, has_patch.then_some(&patch))?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": contest.id,
                        "dir": contest.dir,
                        "meta": contest.meta,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "composed contest {} ({} problem(s))",
                    contest.id,
                    contest.meta.problems.len()
                );
                for item in &contest.meta.problems {
                    println!("  {}\t{}", item.label, item.id);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Override {
            contest,
            label,
            title,
            clear_title,
            time,
            clear_time,
            memory,
            clear_memory,
            input,
            clear_input,
            output,
            clear_output,
            show_metadata,
            clear_show_metadata,
        } => {
            let patch = OverridePatch {
                title: flag_patch(title.clone(), *clear_title),
                limits: LimitsPatch {
                    time: flag_patch(time.clone(), *clear_time),
                    memory: flag_patch(memory.clone(), *clear_memory),
                    input: flag_patch(input.clone(), *clear_input),
                    output: flag_patch(output.clone(), *clear_output),
                },
                show_metadata: flag_patch(*show_metadata, *clear_show_metadata),
                ..Default::default()
            };
            let updated = ws.set_override(contest, label, &patch)?;
            let item = updated.meta.problems.iter().find(|p| p.label == *label);
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": updated.id,
                        "label": label,
                        "item": item,
                        "meta": updated.meta,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("updated overrides for {} {}", updated.id, label);
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Freeze { id, stage, strict } => {
            let mut engine = engine_with_plugins(&ws, &fonts(cli));
            let check_stage = if *strict {
                xcpc_domain::CheckStage::Release
            } else {
                stage
                    .map(FreezeStage::into_stage)
                    .unwrap_or(xcpc_domain::CheckStage::Ready)
            };
            let outcome = publish::freeze_contest_with_stage(&ws, &mut engine, id, check_stage)?;
            let mut report = outcome.report;
            report.ok = outcome.frozen;
            let out = FreezeOutput {
                id: id.clone(),
                frozen: outcome.frozen,
                report,
                outputs: outcome.outputs,
            };
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).expect("serializable")
                );
            } else {
                print_report(&out.report, &out.outputs, Some((&ws, id.as_str())));
                if out.frozen {
                    println!("已定稿比赛「{}」", out.id);
                } else {
                    eprintln!("比赛「{}」未能定稿，请先修复上述错误。", out.id);
                }
            }
            if out.frozen {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
        ContestCommand::Unfreeze { id, yes } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let diffs = ws.unfreeze_diff(id)?;
            if !cli.json {
                if diffs.is_empty() {
                    println!("no differences between snapshot and problem library");
                } else {
                    println!(
                        "differences between snapshot and problem library ({} problem(s)):",
                        diffs.len()
                    );
                    for diff in &diffs {
                        let kinds = diff
                            .kinds
                            .iter()
                            .map(|k| format_diff_kind(*k))
                            .collect::<Vec<_>>()
                            .join(", ");
                        if diff.changed_files.is_empty() {
                            println!("  {} ({}): {}", diff.label, diff.problem_id, kinds);
                        } else {
                            println!(
                                "  {} ({}): {} [{}]",
                                diff.label,
                                diff.problem_id,
                                kinds,
                                diff.changed_files.join(", ")
                            );
                        }
                    }
                }
                let _ = std::io::stdout().flush();
            }

            if !*yes {
                confirm_or_fail(cli, "contest", id, ConfirmExpect::Exact(id))?;
            }

            let contest = ws.unfreeze_contest(id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": contest.id,
                        "frozen": contest.meta.frozen,
                        "diffs": diffs,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("unfrozen contest {}", contest.id);
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Archive { id } => {
            let meta = ws.set_contest_archived(id, true)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "archived": meta.archived,
                        "frozen": meta.frozen,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("archived contest {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Unarchive { id } => {
            let meta = ws.set_contest_archived(id, false)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "archived": meta.archived,
                        "frozen": meta.frozen,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("unarchived contest {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ContestCommand::Audit {
            id,
            markdown,
            fail_on,
            strict,
        } => {
            let fail_on_override = if *strict {
                Some(xcpc_domain::AuditFailOn::Warning)
            } else {
                fail_on.map(Into::into)
            };
            let report = views::audit_contest_with_lint(&ws, id, fail_on_override)?;
            let md_written = if let Some(path) = markdown {
                let md = xcpc_judge::render_contest_audit_markdown(&report);
                Some(write_explicit_file(&ws, path, md.as_bytes())?)
            } else {
                None
            };
            if cli.json {
                let mut value = serde_json::to_value(&report).expect("serializable");
                value["ok"] = json!(report.policy_result.passed);
                if let Some(ref p) = md_written {
                    value["markdown"] = json!(p);
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("serializable")
                );
            } else {
                print_contest_audit_report(&report, md_written.as_deref());
            }
            if report.policy_result.passed {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
        ContestCommand::VerifyExternal {
            id,
            path,
            auto_build,
            jobs,
            markdown,
        } => {
            if *auto_build && ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            let opts = xcpc_judge::ExternalRunOptions {
                auto_build: *auto_build,
                jobs: *jobs,
                ..Default::default()
            };
            let report =
                xcpc_judge::run_external_solutions_for_contest(&ws, id, path, &opts, None)?;
            let md_written = if let Some(md_path) = markdown {
                let md = xcpc_judge::render_external_contest_markdown(&report);
                Some(write_explicit_file(&ws, md_path, md.as_bytes())?)
            } else {
                None
            };
            let ok = report.unmatched.is_empty() && external_submissions_ok(&report.submissions);
            if cli.json {
                let mut value = serde_json::to_value(&report).expect("serializable");
                if let Some(ref p) = md_written {
                    value["markdown"] = json!(p);
                }
                return Ok(emit_json_outcome(ok, value));
            }
            print_external_contest_report(&report, md_written.as_deref());
            Ok(exit_code_for_ok(ok))
        }
    }
}

/// Resolves `path` to an absolute canonicalized path, handling relative paths, `..` traversal,
/// symlinks (including dangling symlinks), and non-existent trailing components.
fn resolve_path_for_containment(path: &std::path::Path) -> PathBuf {
    resolve_path_for_containment_depth(path, 0)
}

fn resolve_path_for_containment_depth(path: &std::path::Path, depth: u8) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };

    if depth < 40
        && let Ok(meta) = std::fs::symlink_metadata(&abs)
        && meta.file_type().is_symlink()
        && let Ok(target) = std::fs::read_link(&abs)
    {
        let next = if target.is_absolute() {
            target
        } else {
            abs.parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join(target)
        };
        return resolve_path_for_containment_depth(&next, depth + 1);
    }

    if let Ok(canon) = std::fs::canonicalize(&abs) {
        return canon;
    }

    let mut cur = abs.as_path();
    let mut tail: Vec<std::path::Component<'_>> = Vec::new();
    while let Some(parent) = cur.parent() {
        if let Some(comp) = cur.components().next_back() {
            tail.push(comp);
        }
        cur = parent;
        if let Ok(mut base) = std::fs::canonicalize(cur) {
            for comp in tail.into_iter().rev() {
                match comp {
                    std::path::Component::CurDir => {}
                    std::path::Component::ParentDir => {
                        base.pop();
                    }
                    std::path::Component::Normal(seg) => {
                        base.push(seg);
                    }
                    std::path::Component::RootDir | std::path::Component::Prefix(_) => {}
                }
            }
            return base;
        }
    }

    abs
}

/// Refuses writes targeting any path inside a read-only workspace (including via relative
/// traversal or symlinks), while allowing explicit paths outside the workspace.
pub(crate) fn reject_if_inside_read_only_workspace(
    ws: &Workspace,
    path: &std::path::Path,
) -> Result<(), Fatal> {
    if !ws.is_read_only() {
        return Ok(());
    }
    let canon_root = std::fs::canonicalize(ws.root()).unwrap_or_else(|_| ws.root().to_path_buf());
    let resolved = resolve_path_for_containment(path);
    if resolved == canon_root || resolved.starts_with(&canon_root) {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    Ok(())
}

/// Atomically writes bytes to an explicit user-specified path, creating parent directories if needed.
/// Refused when `ws` is read-only and `path` resolves inside the workspace root.
fn write_explicit_file(
    ws: &Workspace,
    path: &std::path::Path,
    bytes: &[u8],
) -> Result<String, Fatal> {
    reject_if_inside_read_only_workspace(ws, path)?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    xcpc_storage::write_atomic(path, bytes)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(path.display().to_string())
}

/// Writes to `explicit` (refused if inside a read-only workspace, allowed outside), else to
/// `default` in the workspace (atomic, sandboxed, refused when read-only).
fn write_output(
    ws: &Workspace,
    explicit: Option<&PathBuf>,
    default: &str,
    bytes: &[u8],
) -> Result<String, Fatal> {
    match explicit {
        Some(path) => write_explicit_file(ws, path, bytes),
        None => {
            ws.write(default, bytes)?;
            Ok(ws.root().join(default).display().to_string())
        }
    }
}

/// `contest`: the contest being checked, so a re-check hint carries `--contest` when that
/// contest overrides the problem's limits.
fn print_report(report: &Report, outputs: &[String], contest: Option<(&Workspace, &str)>) {
    for d in &report.diagnostics {
        eprintln!("{}", d.display());
        for hint in &d.hints {
            eprintln!("  提示：{hint}");
        }
        if matches!(
            d.code.as_deref(),
            Some("package_unverified" | "package_stale" | "package_failed")
        ) && let Some(slug) = d
            .file
            .as_deref()
            .and_then(|f| f.strip_prefix("problems/"))
            .and_then(|rest| rest.split('/').next())
            .filter(|s| !s.is_empty())
        {
            let in_contest = contest
                .filter(|(ws, cid)| {
                    matches!(
                        xcpc_judge::contest_limits_key(ws, slug, Some(cid)),
                        Ok(Some(_))
                    )
                })
                .map(|(_, cid)| format!(" --contest {cid}"))
                .unwrap_or_default();
            eprintln!("  提示：请先运行 `xcpc package build {slug} --strict{in_contest}`");
        }
    }
    if let Some(pages) = report.pages {
        eprintln!("{pages} page(s) in {} ms", report.compile_ms);
    }
    for p in &report.problems {
        eprintln!(
            "  {} {}: page {} ({} page(s))",
            p.label, p.id, p.first, p.count
        );
    }
    for path in outputs {
        eprintln!("wrote {path}");
    }
}

fn finish(cli: &Cli, out: Output) -> ExitCode {
    let ok = out.report.ok;
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&out).expect("serializable")
        );
    } else {
        print_report(&out.report, &out.outputs, None);
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn print_problem_detail(detail: &views::ProblemDetail) {
    println!("problem {}: {}", detail.id, detail.meta.title);
    println!("  dir: {}", detail.dir);
    println!("  meta_hash: {}", detail.meta_hash);
    if let Some(d) = detail.meta.difficulty {
        println!("  difficulty: {} ({})", d.level(), d.label_en());
    }
    if !detail.meta.tags.is_empty() {
        println!("  tags: {}", detail.meta.tags.join(", "));
    }
    if let Some(author) = &detail.meta.author {
        println!("  author: {author}");
    }
    if detail.meta.limits.time.is_some()
        || detail.meta.limits.memory.is_some()
        || detail.meta.limits.input.is_some()
        || detail.meta.limits.output.is_some()
    {
        println!(
            "  limits: time={} memory={} input={} output={}",
            detail.meta.limits.time.as_deref().unwrap_or("-"),
            detail.meta.limits.memory.as_deref().unwrap_or("-"),
            detail.meta.limits.input.as_deref().unwrap_or("stdin"),
            detail.meta.limits.output.as_deref().unwrap_or("stdout"),
        );
    }
    if !detail.meta.sources.is_empty() {
        let srcs = detail
            .meta
            .sources
            .iter()
            .map(|s| format!("{}:{}", s.platform, s.id))
            .collect::<Vec<_>>()
            .join(", ");
        println!("  sources: {srcs}");
    }
    let sample_names: Vec<&str> = detail.samples.iter().map(|s| s.name.as_str()).collect();
    println!(
        "  samples: {}",
        if sample_names.is_empty() {
            "(none)".to_owned()
        } else {
            sample_names.join(", ")
        }
    );
    println!(
        "  solutions: {}",
        if detail.solutions.is_empty() {
            "(none)".to_owned()
        } else {
            detail.solutions.join(", ")
        }
    );
    for st in &detail.statements {
        println!("--- {} (sha256={}) ---", st.path, st.hash);
        print!("{}", st.text);
        if !st.text.ends_with('\n') {
            println!();
        }
    }
    if let Some(ed) = &detail.editorial {
        println!("--- {} (sha256={}) ---", ed.path, ed.hash);
        print!("{}", ed.text);
        if !ed.text.ends_with('\n') {
            println!();
        }
    }
}

fn print_contest_detail(detail: &views::ContestDetail) {
    let mut badges = vec![if detail.frozen { "frozen" } else { "unfrozen" }];
    if detail.archived {
        badges.push("archived");
    }
    println!(
        "contest {}: {} [{}]",
        detail.id,
        detail.name,
        badges.join(", ")
    );
    if let Some(loc) = &detail.location {
        println!("  location: {loc}");
    }
    if let Some(date) = &detail.date {
        println!("  date: {date}");
    }
    if let Some(author) = &detail.author {
        println!("  author: {author}");
    }
    println!("  language: {}", detail.language.name());
    if let Some(pages) = detail.pages {
        println!("  pages: {pages}");
    }
    for p in &detail.problems {
        let title = p.title.as_deref().unwrap_or("(missing)");
        let page_info = match (p.first, p.count) {
            (Some(first), Some(count)) => format!("p.{first} ({count}p)"),
            _ => "p.-".to_owned(),
        };
        let mut ov = Vec::new();
        if let Some(t) = &p.overrides.title {
            ov.push(format!("title={t:?}"));
        }
        if let Some(lim) = &p.overrides.limits {
            if let Some(t) = &lim.time {
                ov.push(format!("time={t}"));
            }
            if let Some(m) = &lim.memory {
                ov.push(format!("memory={m}"));
            }
            if let Some(i) = &lim.input {
                ov.push(format!("input={i:?}"));
            }
            if let Some(o) = &lim.output {
                ov.push(format!("output={o:?}"));
            }
        }
        if let Some(sm) = p.overrides.show_metadata {
            ov.push(format!("show-metadata={sm}"));
        }
        if ov.is_empty() {
            println!("  {}\t{}\t{}\t{}", p.label, p.id, title, page_info);
        } else {
            println!(
                "  {}\t{}\t{}\t{}\t[{}]",
                p.label,
                p.id,
                title,
                page_info,
                ov.join(", ")
            );
        }
    }
    let dist = &detail.stats.difficulty_distribution;
    let tiers: Vec<String> = Difficulty::ALL
        .into_iter()
        .filter(|l| dist.levels[l.index()] > 0)
        .map(|l| format!("{}={}", l.label_en(), dist.levels[l.index()]))
        .collect();
    if !tiers.is_empty() {
        println!("  difficulty: {}", tiers.join(", "));
    }
    if !detail.stats.tag_counts.is_empty() {
        let tags: Vec<String> = detail
            .stats
            .tag_counts
            .iter()
            .map(|(t, c)| format!("{t}({c})"))
            .collect();
        println!("  tags: {}", tags.join(", "));
    }
}

fn format_diff_kind(kind: DiffKind) -> &'static str {
    match kind {
        DiffKind::StatementChanged => "statement changed",
        DiffKind::SamplesChanged => "samples changed",
        DiffKind::EditorialChanged => "editorial changed",
        DiffKind::AssetsChanged => "assets changed",
        DiffKind::AttachmentsChanged => "attachments changed",
        DiffKind::TypstHelpersChanged => "typst helpers changed",
        DiffKind::PackageChanged => "package sources changed",
        DiffKind::MetaChanged => "metadata changed",
        DiffKind::ProblemDeleted => "problem deleted",
    }
}
