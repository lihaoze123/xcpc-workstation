//! Phase 9A CLI (`xcpc info ...`) for Info Hub source management, syncing, dynamic feeds,
//! navigation, and OPML import/export.

use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::Arc;

use clap::Subcommand;
use serde_json::json;
use xcpc_info::{
    BoardContestQuery, BoardRuleSet, BoardRunStatus, CustomNavInput, DB_FILENAME, FeedQuery,
    InfoError, InfoService, LocalizedText as InfoLocalizedText, NavEntry, NavQuery, SourceKind,
    StandingsOptions, WikiSearchQuery, compute_standings,
};
use xcpc_plugin::{PluginManager, SystemKeyringStore, UreqHttpClient};

use crate::{Cli, Fatal, open_workspace_optional, resolve_data_dir};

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

#[derive(Subcommand)]
pub(crate) enum InfoOpmlCommand {
    /// Import native feed sources from an OPML 2.0 XML file.
    Import {
        /// Path to `.opml` / `.xml` file.
        file: PathBuf,
    },
    /// Export native `feed_url` sources to an OPML 2.0 XML file.
    Export {
        /// Output `.opml` file path.
        file: PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum InfoBoardCommand {
    /// List indexed board contests.
    List {
        /// Optional keyword search across contest title and ID.
        #[arg(long)]
        query: Option<String>,
        /// Optional year filter (e.g. `2025`).
        #[arg(long)]
        year: Option<i32>,
        /// Optional top-level group filter, case-insensitive (e.g. `ICPC`, `省赛`).
        #[arg(long)]
        group: Option<String>,
        /// Filter by source ID.
        #[arg(long)]
        source: Option<String>,
        /// Show only contests whose full data is cached locally.
        #[arg(long)]
        cached_only: bool,
        /// Maximum number of contests to return.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Show computed standings for a contest (lazily fetching remote data if uncached).
    Show {
        /// Contest ID (`<source_id>::<contest_key>`).
        contest_id: String,
        /// Optional time cutoff in minutes from contest start.
        #[arg(long)]
        at: Option<u64>,
        /// Filter rows by team name substring.
        #[arg(long)]
        team: Option<String>,
        /// Filter rows by organization/school substring.
        #[arg(long)]
        org: Option<String>,
        /// Filter rows by group ID (e.g. `official`, `unofficial`, `girl`).
        #[arg(long)]
        group: Option<String>,
        /// Scoring ruleset (`original`, `icpc`, `ccpc2026`).
        #[arg(long = "rule-set")]
        rule_set: Option<String>,
        /// Do not apply contest freeze (show unfrozen results).
        #[arg(long)]
        no_freeze: bool,
    },
    /// Import a local board file (`.srk.json`, `.zip`) or directory (XCPCIO / CLICS).
    #[command(name = "import-local")]
    ImportLocal {
        /// Path to `.srk.json`, `.zip`, or contest directory.
        path: PathBuf,
    },
    /// Clear all cached board contest payloads (preserves VP history).
    #[command(name = "clear-cache")]
    ClearCache,
}

#[derive(Subcommand)]
pub(crate) enum InfoVpCommand {
    /// Start a new local Virtual Participation (VP) session.
    Start {
        /// Indexed contest ID.
        contest_id: String,
        /// Virtual team display name (default: `Virtual Team`).
        #[arg(long, default_value = "Virtual Team")]
        team: String,
        /// Disable last-hour scoreboard freeze simulation.
        #[arg(long)]
        no_freeze: bool,
        /// Scoring ruleset (`original`, `icpc`, `ccpc2026`).
        #[arg(long = "rule-set")]
        rule_set: Option<String>,
    },
    /// Record a manual submission run in an active VP session.
    Submit {
        /// VP session ID.
        session_id: String,
        /// Problem label (e.g. `A`, `B`) or 0-based index.
        problem_label: String,
        /// Submission verdict (`AC`, `WA`, `TLE`, `MLE`, `RE`, `CE`).
        status: String,
        /// Timestamp in minutes since VP start (defaults to session elapsed time).
        #[arg(long)]
        at: Option<u64>,
    },
    /// Finish a VP session, locking final rank/medal and returning upsolve recommendations.
    /// With a writable workspace, its AC problems are recorded in `training/logs.jsonl`.
    Finish {
        /// VP session ID.
        session_id: String,
    },
    /// List persisted local VP sessions.
    List {
        /// Optional contest ID filter.
        #[arg(long)]
        contest: Option<String>,
        /// Maximum number of sessions to return.
        #[arg(long)]
        limit: Option<usize>,
    },
}

#[derive(Subcommand)]
pub(crate) enum InfoWikiCommand {
    /// Mount a local Markdown / MkDocs / Git checkout directory (zero-copy) and index it.
    Mount {
        /// Path to the local wiki directory (e.g. OI-wiki, CP-Algorithms, or personal notes).
        local_dir: PathBuf,
        /// Optional display name override.
        #[arg(long)]
        name: Option<String>,
    },
    /// Import a `.kpack.tar.zst` archive into `<dataDir>/wiki_packs/` and index it.
    #[command(name = "import-pack")]
    ImportPack {
        /// Path to the `.kpack.tar.zst` archive file.
        file: PathBuf,
    },
    /// List all mounted local directories, imported kpacks, and plugin knowledge packs.
    #[command(name = "list-packs")]
    ListPacks,
    /// Remove a mounted or imported wiki pack (preserves personal notes as orphaned).
    Remove {
        /// Wiki pack ID.
        pack_id: String,
    },
    /// Incrementally sync one wiki pack (or all packs when omitted).
    Sync {
        /// Optional wiki pack ID.
        pack_id: Option<String>,
        /// Force full re-parse regardless of stat/hash cache.
        #[arg(long)]
        force: bool,
    },
    /// Run 3-layer hybrid Chinese FTS5 search across offline wiki packs.
    Search {
        /// Search query (supports 1–2 char CJK, >=3 char trigram, and contest aliases like DP/SAM/BIT).
        query: String,
        /// Optional pack ID filter.
        #[arg(long)]
        pack: Option<String>,
        /// Optional skill node ID filter.
        #[arg(long)]
        skill: Option<String>,
        /// Maximum number of hits to return (default 8, max 50).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Show the outline (TOC), license attribution, linked skills, and notes summary of a wiki doc.
    Toc {
        /// Logical wiki document UID.
        doc_uid: String,
    },
    /// Show a single H2/H3 (or `intro`) section of a wiki document.
    Section {
        /// Logical wiki document UID.
        doc_uid: String,
        /// Section ID (from `toc` or `search`).
        section_id: String,
        /// Optional code language filter (e.g. `cpp`, `python`, or `none`).
        #[arg(long)]
        lang: Option<String>,
        /// Omit parent H1 intro block.
        #[arg(long)]
        no_intro: bool,
        /// Truncate section body to at most this many characters.
        #[arg(long = "max-chars")]
        max_chars: Option<usize>,
    },
    /// Build a pure declarative `.kpack.tar.zst` archive with 64 MiB & CC BY-SA TASL gates.
    #[command(name = "pack-build")]
    PackBuild {
        /// Source directory containing `pack.toml` and docs.
        source_dir: PathBuf,
        /// Output directory for `.kpack.tar.zst` (and optional companion media pack).
        #[arg(long)]
        out: PathBuf,
    },
    /// Manually link a skill tree node ID to a wiki document (`origin = "user"`).
    Link {
        /// Skill tree node ID (e.g. `segtree`).
        skill: String,
        /// Target wiki document UID (e.g. `wd_...`).
        doc_uid: String,
        /// Optional heading anchor ID inside the target document.
        #[arg(long)]
        anchor: Option<String>,
        /// Link kind: `primary` (default) or `reference`.
        #[arg(long, default_value = "primary")]
        kind: String,
    },
    /// Remove a user-created skill-to-wiki link (`origin = "user"`).
    Unlink {
        /// Skill tree node ID.
        skill: String,
        /// Target wiki document UID.
        doc_uid: String,
    },
}

fn info_fatal(err: InfoError) -> Fatal {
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

pub(crate) fn run_info(cli: &Cli, action: &InfoCommand) -> Result<ExitCode, Fatal> {
    if cli.read_only && info_command_is_mutating(action) {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    let data_dir = resolve_data_dir()?;
    let mut svc = if cli.read_only {
        InfoService::open_read_only_or_empty(data_dir.join(DB_FILENAME)).map_err(info_fatal)?
    } else {
        InfoService::open(data_dir.join(DB_FILENAME)).map_err(info_fatal)?
    };
    let pm = PluginManager::new(&data_dir);

    match action {
        InfoCommand::Sources { action } => match action {
            InfoSourcesCommand::List { kind, enabled_only } => {
                if !cli.read_only {
                    let _ = xcpc_app::info::sync_plugins_into_info_service(&pm, &mut svc);
                }
                let parsed_kind = match kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(raw) => Some(SourceKind::from_str(raw).map_err(info_fatal)?),
                    None => None,
                };
                let sources = svc
                    .list_sources(parsed_kind, *enabled_only)
                    .map_err(info_fatal)?;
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
                    .map_err(info_fatal)?;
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
                    .map_err(info_fatal)?;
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
                    .map_err(info_fatal)?;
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
                let source = svc.set_source_enabled(id, true).map_err(info_fatal)?;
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
                let source = svc.set_source_enabled(id, false).map_err(info_fatal)?;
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
                let _ = xcpc_app::info::sync_plugins_into_info_service(&pm, &mut svc);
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
                let source = svc.set_source_filter(id, &filter).map_err(info_fatal)?;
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
        },
        InfoCommand::Sync { source, force } => {
            let results = xcpc_app::info::sync_info_sources_with_host(
                &pm,
                &mut svc,
                source.as_deref(),
                *force,
                Arc::new(UreqHttpClient::new()),
                Arc::new(SystemKeyringStore::new()),
            )
            .map_err(info_fatal)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "results": results,
                    }))
                    .expect("serializable")
                );
            } else if results.is_empty() {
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
            Ok(ExitCode::SUCCESS)
        }
        InfoCommand::Feed { action } => match action {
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
        },
        InfoCommand::Nav { action } => match action {
            InfoNavCommand::List {
                category,
                query,
                pinned,
            } => {
                if !cli.read_only {
                    let _ = xcpc_app::info::sync_plugins_into_info_service(&pm, &mut svc);
                }
                let nav = svc
                    .list_nav(&NavQuery {
                        category: category.clone(),
                        query: query.clone(),
                        pinned_only: *pinned,
                    })
                    .map_err(info_fatal)?;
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
                let entry = svc.add_custom_nav(&input).map_err(info_fatal)?;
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
        },
        InfoCommand::Opml { action } => match action {
            InfoOpmlCommand::Import { file } => {
                let bytes = std::fs::read(file).map_err(|e| Fatal {
                    code: "io",
                    message: format!("failed to read {}: {e}", file.display()),
                    human: None,
                    exit_code: 2,
                })?;
                let report = svc.import_opml_bytes(&bytes).map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "added": report.added,
                            "skipped_duplicates": report.skipped_duplicates,
                            "warnings": report.warnings,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!(
                        "Imported {} feed(s), skipped {} duplicate(s).",
                        report.added.len(),
                        report.skipped_duplicates
                    );
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoOpmlCommand::Export { file } => {
                if cli.read_only
                    && let Some(ws) = open_workspace_optional(cli)?
                {
                    crate::reject_if_inside_read_only_workspace(&ws, file)?;
                }
                let xml = svc.export_opml_string(None).map_err(info_fatal)?;
                if let Some(parent) = file.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(file, xml.as_bytes()).map_err(|e| Fatal {
                    code: "io",
                    message: format!("failed to write {}: {e}", file.display()),
                    human: None,
                    exit_code: 2,
                })?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "file": file.display().to_string(),
                            "bytes": xml.len(),
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("Exported OPML to {}", file.display());
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        InfoCommand::Board { action } => match action {
            InfoBoardCommand::List {
                query,
                year,
                group,
                source,
                cached_only,
                limit,
            } => {
                if !cli.read_only {
                    let _ = xcpc_app::info::sync_plugins_into_info_service(&pm, &mut svc);
                }
                let contests = svc
                    .list_board_contests(&BoardContestQuery {
                        source_id: source.clone(),
                        query: query.clone(),
                        year: *year,
                        group: group.clone(),
                        cached_only: *cached_only,
                        limit: *limit,
                        offset: None,
                    })
                    .map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "contests": contests,
                        }))
                        .expect("serializable")
                    );
                } else if contests.is_empty() {
                    println!("No board contests found.");
                } else {
                    for c in &contests {
                        let cached_mark = if c.is_cached { "cached" } else { "index" };
                        let year_str = c
                            .year
                            .map(|y| y.to_string())
                            .unwrap_or_else(|| "-".to_owned());
                        let group_str = if c.meta.group.is_empty() {
                            "-".to_owned()
                        } else {
                            c.meta.group.join(" / ")
                        };
                        println!(
                            "{}\t{}\t{}\t{}\t{}",
                            c.id, year_str, group_str, cached_mark, c.title
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoBoardCommand::Show {
                contest_id,
                at,
                team,
                org,
                group,
                rule_set,
                no_freeze,
            } => {
                let parsed_rule = match rule_set.as_deref().map(str::trim).filter(|s| !s.is_empty())
                {
                    Some(raw) => BoardRuleSet::from_str(raw).map_err(info_fatal)?,
                    None => BoardRuleSet::Original,
                };
                let data = if cli.read_only {
                    match svc
                        .load_cached_board_contest_data(contest_id)
                        .map_err(info_fatal)?
                    {
                        Some(cached) => cached,
                        None => {
                            if svc
                                .get_board_contest_meta(contest_id)
                                .map_err(info_fatal)?
                                .is_some()
                            {
                                return Err(xcpc_storage::Error::ReadOnly.into());
                            }
                            return Err(Fatal {
                                code: "not_found",
                                message: format!("board contest not found: {contest_id}"),
                                human: None,
                                exit_code: 2,
                            });
                        }
                    }
                } else {
                    xcpc_app::info::ensure_board_contest_data_loaded_with_host(
                        &pm,
                        &svc,
                        contest_id,
                        false,
                        Arc::new(UreqHttpClient::new()),
                        Arc::new(SystemKeyringStore::new()),
                    )
                    .map_err(info_fatal)?
                };
                let cutoff_seconds = at.map(|m| m.saturating_mul(60));
                let apply_freeze = !*no_freeze && cutoff_seconds.is_some();
                let standings = compute_standings(
                    &data,
                    &StandingsOptions {
                        cutoff_seconds,
                        apply_freeze,
                        rule_set: parsed_rule,
                        group_filter: group.as_deref(),
                        team_query: team.as_deref(),
                        org_query: org.as_deref(),
                        virtual_team: None,
                    },
                );
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "standings": standings,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!(
                        "{} (teams={}, rule={}, frozen={})",
                        standings.title,
                        standings.total_teams,
                        standings.rule_set,
                        standings.is_frozen
                    );
                    for row in standings.rows.iter().take(50) {
                        let rank = row
                            .rank
                            .map(|r| r.to_string())
                            .unwrap_or_else(|| "*".to_owned());
                        let medal = row.medal.map(|m| m.as_str()).unwrap_or("-");
                        let org_name = row.organization.as_deref().unwrap_or("-");
                        println!(
                            "#{rank}\t{}\t{}\t{}\t{} ({})",
                            row.team_name, org_name, medal, row.solved, row.penalty_minutes
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoBoardCommand::ImportLocal { path } => {
                let summary = svc.import_local_board(path).map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "contest": summary,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("Imported board contest {} ({})", summary.id, summary.title);
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoBoardCommand::ClearCache => {
                let removed = svc.clear_board_cache().map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "removed": removed,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("Cleared {removed} cached board file(s).");
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        InfoCommand::Vp { action } => {
            let ws = open_workspace_optional(cli)?;
            if let Some(ref w) = ws
                && !w.is_read_only()
            {
                let info_db_path = data_dir.join(DB_FILENAME);
                let _ = xcpc_app::vp_store::migrate_legacy_vp_sessions(w, &info_db_path, &[]);
            }
            let vp_fatal = |(code, message): (String, String)| -> Fatal {
                let static_code: &'static str = match code.as_str() {
                    "read_only" => "read_only",
                    "not_found" => "not_found",
                    "validation" => "validation",
                    _ => "vp_error",
                };
                Fatal {
                    code: static_code,
                    message,
                    human: None,
                    exit_code: 2,
                }
            };
            match action {
                InfoVpCommand::Start {
                    contest_id,
                    team,
                    no_freeze,
                    rule_set,
                } => {
                    let parsed_rule =
                        match rule_set.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                            Some(raw) => BoardRuleSet::from_str(raw).map_err(info_fatal)?,
                            None => BoardRuleSet::Original,
                        };
                    let session = xcpc_app::vp_store::start_vp(
                        ws.as_ref(),
                        &svc,
                        contest_id,
                        team,
                        !*no_freeze,
                        parsed_rule,
                    )
                    .map_err(vp_fatal)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "session": session,
                            }))
                            .expect("serializable")
                        );
                    } else {
                        println!(
                            "Started VP session {} for {} (team={})",
                            session.id, session.contest_title, session.team_name
                        );
                    }
                    Ok(ExitCode::SUCCESS)
                }
                InfoVpCommand::Submit {
                    session_id,
                    problem_label,
                    status,
                    at,
                } => {
                    let parsed_status = BoardRunStatus::from_str(status).map_err(info_fatal)?;
                    let session = xcpc_app::vp_store::get_vp_session(ws.as_ref(), &svc, session_id)
                        .map_err(vp_fatal)?
                        .ok_or_else(|| Fatal {
                            code: "not_found",
                            message: format!("VP session not found: {session_id}"),
                            human: None,
                            exit_code: 2,
                        })?;
                    let summary = svc
                        .get_board_contest_meta(&session.contest_id)
                        .map_err(info_fatal)?
                        .ok_or_else(|| Fatal {
                            code: "not_found",
                            message: format!("board contest not found: {}", session.contest_id),
                            human: None,
                            exit_code: 2,
                        })?;
                    let mut meta = summary.meta;
                    meta.ensure_problem_labels();
                    let problem_index =
                        meta.resolve_problem_index(problem_label)
                            .ok_or_else(|| Fatal {
                                code: "validation",
                                message: format!(
                                    "unknown problem label '{problem_label}' for contest {}",
                                    summary.id
                                ),
                                human: None,
                                exit_code: 2,
                            })?;
                    let timestamp_seconds = at
                        .map(|m| m.saturating_mul(60))
                        .unwrap_or(session.elapsed_seconds);
                    let run = xcpc_app::vp_store::add_vp_run(
                        ws.as_ref(),
                        &svc,
                        session_id,
                        problem_index,
                        timestamp_seconds,
                        parsed_status,
                        Some("manual"),
                        None,
                    )
                    .map_err(vp_fatal)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "run": run,
                            }))
                            .expect("serializable")
                        );
                    } else {
                        println!(
                            "Recorded VP run {} ({} {} at {}m)",
                            run.id,
                            problem_label,
                            run.status,
                            run.timestamp_seconds / 60
                        );
                    }
                    Ok(ExitCode::SUCCESS)
                }
                InfoVpCommand::Finish { session_id } => {
                    let session = xcpc_app::vp_store::get_vp_session(ws.as_ref(), &svc, session_id)
                        .map_err(vp_fatal)?
                        .ok_or_else(|| Fatal {
                            code: "not_found",
                            message: format!("VP session not found: {session_id}"),
                            human: None,
                            exit_code: 2,
                        })?;
                    let _ = xcpc_app::info::ensure_board_contest_data_loaded_with_host(
                        &pm,
                        &svc,
                        &session.contest_id,
                        false,
                        Arc::new(UreqHttpClient::new()),
                        Arc::new(SystemKeyringStore::new()),
                    )
                    .map_err(info_fatal)?;
                    let summary =
                        xcpc_app::vp_store::finish_vp(ws.as_ref(), &svc, session_id, None)
                            .map_err(vp_fatal)?;
                    if let Some(ref w) = ws
                        && !w.is_read_only()
                    {
                        let _ = xcpc_app::practice::record_vp_acs(&svc, w, session_id);
                    }
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "summary": summary,
                            }))
                            .expect("serializable")
                        );
                    } else {
                        let rank = summary
                            .session
                            .final_rank
                            .map(|r| format!("#{r}"))
                            .unwrap_or_else(|| "-".to_owned());
                        let medal = summary
                            .session
                            .final_medal
                            .map(|m| m.as_str())
                            .unwrap_or("none");
                        println!(
                            "Finished VP {} ({}) — rank={}, medal={}, solved={}, penalty={}m",
                            summary.session.id,
                            summary.session.contest_title,
                            rank,
                            medal,
                            summary.session.solved_count,
                            summary.session.penalty_minutes
                        );
                    }
                    Ok(ExitCode::SUCCESS)
                }
                InfoVpCommand::List { contest, limit } => {
                    let sessions = xcpc_app::vp_store::list_vp_sessions(
                        ws.as_ref(),
                        &svc,
                        contest.as_deref(),
                        *limit,
                    )
                    .map_err(vp_fatal)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "sessions": sessions,
                            }))
                            .expect("serializable")
                        );
                    } else if sessions.is_empty() {
                        println!("No VP sessions found.");
                    } else {
                        for s in &sessions {
                            let status = if s.ended_at.is_some() {
                                "finished"
                            } else {
                                "active"
                            };
                            let rank = s
                                .final_rank
                                .map(|r| format!("#{r}"))
                                .unwrap_or_else(|| "-".to_owned());
                            let medal = s.final_medal.map(|m| m.as_str()).unwrap_or("-");
                            println!(
                                "{}\t{}\t{}\t{}\t{}\t{} ({})",
                                s.id,
                                status,
                                s.contest_title,
                                s.team_name,
                                rank,
                                s.solved_count,
                                medal
                            );
                        }
                    }
                    Ok(ExitCode::SUCCESS)
                }
            }
        }
        InfoCommand::Wiki { action } => match action {
            InfoWikiCommand::Mount { local_dir, name } => {
                let (pack, report) = svc
                    .wiki_mount_local(local_dir, name.as_deref())
                    .map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "pack": pack,
                            "report": report,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!(
                        "Mounted wiki pack {} ({}) — {} docs, {} chunks ({} ms)",
                        pack.pack_id,
                        pack.name,
                        pack.doc_count,
                        report.chunks_indexed,
                        report.elapsed_ms
                    );
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::ImportPack { file } => {
                let (pack, report) = svc.wiki_import_kpack(file).map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "pack": pack,
                            "report": report,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!(
                        "Imported wiki kpack {} ({}) — {} docs, {} chunks ({} ms)",
                        pack.pack_id,
                        pack.name,
                        pack.doc_count,
                        report.chunks_indexed,
                        report.elapsed_ms
                    );
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::ListPacks => {
                if !cli.read_only {
                    let _ = xcpc_app::info::sync_knowledge_packs_into_info_service(&pm, &mut svc);
                }
                let packs = svc.wiki_list_packs().map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "packs": packs,
                        }))
                        .expect("serializable")
                    );
                } else if packs.is_empty() {
                    println!("No wiki packs mounted.");
                } else {
                    for p in &packs {
                        println!(
                            "{}\t{}\t{}\t{} docs\t{}",
                            p.pack_id, p.kind, p.layout_flavor, p.doc_count, p.name
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::Remove { pack_id } => {
                let removed = svc.wiki_remove_pack(pack_id).map_err(info_fatal)?;
                if !removed {
                    return Err(Fatal {
                        code: "not_found",
                        message: format!("wiki pack not found: {pack_id}"),
                        human: None,
                        exit_code: 2,
                    });
                }
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "removed": pack_id,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("Removed wiki pack {pack_id}");
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::Sync { pack_id, force } => {
                let _ = xcpc_app::info::sync_knowledge_packs_into_info_service(&pm, &mut svc);
                let reports = svc
                    .wiki_sync(pack_id.as_deref(), *force)
                    .map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "reports": reports,
                        }))
                        .expect("serializable")
                    );
                } else if reports.is_empty() {
                    println!("No wiki packs to sync.");
                } else {
                    for r in &reports {
                        println!(
                            "{}\tscanned={} parsed={} skipped_stat={} skipped_hash={} chunks={} ({} ms)",
                            r.pack_id,
                            r.files_scanned,
                            r.files_parsed,
                            r.files_skipped_stat,
                            r.files_skipped_hash,
                            r.chunks_indexed,
                            r.elapsed_ms
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::Search {
                query,
                pack,
                skill,
                limit,
            } => {
                let hits = svc
                    .wiki_search(&WikiSearchQuery {
                        query: query.clone(),
                        pack_id: pack.clone(),
                        skill_node_id: skill.clone(),
                        limit: *limit,
                    })
                    .map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "hits": hits,
                        }))
                        .expect("serializable")
                    );
                } else if hits.is_empty() {
                    println!("No wiki results for '{query}'.");
                } else {
                    for h in &hits {
                        println!(
                            "{}\t{}\t{} ({}) — {}",
                            h.doc_uid, h.section_id, h.heading_path, h.pack_id, h.excerpt
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::Toc { doc_uid } => {
                let toc = svc.wiki_get_toc(doc_uid).map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "toc": toc,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("# {} ({} / {})", toc.title, toc.pack_id, toc.rel_path);
                    if let Some(ref lic) = toc.license {
                        println!("License: {lic}");
                    }
                    if !toc.skill_links.is_empty() {
                        let ids: Vec<&str> = toc
                            .skill_links
                            .iter()
                            .map(|l| l.skill_node_id.as_str())
                            .collect();
                        println!("Skills: {}", ids.join(", "));
                    }
                    for s in &toc.sections {
                        let langs = if s.code_languages.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", s.code_languages.join(","))
                        };
                        println!(
                            "  {}\t{} (~{} tok){}",
                            s.section_id, s.heading_path, s.est_tokens, langs
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::Section {
                doc_uid,
                section_id,
                lang,
                no_intro,
                max_chars,
            } => {
                let section = svc
                    .wiki_get_section(doc_uid, section_id, !*no_intro, lang.as_deref(), *max_chars)
                    .map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "section": section,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!("# {} ({})", section.heading_path, section.section_id);
                    if let Some(ref intro) = section.intro_md {
                        println!("\n{intro}\n");
                    }
                    println!("{}", section.body_md);
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::PackBuild { source_dir, out } => {
                let report = svc.wiki_pack_build(source_dir, out).map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "report": report,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!(
                        "Built kpack {} -> {} ({} bytes, {} files)",
                        report.pack_id, report.main_archive, report.main_bytes, report.file_count
                    );
                    if let Some(ref media) = report.media_archive {
                        println!(
                            "  Media companion -> {} ({} bytes, {} files)",
                            media, report.media_bytes, report.media_file_count
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::Link {
                skill,
                doc_uid,
                anchor,
                kind,
            } => {
                let link = svc
                    .wiki_link_skill(skill, doc_uid, anchor.as_deref(), Some(kind.as_str()))
                    .map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "link": link,
                        }))
                        .expect("serializable")
                    );
                } else {
                    println!(
                        "Linked skill '{}' -> {} (origin: {}, kind: {})",
                        link.skill_node_id, link.target_doc_uid, link.origin, link.link_kind
                    );
                }
                Ok(ExitCode::SUCCESS)
            }
            InfoWikiCommand::Unlink { skill, doc_uid } => {
                let deleted = svc.wiki_unlink_skill(skill, doc_uid).map_err(info_fatal)?;
                if cli.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "deleted": deleted,
                        }))
                        .expect("serializable")
                    );
                } else if deleted {
                    println!("Removed user skill link '{}' -> {}", skill, doc_uid);
                } else {
                    println!(
                        "No user skill link found for '{}' -> {} (builtin/pack links are managed by their pack)",
                        skill, doc_uid
                    );
                }
                Ok(ExitCode::SUCCESS)
            }
        },
    }
}
