//! Persistent problem group CLI (`xcpc group list|create|rename|delete|reorder`).

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;

use crate::Cli;
use crate::cli_common::{Fatal, open_workspace};

#[derive(Subcommand)]
pub(crate) enum GroupCommand {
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

pub(crate) fn run_group(cli: &Cli, action: &GroupCommand) -> Result<ExitCode, Fatal> {
    let ws = open_workspace(cli)?;
    match action {
        GroupCommand::List => {
            let (groups, ungrouped_count) = xcpc_app::library::list_groups(&ws)?;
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
            let norm = xcpc_app::library::create_group(&ws, name)?;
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
            let report = xcpc_app::library::rename_group(&ws, old_name, new_name)?;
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
            let report = xcpc_app::library::delete_group(&ws, name)?;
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
            let groups = xcpc_app::library::reorder_groups(&ws, order)?;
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
