//! `xcpc info feed` subcommand handler.

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::{FeedQuery, InfoService};

use super::info_fatal;
use crate::{Cli, Fatal};

#[derive(Subcommand)]
pub(crate) enum InfoFeedCommand {
    /// List dynamic feed item summaries.
    List {
        /// Filter by source ID.
        #[arg(long)]
        source: Option<String>,
        /// Show only unread items.
        #[arg(long)]
        unread: bool,
        /// Show only starred items.
        #[arg(long)]
        starred: bool,
        /// Full-text search query (FTS5).
        #[arg(long)]
        query: Option<String>,
        /// Maximum number of items to return (default 50, max 200).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Display a single dynamic feed item (metadata and sanitized Markdown content).
    Read {
        /// Item ID.
        item_id: String,
    },
    /// Mark one item or all items (optionally in one source) as read.
    #[command(name = "mark-read")]
    MarkRead {
        /// Item ID to mark as read (omit when using `--all`).
        item_id: Option<String>,
        /// Mark all matching items as read.
        #[arg(long)]
        all: bool,
        /// Restrict `--all` to a single source ID.
        #[arg(long)]
        source: Option<String>,
    },
    /// Star or unstar a dynamic feed item.
    Star {
        /// Item ID.
        item_id: String,
        /// Remove star instead of starring.
        #[arg(long)]
        off: bool,
    },
}

pub(super) fn run_feed(
    cli: &Cli,
    svc: &InfoService,
    action: &InfoFeedCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoFeedCommand::List {
            source,
            unread,
            starred,
            query,
            limit,
        } => {
            let items = svc
                .list_items(&FeedQuery {
                    source_id: source.clone(),
                    unread_only: *unread,
                    starred_only: *starred,
                    query: query.clone(),
                    limit: *limit,
                    offset: None,
                })
                .map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "items": items,
                    }))
                    .expect("serializable")
                );
            } else if items.is_empty() {
                println!("No feed items found.");
            } else {
                for it in &items {
                    let read_mark = if it.is_read { " " } else { "*" };
                    let star_mark = if it.is_starred { "★" } else { " " };
                    println!("{read_mark}{star_mark} {}\t{}\t{}", it.id, it.title, it.url);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoFeedCommand::Read { item_id } => {
            let item = svc
                .get_item(item_id)
                .map_err(info_fatal)?
                .ok_or_else(|| Fatal {
                    code: "not_found",
                    message: format!("item not found: {item_id}"),
                    human: None,
                    exit_code: 2,
                })?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "item": item,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("# {}", item.title);
                println!("URL: {}", item.url);
                if let Some(ref src) = item.source_name {
                    println!("Source: {src}");
                }
                if let Some(ref author) = item.author {
                    println!("Author: {author}");
                }
                println!();
                if item.content_md.is_empty() {
                    println!("{}", item.summary_md);
                } else {
                    println!("{}", item.content_md);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoFeedCommand::MarkRead {
            item_id,
            all,
            source,
        } => {
            if *all {
                let updated = svc.mark_all_read(source.as_deref()).map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "all": true,
                            "source_id": source,
                            "updated": updated,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("Marked {updated} item(s) as read.");
                }
            } else if let Some(id) = item_id {
                let updated = svc.mark_read(id, true).map_err(info_fatal)?;
                if !updated {
                    return Err(Fatal {
                        code: "not_found",
                        message: format!("item not found: {id}"),
                        human: None,
                        exit_code: 2,
                    });
                }
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "id": id,
                            "is_read": true,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("Marked {id} as read.");
                }
            } else {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "specify either <item-id> or --all".to_owned(),
                    human: None,
                    exit_code: 2,
                });
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoFeedCommand::Star { item_id, off } => {
            let is_starred = !*off;
            let updated = svc.set_starred(item_id, is_starred).map_err(info_fatal)?;
            if !updated {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("item not found: {item_id}"),
                    human: None,
                    exit_code: 2,
                });
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": item_id,
                        "is_starred": is_starred,
                    }))
                    .expect("serializable")
                );
            } else if is_starred {
                println!("Starred {item_id}.");
            } else {
                println!("Unstarred {item_id}.");
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}
