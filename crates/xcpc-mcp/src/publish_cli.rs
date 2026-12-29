//! Top-level workspace & publishing CLI commands (`init`, `fonts`, `list`, `build`, `check`,
//! `render`, `search`, `show`).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, ValueEnum};
use serde_json::json;
use xcpc_convert::publish::{Kind, MergedBookOptions, Target};
use xcpc_domain::{Difficulty, GroupFilter, Language, SearchQuery};

use crate::Cli;
use crate::cli_common::{
    CliCheckStage, Fatal, Lang, Output, TargetKind, What, finish, fonts, level, open_workspace,
    reject_if_inside_read_only_workspace, write_explicit_file, write_output,
};

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum BuildKind {
    Problem,
    Contest,
    Problems,
}

#[derive(Args)]
pub(crate) struct InitArgs {
    /// Populate the workspace with the built-in example contest and problems.
    #[arg(long)]
    pub(crate) example: bool,
    /// Language for `--example` (`chinese`/`zh` or `english`/`en`; defaults to `chinese`).
    #[arg(long, alias = "language")]
    pub(crate) lang: Option<Lang>,
    /// Target directory (defaults to current directory `.`).
    pub(crate) dir: Option<PathBuf>,
}

#[derive(Args)]
pub(crate) struct BuildArgs {
    /// What to typeset: `problem`, `contest`, or `problems` (merged booklet).
    pub(crate) kind: BuildKind,
    /// Problem ID, contest ID, or one or more problem IDs (when kind is `problems`).
    #[arg(value_name = "ID", required = true)]
    pub(crate) ids: Vec<String>,
    /// The editorial book instead of the statements.
    #[arg(long)]
    pub(crate) editorial: bool,
    /// The language to set the problem(s) in (a contest has its own).
    #[arg(long, alias = "lang")]
    pub(crate) language: Option<Lang>,
    /// Booklet title (for `build problems`).
    #[arg(long)]
    pub(crate) title: Option<String>,
    /// Show cover page (`true` or `false`; for `build problems`).
    #[arg(long)]
    pub(crate) cover: Option<bool>,
    /// Override template ID (workspace template ID or `plugin:<plugin_id>/<template_id>`).
    #[arg(long)]
    pub(crate) template: Option<String>,
    /// Write the PDF here (default: build/<title>.pdf in the workspace).
    #[arg(long = "output", alias = "out", short = 'o')]
    pub(crate) out: Option<PathBuf>,
    /// Also write the generated Typst source here.
    #[arg(long)]
    pub(crate) emit_typst: Option<PathBuf>,
    /// Quality gate stage (`draft`, `ready`, or `release`; defaults to `ready`).
    #[arg(long, value_enum, default_value_t = CliCheckStage::Ready)]
    pub(crate) stage: CliCheckStage,
}

#[derive(Args)]
pub(crate) struct CheckArgs {
    #[command(flatten)]
    pub(crate) what: What,
    /// Quality gate stage (`draft`, `ready`, or `release`; defaults to `ready`).
    #[arg(long, value_enum, default_value_t = CliCheckStage::Ready)]
    pub(crate) stage: CliCheckStage,
}

#[derive(Args)]
pub(crate) struct RenderArgs {
    #[command(flatten)]
    pub(crate) what: What,
    /// Output directory (default: build/<id>/ in the workspace); pages are
    /// `page-<n>.png` (1-based).
    #[arg(long, short)]
    pub(crate) out: Option<PathBuf>,
    /// Pixels per point (2.0 ≈ 144 dpi).
    #[arg(long, default_value_t = 2.0)]
    pub(crate) scale: f32,
    /// Only this page (1-based).
    #[arg(long)]
    pub(crate) page: Option<usize>,
    /// Override template ID (workspace template ID or `plugin:<plugin_id>/<template_id>`).
    #[arg(long)]
    pub(crate) template: Option<String>,
}

#[derive(Args)]
pub(crate) struct SearchArgs {
    /// Free-text query matched against ID, title, tags, sources, statement, and editorial.
    #[arg(value_name = "QUERY")]
    pub(crate) query: Vec<String>,
    /// Require a tag (repeatable; problem must have all specified tags).
    #[arg(long = "tag")]
    pub(crate) tags: Vec<String>,
    /// Minimum difficulty, 1 (very easy) to 5 (very hard), inclusive.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
    pub(crate) difficulty_min: Option<u8>,
    /// Maximum difficulty, 1 (very easy) to 5 (very hard), inclusive.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=5))]
    pub(crate) difficulty_max: Option<u8>,
    /// Filter by external source platform (e.g. codeforces, atcoder, luogu).
    #[arg(long)]
    pub(crate) platform: Option<String>,
    /// Filter by persistent group name (conflicts with `--ungrouped`).
    #[arg(long, conflicts_with = "ungrouped")]
    pub(crate) group: Option<String>,
    /// Only show ungrouped problems (conflicts with `--group`).
    #[arg(long)]
    pub(crate) ungrouped: bool,
}

#[derive(Args)]
pub(crate) struct ShowArgs {
    pub(crate) kind: TargetKind,
    pub(crate) id: String,
}

pub(crate) fn run_init(cli: &Cli, args: &InitArgs) -> Result<ExitCode, Fatal> {
    if cli.read_only {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let target_dir = args.dir.clone().unwrap_or_else(|| PathBuf::from("."));
    let language = args
        .lang
        .map(Lang::into_language)
        .unwrap_or(Language::Chinese);
    let ws = xcpc_app::publish::init_workspace(&target_dir, args.example, language).map_err(
        |err| match err {
            xcpc_app::publish::InitWorkspaceError::DirNotEmpty(dir) => Fatal {
                code: "dir_not_empty",
                message: format!(
                    "target directory {} is not empty; specify an empty directory for --example",
                    dir.display()
                ),
                human: Some(format!(
                    "目标目录「{}」非空，请指定一个空目录来初始化示例工作区。",
                    dir.display()
                )),
                exit_code: 2,
            },
            xcpc_app::publish::InitWorkspaceError::Storage(e) => e.into(),
        },
    )?;
    let root = ws.root().display().to_string();
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "root": root,
                "example": args.example,
            }))
            .expect("serializable")
        );
    } else if args.example {
        println!("initialized example workspace at {root}");
    } else {
        println!("initialized workspace at {root}");
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn run_fonts(cli: &Cli) -> Result<ExitCode, Fatal> {
    let families = xcpc_app::publish::list_font_families(&fonts(cli));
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

pub(crate) fn run_list(cli: &Cli) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    let (problems, contests) = xcpc_app::publish::list_workspace_entities(&ws)?;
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

pub(crate) fn run_build(cli: &Cli, args: &BuildArgs) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match &args.out {
        Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
        None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
        None => {}
    }
    if let Some(path) = &args.emit_typst {
        reject_if_inside_read_only_workspace(&ws, path)?;
    }
    let doc_kind = if args.editorial {
        Kind::Editorial
    } else {
        Kind::Statements
    };
    let doc_lang = args.language.map(Lang::into_language);
    let check_stage = args.stage.into_stage();
    let font_opts = fonts(cli);
    match args.kind {
        BuildKind::Problem | BuildKind::Contest => {
            if args.ids.len() != 1 {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "expected exactly one ID for `build problem` / `build contest`"
                        .to_owned(),
                    human: Some(
                        "`build problem` 或 `build contest` 只能指定一个 ID；批量合并请使用 `build problems`。"
                            .to_owned(),
                    ),
                    exit_code: 2,
                });
            }
            let id = &args.ids[0];
            let target = match args.kind {
                BuildKind::Problem => Target::Problem(id.clone()),
                BuildKind::Contest => Target::Contest(id.clone()),
                BuildKind::Problems => unreachable!(),
            };
            let outcome = xcpc_app::publish::build_single(
                &ws,
                &font_opts,
                &target,
                doc_kind,
                doc_lang,
                check_stage,
                args.template.as_deref(),
            )?;
            if let (Some(path), Some(source)) = (&args.emit_typst, outcome.typst_source.as_deref())
            {
                write_explicit_file(&ws, path, source.as_bytes())?;
            }
            let mut outputs = Vec::new();
            if let Some(pdf) = outcome.pdf {
                outputs.push(write_output(
                    &ws,
                    args.out.as_ref(),
                    &outcome.default_rel,
                    &pdf,
                )?);
            }
            Ok(finish(
                cli,
                Output {
                    report: outcome.report,
                    outputs,
                },
            ))
        }
        BuildKind::Problems => {
            let opts = MergedBookOptions {
                title: args.title.clone(),
                language: doc_lang,
                kind: doc_kind,
                template: args.template.clone(),
                cover: args.cover,
            };
            let outcome = xcpc_app::publish::build_merged_problems(
                &ws,
                &font_opts,
                &args.ids,
                &opts,
                check_stage,
                args.out.is_none(),
            )?;
            if let (Some(path), Some(source)) = (&args.emit_typst, outcome.typst_source.as_deref())
            {
                write_explicit_file(&ws, path, source.as_bytes())?;
            }
            let mut outputs = Vec::new();
            if let Some(pdf) = outcome.pdf {
                outputs.push(write_output(
                    &ws,
                    args.out.as_ref(),
                    &outcome.default_rel,
                    &pdf,
                )?);
            }
            Ok(finish(
                cli,
                Output {
                    report: outcome.report,
                    outputs,
                },
            ))
        }
    }
}

pub(crate) fn run_check(cli: &Cli, args: &CheckArgs) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    let target = args.what.target();
    let report = xcpc_app::publish::check_target(
        &ws,
        &fonts(cli),
        &target,
        args.what.kind(),
        args.what.language(),
        args.stage.into_stage(),
    )?;
    Ok(finish(
        cli,
        Output {
            report,
            outputs: Vec::new(),
        },
    ))
}

pub(crate) fn run_render(cli: &Cli, args: &RenderArgs) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match &args.out {
        Some(path) => reject_if_inside_read_only_workspace(&ws, path)?,
        None if ws.is_read_only() => return Err(xcpc_storage::Error::ReadOnly.into()),
        None => {}
    }
    let target = args.what.target();
    let outcome = xcpc_app::publish::render_target(
        &ws,
        &fonts(cli),
        &target,
        args.what.kind(),
        args.what.language(),
        args.template.as_deref(),
        args.scale,
        args.page,
    )?;
    let mut outputs = Vec::new();
    for (page_num, png) in outcome.pages {
        let name = format!("page-{page_num}.png");
        let path = args.out.as_ref().map(|d| d.join(&name));
        outputs.push(write_output(
            &ws,
            path.as_ref(),
            &format!("{}/{name}", outcome.default_dir),
            &png,
        )?);
    }
    Ok(finish(
        cli,
        Output {
            report: outcome.report,
            outputs,
        },
    ))
}

pub(crate) fn run_search(cli: &Cli, args: &SearchArgs) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    let joined = args.query.join(" ");
    let text = (!joined.trim().is_empty()).then_some(joined);
    let group_filter = if args.ungrouped {
        Some(GroupFilter::Ungrouped)
    } else {
        args.group.as_ref().map(|g| GroupFilter::Named(g.clone()))
    };
    let q = SearchQuery {
        text,
        tags: args.tags.clone(),
        difficulty_min: level(args.difficulty_min),
        difficulty_max: level(args.difficulty_max),
        platform: args.platform.clone(),
        group: group_filter,
    };
    let problems = xcpc_app::publish::search_problems(&ws, &q)?;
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

pub(crate) fn run_show(cli: &Cli, args: &ShowArgs) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match args.kind {
        TargetKind::Problem => {
            let detail = xcpc_app::views::problem_detail(&ws, &args.id)?;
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
            let mut engine = xcpc_app::publish::engine_with_plugins(&ws, &fonts(cli));
            let detail = xcpc_app::views::contest_detail(&ws, &mut engine, &args.id)?;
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

fn print_problem_detail(detail: &xcpc_app::views::ProblemDetail) {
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

fn print_contest_detail(detail: &xcpc_app::views::ContestDetail) {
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
