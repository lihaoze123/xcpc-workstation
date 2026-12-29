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

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::json;

pub(crate) use cli_common::{
    ConfirmExpect, Fatal, confirm_or_fail, emit_json_outcome, exit_code_for_ok, fonts,
    open_workspace, open_workspace_optional, reject_if_inside_read_only_workspace,
    resolve_data_dir, write_explicit_file, write_output,
};
pub(crate) use xcpc_app::publish::engine_with_plugins;

mod cli_common;
mod contest_cli;
mod env_cli;
mod group_cli;
mod info_cli;
mod mcp;
mod notes_cli;
mod package_cli;
mod plugin_cli;
mod practice_cli;
mod problem_cli;
mod publish_cli;
mod sync_cli;
mod template_cli;
mod tool_cli;
mod training_cli;
mod transfer_cli;
mod trd_cli;

#[derive(Parser)]
#[command(name = "xcpc", version, about = "XCPC Workstation command line")]
pub(crate) struct Cli {
    /// Print one machine-readable JSON object on stdout.
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// The workspace (default: $XCPC_WORKSPACE, else the one the current directory is in).
    #[arg(long, short, global = true)]
    pub(crate) workspace: Option<PathBuf>,
    /// Refuse every write to the workspace.
    #[arg(long, global = true)]
    pub(crate) read_only: bool,
    /// Also use the operating system's fonts (after XCPC_FONT_DIRS).
    #[arg(long, global = true)]
    pub(crate) system_fonts: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize a new XCPC workspace (creates workspace.toml, problems/, contests/, .gitignore, AGENTS.md).
    Init(publish_cli::InitArgs),
    /// Typeset a problem, a contest, or an ad-hoc merged booklet of problems and write its PDF.
    Build(publish_cli::BuildArgs),
    /// Typeset, run preflight lint, and report diagnostics, pages and overflows; write nothing.
    Check(publish_cli::CheckArgs),
    /// Typeset and render pages to PNG.
    Render(publish_cli::RenderArgs),
    /// Search problems in the workspace by text, tags, difficulty range, source platform, or group.
    Search(publish_cli::SearchArgs),
    /// Manage persistent problem groups (list, create, rename, delete, reorder).
    Group {
        #[command(subcommand)]
        action: group_cli::GroupCommand,
    },
    /// Show detailed metadata, content hashes, pages, and statistics for a problem or contest.
    Show(publish_cli::ShowArgs),
    /// Manage problems (duplicate, batch group/tag/rating updates, delete).
    Problem {
        #[command(subcommand)]
        action: problem_cli::ProblemCommand,
    },
    /// Compose contests, manage metadata overrides, freeze snapshots, unfreeze, and archive.
    Contest {
        #[command(subcommand)]
        action: contest_cli::ContestCommand,
    },
    /// Manage local Polygon problem packages (scaffold, build/verify, stress test).
    Package {
        #[command(subcommand)]
        action: package_cli::PackageCommand,
    },
    /// Import problems or contests from external or native archives (`xcpc`, `polygon`, or `<plugin>:<importer>`).
    Import(transfer_cli::ImportArgs),
    /// Export problem(s) or contest(s) to XCPC native packages (`xcpc`), OJ packages (`domjudge`, `hydro`), or a plugin exporter (`<plugin>:<exporter>`).
    Export(transfer_cli::ExportArgs),
    /// Inspect built-in and custom Typst templates and their declarative schemas.
    Template {
        #[command(subcommand)]
        action: template_cli::TemplateCommand,
    },
    /// Manage plugins (list, install, enable/disable, export, init, test, repo).
    Plugin {
        #[command(subcommand)]
        action: plugin_cli::PluginCommand,
    },
    /// List and run headless offline tools provided by enabled plugins.
    Tool {
        #[command(subcommand)]
        action: tool_cli::ToolCommand,
    },
    /// Sync OJ accounts, submissions, and contests via enabled oj_source plugins, or manage handles.
    Sync {
        #[command(subcommand)]
        action: Option<sync_cli::SyncCommand>,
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
        action: training_cli::TrainingCommand,
    },
    /// Read the workspace's notes (`notes/*.md`).
    Notes {
        #[command(subcommand)]
        action: notes_cli::NotesCommand,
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

fn run(cli: &Cli) -> Result<ExitCode, Fatal> {
    match &cli.command {
        Command::Init(args) => publish_cli::run_init(cli, args),
        Command::Fonts => publish_cli::run_fonts(cli),
        Command::List => publish_cli::run_list(cli),
        Command::Mcp => {
            let ws = open_workspace(cli)?;
            mcp::serve(ws, fonts(cli)).map_err(Fatal::from)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Build(args) => publish_cli::run_build(cli, args),
        Command::Check(args) => publish_cli::run_check(cli, args),
        Command::Render(args) => publish_cli::run_render(cli, args),
        Command::Search(args) => publish_cli::run_search(cli, args),
        Command::Show(args) => publish_cli::run_show(cli, args),
        Command::Group { action } => group_cli::run_group(cli, action),
        Command::Problem { action } => problem_cli::run_problem(cli, action),
        Command::Contest { action } => contest_cli::run_contest(cli, action),
        Command::Package { action } => package_cli::run_package(cli, action),
        Command::Import(args) => transfer_cli::run_import(cli, args),
        Command::Export(args) => transfer_cli::run_export(cli, args),
        Command::Template { action } => template_cli::run_template(cli, action),
        Command::Plugin { action } => plugin_cli::run_plugin(cli, action),
        Command::Tool { action } => tool_cli::run_tool(cli, action),
        Command::Sync {
            action,
            platform,
            full,
        } => sync_cli::run_sync(cli, action.as_ref(), platform.as_deref(), *full),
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
        Command::Training { action } => training_cli::run_training(cli, action),
        Command::Notes { action } => notes_cli::run_notes(cli, action),
        Command::Info { action } => info_cli::run_info(cli, action),
        Command::Env { action } => env_cli::run_env(cli, action),
        Command::Run(args) => practice_cli::run_cpp(cli, args),
        Command::Stress(args) => practice_cli::run_stress(cli, args),
        Command::Practice { action } => practice_cli::run_practice(cli, action),
    }
}
