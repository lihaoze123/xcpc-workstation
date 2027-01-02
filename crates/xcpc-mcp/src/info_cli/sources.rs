//! `xcpc info sources` subcommand handler.

use std::process::ExitCode;
use std::str::FromStr;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::{InfoService, SourceKind};
use xcpc_plugin::PluginManager;

use super::info_fatal;
use crate::{Cli, Fatal};

#[derive(Subcommand)]
pub(crate) enum InfoSourcesCommand {
    /// List configured native and plugin info sources.
    List {
        /// Optional kind filter (`feed_url`, `nav_url`, `declarative_feed`, `plugin_feed`, `plugin_nav`).
        #[arg(long)]
        kind: Option<String>,
        /// Show only enabled sources.
        #[arg(long)]
        enabled_only: bool,
    },
    /// Add a native RSS/Atom/JSON Feed URL source.
    #[command(name = "add-feed")]
    AddFeed {
        /// HTTPS feed URL (loopback http:// allowed for local testing).
        url: String,
        /// Optional display name.
        #[arg(long)]
        name: Option<String>,
        /// Refresh TTL in seconds (default 1800, minimum 60).
        #[arg(long)]
        ttl: Option<i64>,
    },
    /// Add a remote HTTPS or local file navigation manifest source (TOML/JSON).
    #[command(name = "add-nav")]
    AddNav {
        /// HTTPS URL or local file path to a navigation manifest.
        url_or_path: String,
        /// Optional display name.
        #[arg(long)]
        name: Option<String>,
        /// Refresh TTL in seconds (default 1800, minimum 60).
        #[arg(long)]
        ttl: Option<i64>,
    },
    /// Add a native remote board source (`xcpcio` | `clics` | `srk`; auto-detected when omitted).
    #[command(name = "add-board")]
    AddBoard {
        /// HTTPS board URL (loopback http:// allowed for local testing).
        url: String,
        /// Optional explicit protocol kind (`xcpcio`, `clics`, or `srk`).
        #[arg(long)]
        kind: Option<String>,
        /// Optional display name.
        #[arg(long)]
        name: Option<String>,
        /// Refresh TTL in seconds (default 3600, minimum 60).
        #[arg(long)]
        ttl: Option<i64>,
    },
    /// Enable an info source.
    Enable {
        /// Source ID.
        id: String,
    },
    /// Disable an info source.
    Disable {
        /// Source ID.
        id: String,
    },
    /// Remove an info source.
    Remove {
        /// Source ID.
        id: String,
    },
    /// Configure query-time keyword filters for a dynamic feed source.
    #[command(name = "set-filter")]
    SetFilter {
        /// Source ID.
        id: String,
        /// Keywords to exclude (repeatable or comma-separated).
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        /// Keywords to require (repeatable or comma-separated).
        #[arg(long = "include")]
        include: Vec<String>,
        /// Clear all filter keywords for this source.
        #[arg(long)]
        clear: bool,
    },
}

pub(super) fn run_sources(
    cli: &Cli,
    pm: &PluginManager,
    svc: &mut InfoService,
    action: &InfoSourcesCommand,
) -> Result<ExitCode, Fatal> {
    match action {
        InfoSourcesCommand::List { kind, enabled_only } => {
            if !cli.read_only {
                let _ = xcpc_app::info::sync_plugins_into_info_service(pm, svc);
            }
            let parsed_kind = match kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => Some(SourceKind::from_str(raw).map_err(info_fatal)?),
                None => None,
            };
            let sources: Vec<_> = svc
                .list_sources(parsed_kind, *enabled_only)
                .map_err(info_fatal)?
                .into_iter()
                .map(|s| s.redacted())
                .collect();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "sources": sources,
                    }))
                    .expect("serializable")
                );
            } else if sources.is_empty() {
                println!("No info sources configured.");
            } else {
                for s in &sources {
                    let state = if s.enabled { "enabled" } else { "disabled" };
                    let url = s.url.as_deref().unwrap_or("-");
                    println!("{}\t{}\t{}\t{}\t{}", s.id, s.kind, state, s.name, url);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoSourcesCommand::AddFeed { url, name, ttl } => {
            let source = svc
                .add_feed_source(url, name.as_deref(), *ttl)
                .map_err(info_fatal)?
                .redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Added feed source {} ({})", source.id, source.name);
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoSourcesCommand::AddNav {
            url_or_path,
            name,
            ttl,
        } => {
            let source = svc
                .add_nav_source(url_or_path, name.as_deref(), *ttl)
                .map_err(info_fatal)?
                .redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Added nav source {} ({})", source.id, source.name);
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoSourcesCommand::AddBoard {
            url,
            kind,
            name,
            ttl,
        } => {
            let resolved_kind = xcpc_app::info::resolve_board_source_kind(url, kind.as_deref())
                .map_err(info_fatal)?;
            let source = svc
                .add_board_source(resolved_kind, url, name.as_deref(), *ttl)
                .map_err(info_fatal)?
                .redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "Added board source {} ({}, kind={})",
                    source.id, source.name, source.kind
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoSourcesCommand::Enable { id } => {
            let source = svc
                .set_source_enabled(id, true)
                .map_err(info_fatal)?
                .redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Enabled source {}", source.id);
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoSourcesCommand::Disable { id } => {
            let source = svc
                .set_source_enabled(id, false)
                .map_err(info_fatal)?
                .redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Disabled source {}", source.id);
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoSourcesCommand::Remove { id } => {
            let removed = svc.remove_source(id).map_err(info_fatal)?;
            if !removed {
                return Err(Fatal {
                    code: "not_found",
                    message: format!("source not found: {id}"),
                    human: None,
                    exit_code: 2,
                });
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "removed": id,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("Removed source {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        InfoSourcesCommand::SetFilter {
            id,
            exclude,
            include,
            clear,
        } => {
            let _ = xcpc_app::info::sync_plugins_into_info_service(pm, svc);
            let split_kws = |raw: &[String]| -> Vec<String> {
                raw.iter()
                    .flat_map(|s| s.split([',', '，', ';', '\n']))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect()
            };
            let filter = if *clear {
                xcpc_info::SourceFilter::default()
            } else {
                xcpc_info::SourceFilter {
                    exclude_keywords: split_kws(exclude),
                    include_keywords: split_kws(include),
                }
            };
            let source = svc
                .set_source_filter(id, &filter)
                .map_err(info_fatal)?
                .redacted();
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "source": source,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "Updated filter for {} (exclude={}, include={})",
                    source.id,
                    source.filter.exclude_keywords.len(),
                    source.filter.include_keywords.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}
