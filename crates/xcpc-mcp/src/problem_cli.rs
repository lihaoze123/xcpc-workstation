//! Problem management CLI (`xcpc problem duplicate|group|tag|difficulty|delete|from-url`).

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;

use crate::Cli;
use crate::cli_common::{
    ConfirmExpect, Fatal, confirm_or_fail, finish_batch, open_workspace, parse_difficulty_args,
    resolve_data_dir,
};

#[derive(Subcommand)]
pub(crate) enum ProblemCommand {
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

pub(crate) fn run_problem(cli: &Cli, action: &ProblemCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        ProblemCommand::Duplicate {
            source_id,
            new_id,
            title,
        } => {
            let problem =
                xcpc_app::library::duplicate_problem(&ws, source_id, new_id, title.as_deref())?;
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
            let report = xcpc_app::library::batch_set_group(&ws, ids, group)?;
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
            let report = xcpc_app::library::batch_edit_tags(&ws, ids, add, remove)?;
            Ok(finish_batch(cli, &report, "problem tag"))
        }
        ProblemCommand::Difficulty { clear, args } => {
            let (difficulty, ids) = parse_difficulty_args(*clear, args)?;
            let report = xcpc_app::library::batch_set_difficulty(&ws, ids, difficulty)?;
            Ok(finish_batch(cli, &report, "problem difficulty"))
        }
        ProblemCommand::Delete { ids, yes } => {
            if ws.is_read_only() {
                return Err(xcpc_storage::Error::ReadOnly.into());
            }
            if !*yes {
                confirm_or_fail(cli, "problem", &ids.join(", "), ConfirmExpect::Yes)?;
            }
            let report = xcpc_app::library::batch_delete_problems(&ws, ids)?;
            Ok(finish_batch(cli, &report, "problem delete"))
        }
        ProblemCommand::FromUrl { url, id, title } => {
            let data_dir = resolve_data_dir()?;
            let outcome = xcpc_app::library::create_problem_from_url(
                &ws,
                &data_dir,
                url,
                id.as_deref(),
                title.as_deref(),
            )
            .map_err(|err| match err {
                xcpc_app::library::FromUrlError::Storage(e) => e.into(),
                xcpc_app::library::FromUrlError::Sync(e) => e.into(),
                xcpc_app::library::FromUrlError::UnsupportedUrl(u) => Fatal {
                    code: "unsupported_url",
                    message: format!("no enabled oj_source plugin could parse URL: {u}"),
                    human: Some(format!(
                        "无法解析该链接「{u}」：当前已启用的 OJ 插件均不支持此 URL。"
                    )),
                    exit_code: 2,
                },
            })?;
            let problem = &outcome.problem;
            let resolved = &outcome.resolved;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "already_exists": outcome.already_exists,
                        "id": problem.id,
                        "title": problem.meta.title,
                        "path": problem.dir,
                        "platform": resolved.platform,
                        "problem_key": resolved.problem_key,
                        "url": resolved.url,
                        "difficulty": problem.meta.difficulty,
                        "tags": problem.meta.tags,
                        "sources": problem.meta.sources,
                    }))
                    .expect("serializable")
                );
            } else if outcome.already_exists {
                println!(
                    "problem already exists: {} ({}) [{}:{}]",
                    problem.id, problem.dir, resolved.platform, resolved.problem_key
                );
            } else {
                println!(
                    "created problem {} ({}) [{}:{}]",
                    problem.id, problem.dir, resolved.platform, resolved.problem_key
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}
