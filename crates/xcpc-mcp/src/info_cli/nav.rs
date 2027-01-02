//! `xcpc info nav` subcommand handler.

use std::process::ExitCode;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::{
    CustomNavInput, InfoService, LocalizedText as InfoLocalizedText, NavEntry, NavQuery,
};
use xcpc_plugin::PluginManager;

use super::info_fatal;
use crate::{Cli, Fatal};

#[derive(Subcommand)]
pub(crate) enum InfoNavCommand {
    /// List aggregated navigation categories, entries, and pinned items.
    List {
        /// Filter by category ID.
        #[arg(long)]
        category: Option<String>,
        /// Filter by keyword across title, description, URL, and tags.
        #[arg(long)]
        query: Option<String>,
        /// Show only pinned entries.
        #[arg(long)]
        pinned: bool,
    },
    /// Add a personal custom navigation link or copyable directory entry.
    Add {
        /// Display title.
        #[arg(long)]
        title: String,
        /// Target URL (`http://` or `https://`). At least one of `--url` or `--copy` is required.
        #[arg(long)]
        url: Option<String>,
        /// Copyable text value (e.g., QQ group number, invite code, command).
        #[arg(long = "copy")]
        copy_value: Option<String>,
        /// Optional label for the copyable value (e.g., `QQ 群`).
        #[arg(long = "copy-label")]
        copy_label: Option<String>,
        /// Optional metadata column text (e.g., season / organizer).
        #[arg(long)]
        meta: Option<String>,
        /// Optional short note column text (e.g., verification prompt).
        #[arg(long)]
        note: Option<String>,
        /// Optional expanded detail text.
        #[arg(long)]
        detail: Option<String>,
        /// Category ID (defaults to `custom`).
        #[arg(long)]
        category: Option<String>,
        /// Optional description.
        #[arg(long)]
        desc: Option<String>,
        /// Optional tags (repeatable).
        #[arg(long = "tag")]
        tags: Vec<String>,
    },
    /// Remove a personal custom navigation link.
    Remove {
        /// Custom navigation entry ID (e.g. `custom::...`).
        custom_id: String,
    },
    /// Pin a navigation entry.
    Pin {
        /// Entry ID (from any source or `custom::...`).
        entry_id: String,
    },
    /// Unpin a navigation entry.
    Unpin {
        /// Entry ID.
        entry_id: String,
    },
}

fn format_nav_entry_line(e: &NavEntry) -> String {
    let mut parts = vec![e.id.clone(), e.title.clone()];
    if let Some(ref url) = e.url {
        parts.push(url.clone());
    }
    if let Some(ref copy) = e.copy_value {
        let label = e
            .copy_label
            .as_ref()
            .map(InfoLocalizedText::default_text)
            .filter(|s| !s.trim().is_empty());
        match label {
            Some(l) => parts.push(format!("{l}: {copy}")),
            None => parts.push(format!("copy={copy}")),
        }
    }
    if let Some(ref meta) = e.meta {
        let text = meta.default_text();
        if !text.trim().is_empty() {
            parts.push(format!("[{text}]"));
        }
    }
    if let Some(ref note) = e.note {
        let text = note.default_text();
        if !text.trim().is_empty() {
            parts.push(text);
        }
    }
    parts.join("\t")
}

pub(super) fn run_nav(
    cli: &Cli,
    pm: &PluginManager,
    svc: &mut InfoService,
    action: &InfoNavCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoNavCommand::List {
            category,
            query,
            pinned,
        } => {
            if !cli.read_only {
                let _ = xcpc_app::info::sync_plugins_into_info_service(pm, svc);
            }
            let nav = svc
                .list_nav(&NavQuery {
                    category: category.clone(),
                    query: query.clone(),
                    pinned_only: *pinned,
                })
                .map_err(info_fatal)?
                .redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "pinned": nav.pinned,
                        "categories": nav.categories,
                    }))
                    .expect("serializable")
                );
            } else if nav.pinned.is_empty() && nav.categories.is_empty() {
                println!("No navigation entries found.");
            } else {
                if !nav.pinned.is_empty() {
                    println!("[Pinned]");
                    for e in &nav.pinned {
                        println!("  {}", format_nav_entry_line(e));
                    }
                }
                for cat in &nav.categories {
                    println!("[{} ({})]", cat.label.default_text(), cat.id);
                    for e in &cat.entries {
                        println!("  {}", format_nav_entry_line(e));
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoNavCommand::Add {
            title,
            url,
            copy_value,
            copy_label,
            meta,
            note,
            detail,
            category,
            desc,
            tags,
        } => {
            let has_url = url.as_deref().is_some_and(|s| !s.trim().is_empty());
            let has_copy = copy_value.as_deref().is_some_and(|s| !s.trim().is_empty());
            if !has_url && !has_copy {
                return Err(Fatal {
                    code: "invalid_arguments",
                    message: "at least one of --url or --copy is required".to_owned(),
                    human: None,
                    exit_code: 2,
                });
            }
            let input = CustomNavInput {
                title: title.clone(),
                url: url.clone(),
                category: category.clone(),
                description: desc.clone(),
                tags: tags.clone(),
                copy_value: copy_value.clone(),
                copy_label: copy_label.clone(),
                meta: meta.clone(),
                note: note.clone(),
                detail: detail.clone(),
            };
            let entry = svc.add_custom_nav(&input).map_err(info_fatal)?.redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "entry": entry,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Added custom nav {} ({})", entry.id, entry.title);
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoNavCommand::Remove { custom_id } => {
            let removed = svc.remove_custom_nav(custom_id).map_err(info_fatal)?;
            if !removed {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("custom nav not found: {custom_id}"),
                    human: None,
                    exit_code: 2,
                });
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "removed": custom_id,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Removed custom nav {custom_id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoNavCommand::Pin { entry_id } => {
            svc.pin_nav(entry_id).map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "pinned": entry_id,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Pinned {entry_id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoNavCommand::Unpin { entry_id } => {
            let removed = svc.unpin_nav(entry_id).map_err(info_fatal)?;
            if !removed {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("nav pin not found: {entry_id}"),
                    human: None,
                    exit_code: 2,
                });
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "unpinned": entry_id,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Unpinned {entry_id}");
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}
