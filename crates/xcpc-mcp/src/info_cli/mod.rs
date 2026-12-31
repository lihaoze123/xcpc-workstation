//! Phase 9A CLI (`xcpc info ...`) for Info Hub source management, syncing, dynamic feeds,
//! navigation, OPML import/export, scoreboards, Virtual Participation (VP), and offline wiki.

mod board;
mod feed;
mod nav;
mod opml;
mod sources;
mod vp;
mod wiki;

use std::process::ExitCode;
use std::sync::Arc;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::InfoError;
use xcpc_plugin::{SystemKeyringStore, UreqHttpClient};

use crate::{Cli, Fatal, resolve_data_dir};

pub(crate) use self::board::InfoBoardCommand;
pub(crate) use self::feed::InfoFeedCommand;
pub(crate) use self::nav::InfoNavCommand;
pub(crate) use self::opml::InfoOpmlCommand;
pub(crate) use self::sources::InfoSourcesCommand;
pub(crate) use self::vp::InfoVpCommand;
pub(crate) use self::wiki::InfoWikiCommand;

#[derive(Subcommand)]
pub(crate) enum InfoCommand {
    /// Manage native and plugin info sources.
    Sources {
        #[command(subcommand)]
        action: InfoSourcesCommand,
    },
    /// Sync one or all enabled info sources (native, declarative, and enabled/trusted plugins).
    Sync {
        /// Sync only a specific source ID.
        #[arg(long)]
        source: Option<String>,
        /// Force sync even if within TTL cooldown or backoff window.
        #[arg(long)]
        force: bool,
    },
    /// Browse and manage dynamic feed items.
    Feed {
        #[command(subcommand)]
        action: InfoFeedCommand,
    },
    /// Browse and manage aggregated navigation entries and custom links.
    Nav {
        #[command(subcommand)]
        action: InfoNavCommand,
    },
    /// Import or export native RSS/Atom feeds via OPML 2.0.
    Opml {
        #[command(subcommand)]
        action: InfoOpmlCommand,
    },
    /// Browse and manage contest scoreboards and local board imports.
    Board {
        #[command(subcommand)]
        action: InfoBoardCommand,
    },
    /// Run and manage local Virtual Participation (VP) sessions.
    Vp {
        #[command(subcommand)]
        action: InfoVpCommand,
    },
    /// Mount, import, sync, search, and package offline algorithm wiki knowledge packs.
    Wiki {
        #[command(subcommand)]
        action: InfoWikiCommand,
    },
}

pub(super) fn info_fatal(err: InfoError) -> Fatal {
    let code = match &err {
        InfoError::NotFound(_) => "not_found",
        InfoError::InvalidUrl(_) => "invalid_url",
        InfoError::InvalidSource(_) => "invalid_source",
        InfoError::PayloadTooLarge { .. } => "payload_too_large",
        InfoError::Http(_) => "http",
        InfoError::Xml(_) => "xml",
        InfoError::Validation(_) => "validation",
        InfoError::Parse(_) => "parse",
        InfoError::Db(_) => "db",
        InfoError::Io(_) => "io",
        InfoError::Json(_) => "json",
        InfoError::Toml(_) => "toml",
        InfoError::WikiNoMarkdown(_) => "wiki_no_markdown",
        InfoError::WikiRootMissing(_) => "wiki_root_missing",
    };
    Fatal {
        code,
        message: err.to_string(),
        human: None,
        exit_code: 2,
    }
}

fn info_command_is_mutating(action: &InfoCommand) -> bool {
    match action {
        InfoCommand::Sources { action } => !matches!(action, InfoSourcesCommand::List { .. }),
        InfoCommand::Sync { .. } => true,
        InfoCommand::Feed { action } => !matches!(
            action,
            InfoFeedCommand::List { .. } | InfoFeedCommand::Read { .. }
        ),
        InfoCommand::Nav { action } => !matches!(action, InfoNavCommand::List { .. }),
        InfoCommand::Opml { action } => !matches!(action, InfoOpmlCommand::Export { .. }),
        InfoCommand::Board { action } => !matches!(
            action,
            InfoBoardCommand::List { .. } | InfoBoardCommand::Show { .. }
        ),
        InfoCommand::Vp { action } => !matches!(action, InfoVpCommand::List { .. }),
        InfoCommand::Wiki { action } => !matches!(
            action,
            InfoWikiCommand::ListPacks
                | InfoWikiCommand::Search { .. }
                | InfoWikiCommand::Toc { .. }
                | InfoWikiCommand::Section { .. }
        ),
    }
}

fn run_sync(
    cli: &Cli,
    pm: &xcpc_plugin::PluginManager,
    svc: &mut xcpc_info::InfoService,
    source: Option<&str>,
    force: bool,
) -> Result<ExitCode, Fatal> {
    let results = xcpc_app::info::sync_info_sources_with_host(
        pm,
        svc,
        source,
        force,
        Arc::new(UreqHttpClient::new()),
        Arc::new(SystemKeyringStore::new()),
    )
    .map_err(info_fatal)?;
    let ok = results.iter().all(|r| r.error.is_none());
    if cli.json {
        return Ok(crate::emit_json_outcome(ok, json!({ "results": results })));
    }
    if results.is_empty() {
        println!("No enabled info sources to sync.");
    } else {
        for r in &results {
            match &r.error {
                Some(err) => println!("{}\t{:?}\terror: {}", r.source_id, r.status, err),
                None => println!(
                    "{}\t{:?}\tupserted={} pruned={}",
                    r.source_id, r.status, r.items_upserted, r.items_pruned
                ),
            }
        }
    }
    Ok(crate::exit_code_for_ok(ok))
}

pub(crate) fn run_info(cli: &Cli, action: &InfoCommand) -> Result<ExitCode, Fatal> {
    if cli.read_only && info_command_is_mutating(action) {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let data_dir = resolve_data_dir()?;
    let (mut svc, pm) =
        xcpc_app::info::open_info_context(&data_dir, cli.read_only).map_err(info_fatal)?;

    match action {
        InfoCommand::Sources { action } => sources::run_sources(cli, &pm, &mut svc, action),
        InfoCommand::Sync { source, force } => {
            run_sync(cli, &pm, &mut svc, source.as_deref(), *force)
        }
        InfoCommand::Feed { action } => feed::run_feed(cli, &svc, action),
        InfoCommand::Nav { action } => nav::run_nav(cli, &pm, &mut svc, action),
        InfoCommand::Opml { action } => opml::run_opml(cli, &svc, action),
        InfoCommand::Board { action } => board::run_board(cli, &pm, &mut svc, action),
        InfoCommand::Vp { action } => vp::run_vp(cli, &data_dir, &pm, &svc, action),
        InfoCommand::Wiki { action } => wiki::run_wiki(cli, &pm, &mut svc, action),
    }
}
