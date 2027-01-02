//! Phase 9A desktop/application bridge for the Info Hub (`<dataDir>/info.db`).
//!
//! Aggregates native RSS/Atom/JSON/OPML/Nav sources, Tier-2 declarative feed descriptors,
//! and Tier-3 `info_source` plugins (`[[nav_packs]]`, `[[declarative_feeds]]`,
//! `[[info_feeds]]`, `nav_dynamic = true`) behind serde-serializable facade methods on [`State`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use xcpc_info::{
    BoardContestData, BoardContestMeta, BoardContestQuery, BoardMedalConfig, BoardRuleSet,
    BoardRun, BoardRunStatus, BoardTeam, ContentFormat, CustomNavInput, CustomNavPatch,
    DB_FILENAME, DEFAULT_BOARD_DURATION_SECONDS, DEFAULT_BOARD_FROZEN_SECONDS,
    DEFAULT_BOARD_PENALTY_MINUTES, DEFAULT_TTL_SECONDS, DeclarativeExtractSpec,
    DeclarativeFeedSpec, DeclarativeMode, FeedItemInput, FeedQuery, FetchOptions, FetchOutcome,
    InfoError, InfoService, InfoSource, LocalizedText as InfoLocalizedText, MAX_BOARD_BYTES,
    MAX_SYNC_CONCURRENCY, NavCategoryInput, NavColumnLabels as InfoNavColumnLabels, NavEntryInput,
    NavLayout, NavPayloadInput, NavQuery, SourceKind, StandingsOptions, SyncResult, SyncStatus,
    WikiPackKind, WikiSearchQuery, build_board_tree, compute_standings, fetch_clics_contest_remote,
    fetch_xcpcio_contest_remote, pair_board_warmups, parse_srk_bytes, team_timeline,
};
use xcpc_plugin::{
    CredentialStore, DeclarativeFeedMode as PluginDeclarativeMode, HttpClient,
    InfoFeedFetchContext, InfoFeedItemInput, InfoNavFetchResult, InstalledPlugin,
    KnowledgePackTargetKind, NavColumnLabels as PluginNavColumnLabels, NavPackDocument,
    PluginBoardContestContext, PluginBoardContestData, PluginBoardIndexContext,
    PluginBoardIndexEntry, PluginBoardMedals, PluginCapability, PluginManager, SystemKeyringStore,
    UreqHttpClient, load_info_pack_from_dir,
};
use xcpc_storage::Workspace;

use crate::info_types::{
    BoardCacheClearResultJs, BoardContestSummaryJs, BoardContestSummaryResultJs,
    BoardContestsResultJs, BoardDirectoryResultJs, BoardStandingsJs, BoardStandingsResultJs,
    BoardTeamTimelineResultJs, BoardTypeTabJs, CustomNavEntryJs, CustomNavEntryResultJs,
    CustomNavInputJs, CustomNavPatchJs, InfoIconsResultJs, InfoItemJs, InfoItemSummaryJs,
    InfoItemsResultJs, InfoMarkAllReadResultJs, InfoNavListResultJs, InfoOpmlExportResultJs,
    InfoOpmlImportResultJs, InfoRenderedItemResultJs, InfoSourceJs, InfoSourceResultJs,
    InfoSourcesResultJs, InfoSyncResultJs, InfoSyncResultsJs, NavListJs, OpmlImportReportJs,
    SkillWikiLinkJs, TeamTimelineEntryJs, VpAddRunInputJs, VpFinishSummaryJs,
    VpFinishSummaryResultJs, VpRunJs, VpRunResultJs, VpRunsResultJs, VpSessionJs,
    VpSessionResultJs, VpSessionsResultJs, VpSettingsPatchJs, VpStartInputJs, VpUpdateRunPatchJs,
    WikiAssetPayloadJs, WikiAssetResultJs, WikiDocJs, WikiDocResultJs, WikiDocTocJs, WikiNavNodeJs,
    WikiNavResultJs, WikiPackActionResultJs, WikiPackJs, WikiPacksResultJs, WikiProgressJs,
    WikiResolvePathResultJs, WikiSearchHitJs, WikiSearchResultJs, WikiSkillLinkResultJs,
    WikiSkillLinksResultJs, WikiSkillResolutionJs, WikiSkillResolutionResultJs, WikiSkillSnippetJs,
    WikiSyncReportJs, WikiSyncResultJs, WikiUnlinkSkillResultJs,
};
use crate::render_doc_types::FeedRenderDocJs;
use crate::state::State;
use crate::training_types::LocalizedTextJs;
use crate::types::ActionResult;

pub(crate) fn info_err_code(err: &InfoError) -> &'static str {
    match err {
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
    }
}

/// `(done, total)` of the wiki sync running now, if any.
static WIKI_PROGRESS: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);

/// Clears the progress slot when the sync it tracks ends (even on error).
struct WikiProgressGuard;

impl Drop for WikiProgressGuard {
    fn drop(&mut self) {
        *WIKI_PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn attach_wiki_progress(svc: &mut InfoService) -> WikiProgressGuard {
    *WIKI_PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = Some((0, 0));
    svc.set_wiki_progress(Box::new(|done, total| {
        *WIKI_PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = Some((done, total));
    }));
    WikiProgressGuard
}

fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn convert_localized(lt: &xcpc_domain::LocalizedText) -> InfoLocalizedText {
    match lt {
        xcpc_domain::LocalizedText::Plain(s) => InfoLocalizedText::Plain(s.clone()),
        xcpc_domain::LocalizedText::Map(map) => InfoLocalizedText::Map {
            zh: map.get("zh").cloned(),
            en: map.get("en").cloned(),
        },
    }
}

fn default_localized_name(lt: &xcpc_domain::LocalizedText, fallback: &str) -> InfoLocalizedText {
    if lt.resolve("zh").trim().is_empty() {
        InfoLocalizedText::Plain(fallback.to_owned())
    } else {
        convert_localized(lt)
    }
}

fn convert_column_labels(labels: Option<&PluginNavColumnLabels>) -> Option<InfoNavColumnLabels> {
    let l = labels?;
    let converted = InfoNavColumnLabels {
        copy: l.copy.as_ref().map(convert_localized),
        meta: l.meta.as_ref().map(convert_localized),
        note: l.note.as_ref().map(convert_localized),
    };
    (!converted.is_empty()).then_some(converted)
}

fn parse_nav_layout(raw: Option<&str>) -> NavLayout {
    raw.and_then(|s| NavLayout::from_str(s).ok())
        .unwrap_or_default()
}

fn nav_pack_to_payload(doc: &NavPackDocument, root: &Path) -> NavPayloadInput {
    let categories = doc
        .categories
        .iter()
        .map(|c| NavCategoryInput {
            id: c.id.clone(),
            name: convert_localized(&c.name),
            order: c.order,
            layout: parse_nav_layout(c.layout.as_deref()),
            column_labels: convert_column_labels(c.column_labels.as_ref()),
        })
        .collect();
    let entries = doc
        .entries
        .iter()
        .map(|e| NavEntryInput {
            id: e.id.clone(),
            category: e.category.clone(),
            title: e.title.clone(),
            url: e.url.clone(),
            description: convert_localized(&e.description),
            tags: e.tags.clone(),
            sort_order: None,
            copy_value: e.copy_value.clone(),
            copy_label: e.copy_label.as_ref().map(convert_localized),
            meta: e.meta.as_ref().map(convert_localized),
            note: e.note.as_ref().map(convert_localized),
            detail: e.detail.as_ref().map(convert_localized),
            icon: e
                .icon
                .as_deref()
                .and_then(|icon| bundled_or_remote_icon(root, icon)),
        })
        .collect();
    NavPayloadInput {
        categories,
        entries,
    }
}

/// Bundled icons are embedded as `data:` URIs at ingest (the UI never reads plugin files);
/// `https://` icons are kept as URLs for the favicon cache to fetch.
fn bundled_or_remote_icon(root: &Path, icon: &str) -> Option<String> {
    let icon = icon.trim();
    if icon.starts_with("https://") {
        return Some(icon.to_owned());
    }
    xcpc_info::load_bundled_icon(root, icon)
        .ok()
        .map(|data| data.to_data_uri())
}

/// Script-provided icons may only point at `https://` images.
fn remote_icon(icon: &str) -> Option<String> {
    let icon = icon.trim();
    icon.starts_with("https://").then(|| icon.to_owned())
}

fn dynamic_nav_to_payload(res: &InfoNavFetchResult) -> NavPayloadInput {
    let categories = res
        .categories
        .iter()
        .map(|c| NavCategoryInput {
            id: c.id.clone(),
            name: convert_localized(&c.name),
            order: c.order,
            layout: parse_nav_layout(c.layout.as_deref()),
            column_labels: convert_column_labels(c.column_labels.as_ref()),
        })
        .collect();
    let entries = res
        .entries
        .iter()
        .map(|e| NavEntryInput {
            id: e.id.clone(),
            category: e.category.clone(),
            title: e.title.clone(),
            url: e.url.clone(),
            description: convert_localized(&e.description),
            tags: e.tags.clone(),
            sort_order: None,
            copy_value: e.copy_value.clone(),
            copy_label: e.copy_label.as_ref().map(convert_localized),
            meta: e.meta.as_ref().map(convert_localized),
            note: e.note.as_ref().map(convert_localized),
            detail: e.detail.as_ref().map(convert_localized),
            icon: e.icon.as_deref().and_then(remote_icon),
        })
        .collect();
    NavPayloadInput {
        categories,
        entries,
    }
}

fn plugin_feed_item_to_input(item: &InfoFeedItemInput) -> FeedItemInput {
    let content_format = match item.content_format.as_deref() {
        Some("markdown") | Some("md") => ContentFormat::Markdown,
        Some("text") | Some("plain") => ContentFormat::Text,
        _ => ContentFormat::Html,
    };
    FeedItemInput {
        id: Some(item.id.clone()),
        title: item.title.clone(),
        url: item.url.clone(),
        author: item.author.clone(),
        published_at: item.published_at,
        summary: item.summary.clone(),
        content: item.content.clone(),
        content_format,
        tags: item.tags.clone(),
    }
}

/// Auto-detects or parses a native remote board source kind (`xcpcio` | `clics` | `srk`).
pub fn resolve_board_source_kind(url: &str, kind: Option<&str>) -> Result<SourceKind, InfoError> {
    if let Some(raw) = kind.map(str::trim).filter(|s| !s.is_empty()) {
        return match raw.to_ascii_lowercase().as_str() {
            "xcpcio" | "xcpcio_board" => Ok(SourceKind::XcpcioBoard),
            "clics" | "clics_board" => Ok(SourceKind::ClicsBoard),
            "srk" | "srk_board" | "rankland" => Ok(SourceKind::SrkBoard),
            other => Err(InfoError::InvalidSource(format!(
                "unknown board source kind '{other}' (expected xcpcio|clics|srk)"
            ))),
        };
    }
    let lower = url.trim().to_ascii_lowercase();
    let path_part = lower.split('?').next().unwrap_or(&lower);
    if path_part.ends_with(".srk.json") || path_part.ends_with(".srk") {
        Ok(SourceKind::SrkBoard)
    } else if path_part.contains("/api/v4") || path_part.ends_with("/contests") {
        Ok(SourceKind::ClicsBoard)
    } else {
        Ok(SourceKind::XcpcioBoard)
    }
}

fn plugin_board_index_entry_to_meta(
    source_id: &str,
    entry: &PluginBoardIndexEntry,
) -> BoardContestMeta {
    let id = if entry.id.contains("::") {
        entry.id.clone()
    } else {
        format!("{source_id}::{}", entry.id)
    };
    let mut extra = BTreeMap::new();
    if let Some(ref proto) = entry.protocol {
        extra.insert("protocol".to_owned(), Value::String(proto.clone()));
    }
    if let Some(ref url) = entry.url {
        extra.insert("url".to_owned(), Value::String(url.clone()));
    }
    if !entry.tags.is_empty() {
        extra.insert(
            "tags".to_owned(),
            Value::Array(entry.tags.iter().cloned().map(Value::String).collect()),
        );
    }
    let mut meta = BoardContestMeta {
        id,
        source_id: source_id.to_owned(),
        title: entry.title.clone(),
        year: entry.year,
        group: entry
            .group
            .iter()
            .map(|g| g.trim().to_owned())
            .filter(|g| !g.is_empty())
            .take(2)
            .collect(),
        short_title: entry
            .short_title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned),
        index_order: None,
        start_time: entry.start_time,
        duration_seconds: entry
            .duration_seconds
            .unwrap_or(DEFAULT_BOARD_DURATION_SECONDS),
        frozen_seconds: entry.frozen_seconds.unwrap_or(DEFAULT_BOARD_FROZEN_SECONDS),
        problem_count: entry.problem_count.unwrap_or(0),
        problem_labels: Vec::new(),
        penalty_minutes: DEFAULT_BOARD_PENALTY_MINUTES,
        medals: None,
        groups: BTreeMap::new(),
        data_url: entry.data_url.clone(),
        extra,
    };
    meta.ensure_problem_labels();
    meta
}

fn convert_plugin_board_medals(medals: &PluginBoardMedals) -> Option<BoardMedalConfig> {
    if medals.gold.is_some() || medals.silver.is_some() || medals.bronze.is_some() {
        return Some(BoardMedalConfig::Count {
            gold: medals.gold.unwrap_or(0) as usize,
            silver: medals.silver.unwrap_or(0) as usize,
            bronze: medals.bronze.unwrap_or(0) as usize,
        });
    }
    if medals.gold_ratio.is_some() || medals.silver_ratio.is_some() || medals.bronze_ratio.is_some()
    {
        return Some(BoardMedalConfig::Ratio {
            gold: medals.gold_ratio.unwrap_or(0.0),
            silver: medals.silver_ratio.unwrap_or(0.0),
            bronze: medals.bronze_ratio.unwrap_or(0.0),
        });
    }
    None
}

fn plugin_board_contest_to_data(
    source_id: &str,
    contest_id: &str,
    existing_meta: Option<&BoardContestMeta>,
    raw: &PluginBoardContestData,
) -> BoardContestData {
    let mut groups = BTreeMap::new();
    for g in &raw.meta.groups {
        groups.insert(g.id.clone(), g.name.clone());
    }
    let mut extra = existing_meta.map(|m| m.extra.clone()).unwrap_or_default();
    if let Some(ref url) = raw.meta.url {
        extra.insert("url".to_owned(), Value::String(url.clone()));
    }
    let mut meta = BoardContestMeta {
        id: contest_id.to_owned(),
        source_id: source_id.to_owned(),
        title: raw.meta.title.clone(),
        year: raw.meta.year.or_else(|| existing_meta.and_then(|m| m.year)),
        group: existing_meta.map(|m| m.group.clone()).unwrap_or_default(),
        short_title: existing_meta.and_then(|m| m.short_title.clone()),
        index_order: existing_meta.and_then(|m| m.index_order),
        start_time: raw
            .meta
            .start_time
            .or_else(|| existing_meta.and_then(|m| m.start_time)),
        duration_seconds: raw.meta.duration_seconds,
        frozen_seconds: raw.meta.frozen_seconds,
        problem_count: raw.meta.problem_count,
        problem_labels: raw.meta.problem_labels.clone(),
        penalty_minutes: u64::from(raw.meta.penalty_minutes),
        medals: raw
            .meta
            .medals
            .as_ref()
            .and_then(convert_plugin_board_medals),
        groups,
        data_url: existing_meta.and_then(|m| m.data_url.clone()),
        extra,
    };
    meta.ensure_problem_labels();

    let teams = raw
        .teams
        .iter()
        .map(|t| BoardTeam {
            team_id: t.team_id.clone(),
            name: t.name.clone(),
            organization: t.organization.clone(),
            members: t.members.clone(),
            groups: t.groups.clone(),
        })
        .collect();
    let runs = raw
        .runs
        .iter()
        .map(|r| BoardRun {
            run_id: r.run_id.clone(),
            team_id: r.team_id.clone(),
            problem_index: r.problem_index,
            timestamp_seconds: r.timestamp_seconds,
            status: BoardRunStatus::parse_lenient(&r.status),
        })
        .collect();

    BoardContestData { meta, teams, runs }
}

fn parse_plugin_source_id(full_id: &str) -> Option<(&str, &str)> {
    let rest = full_id.strip_prefix("plugin:")?;
    rest.split_once('/')
}

/// Synchronizes all installed `info_source` plugins into `info.db`:
/// - Uninstalled plugins are removed via `uninstall_plugin_sources`.
/// - Pure declarative `[[nav_packs]]` are upserted as `plugin_nav` and ingested from disk.
/// - Pure declarative `[[declarative_feeds]]` are upserted as `declarative_feed` with `config_json`.
/// - Dynamic `[[info_feeds]]` and `nav_dynamic = true` are upserted as `plugin_feed` / `plugin_nav`.
/// - Disabled or `pending_trust` plugins have their sources marked `enabled = false` (preserving starred items).
pub fn sync_plugins_into_info_service(
    pm: &PluginManager,
    svc: &mut InfoService,
) -> Result<(), InfoError> {
    let plugins = match pm.list_plugins() {
        Ok(list) => list,
        Err(_) => return Ok(()),
    };

    let info_plugins: Vec<InstalledPlugin> = plugins
        .into_iter()
        .filter(|p| p.manifest.has_capability(PluginCapability::InfoSource))
        .collect();

    let installed_ids: HashSet<&str> = info_plugins
        .iter()
        .map(|p| p.manifest.id.as_str())
        .collect();

    // Snapshot existing plugin sources so we can clean up removed plugins and preserve per-source
    // disable toggles while the parent plugin remains enabled & trusted.
    let existing_sources = svc.list_sources(None, false)?;
    let mut existing_enabled: HashMap<String, bool> = HashMap::new();
    let mut stale_plugin_ids: HashSet<String> = HashSet::new();

    for src in &existing_sources {
        if let Some(ref pid) = src.plugin_id {
            existing_enabled.insert(src.id.clone(), src.enabled);
            if !installed_ids.contains(pid.as_str()) {
                stale_plugin_ids.insert(pid.clone());
            }
        }
    }

    for stale_pid in stale_plugin_ids {
        let _ = svc.uninstall_plugin_sources(&stale_pid);
    }

    for plugin in &info_plugins {
        let pid = &plugin.manifest.id;
        let plugin_active = plugin.enabled && !plugin.pending_trust;
        let mut current_source_ids: HashSet<String> = HashSet::new();

        // 1. Pure declarative [[nav_packs]] and [[declarative_feeds]]
        if (!plugin.manifest.nav_packs.is_empty() || !plugin.manifest.declarative_feeds.is_empty())
            && let Some(ref root) = plugin.local_dir
        {
            match load_info_pack_from_dir(root, &plugin.manifest) {
                Ok(single) => {
                    for np in &single.nav_packs {
                        let full_id = format!("plugin:{pid}/{}", np.pack_id);
                        let enabled = if plugin_active {
                            existing_enabled.get(&full_id).copied().unwrap_or(true)
                        } else {
                            false
                        };
                        let name = default_localized_name(&np.name, &np.pack_id);
                        let src = svc.upsert_plugin_source(
                            pid,
                            &np.pack_id,
                            SourceKind::PluginNav,
                            name.clone(),
                            None,
                            enabled,
                        )?;
                        if plugin_active && enabled {
                            let payload = nav_pack_to_payload(&np.document, root);
                            let _ = svc.ingest_plugin_nav(&src.id, &payload);
                        }
                        current_source_ids.insert(full_id);
                    }

                    for df in &single.declarative_feeds {
                        let full_id = format!("plugin:{pid}/{}", df.feed_id);
                        let enabled = if plugin_active {
                            existing_enabled.get(&full_id).copied().unwrap_or(true)
                        } else {
                            false
                        };
                        let name = if df.name.resolve("zh").trim().is_empty() {
                            convert_localized(&df.descriptor.name)
                        } else {
                            convert_localized(&df.name)
                        };
                        let spec = DeclarativeFeedSpec {
                            schema_version: df.descriptor.schema_version,
                            id: df.feed_id.clone(),
                            name,
                            url: df.descriptor.url.clone(),
                            mode: match df.descriptor.mode {
                                PluginDeclarativeMode::Html => DeclarativeMode::Html,
                                PluginDeclarativeMode::Json => DeclarativeMode::Json,
                            },
                            ttl_seconds: df
                                .descriptor
                                .ttl_seconds
                                .map(|t| t as i64)
                                .unwrap_or(DEFAULT_TTL_SECONDS),
                            extract: DeclarativeExtractSpec {
                                item_selector: df.descriptor.extract.item_selector.clone(),
                                title: df.descriptor.extract.title.clone(),
                                url: df.descriptor.extract.url.clone(),
                                published_at: df.descriptor.extract.published_at.clone(),
                                summary: df.descriptor.extract.summary.clone(),
                            },
                        };
                        let src = svc.add_declarative_feed(&spec, Some(pid))?;
                        if !enabled {
                            let _ = svc.set_source_enabled(&src.id, false);
                        }
                        current_source_ids.insert(full_id);
                    }
                }
                Err(err) => {
                    // Register declared sources as disabled or record error without aborting sync.
                    for np in &plugin.manifest.nav_packs {
                        let full_id = format!("plugin:{pid}/{}", np.id);
                        let name = default_localized_name(&np.name, &np.id);
                        if let Ok(src) = svc.upsert_plugin_source(
                            pid,
                            &np.id,
                            SourceKind::PluginNav,
                            name.clone(),
                            None,
                            false,
                        ) {
                            let _ = svc.record_plugin_sync_error(&src.id, &err.to_string());
                        }
                        current_source_ids.insert(full_id);
                    }
                }
            }
        }

        // 2. Dynamic [[info_feeds]]
        for feed in &plugin.manifest.info_feeds {
            let full_id = format!("plugin:{pid}/{}", feed.id);
            let enabled = if plugin_active {
                existing_enabled.get(&full_id).copied().unwrap_or(true)
            } else {
                false
            };
            let name = default_localized_name(&feed.name, &feed.id);
            let initial_filter = xcpc_info::SourceFilter {
                exclude_keywords: feed.default_exclude_keywords.clone(),
                include_keywords: Vec::new(),
            };
            let _ = svc.upsert_plugin_source_with_filter(
                pid,
                &feed.id,
                SourceKind::PluginFeed,
                &name,
                feed.ttl_seconds.map(|t| t as i64),
                enabled,
                initial_filter,
            )?;
            current_source_ids.insert(full_id);
        }

        // 3. Dynamic nav_dynamic = true
        if plugin.manifest.nav_dynamic.unwrap_or(false) {
            let full_id = format!("plugin:{pid}/nav");
            let enabled = if plugin_active {
                existing_enabled.get(&full_id).copied().unwrap_or(true)
            } else {
                false
            };
            let _ = svc.upsert_plugin_source(
                pid,
                "nav",
                SourceKind::PluginNav,
                &plugin.manifest.name,
                None,
                enabled,
            )?;
            current_source_ids.insert(full_id);
        }

        // 4. Dynamic [[board_sources]] (Phase 9B)
        for board_src in &plugin.manifest.board_sources {
            let full_id = format!("plugin:{pid}/{}", board_src.id);
            let enabled = if plugin_active {
                existing_enabled.get(&full_id).copied().unwrap_or(true)
            } else {
                false
            };
            let name = default_localized_name(&board_src.name, &board_src.id);
            let _ = svc.upsert_plugin_source(
                pid,
                &board_src.id,
                SourceKind::PluginBoard,
                name,
                None,
                enabled,
            )?;
            current_source_ids.insert(full_id);
        }

        if !plugin_active {
            let _ = svc.set_plugin_enabled(pid, false);
        }

        // Clean up any sources that belonged to this plugin in an older version but were removed
        // from its manifest (only remove nav/non-feed or unstarred if manifest dropped them).
        for src in &existing_sources {
            if src.plugin_id.as_deref() == Some(pid.as_str())
                && !current_source_ids.contains(&src.id)
            {
                let _ = svc.remove_source(&src.id);
            }
        }
    }

    // 5. Pure declarative `knowledge_pack` plugins (Phase 9C)
    sync_knowledge_packs_into_info_service(pm, svc)?;

    Ok(())
}

/// Synchronizes all enabled pure-declarative `knowledge_pack` plugins into `InfoService`'s
/// offline wiki index (`wiki_index.db`), removing stale plugin packs (while preserving user
/// notes as `orphaned`).
pub fn sync_knowledge_packs_into_info_service(
    pm: &PluginManager,
    svc: &mut InfoService,
) -> Result<(), InfoError> {
    let loaded = pm.load_knowledge_packs();
    let existing_packs = svc.wiki_list_packs()?;

    let mut active_plugin_pack_ids: HashSet<String> = HashSet::new();
    let existing_by_id: HashMap<String, xcpc_info::WikiPack> = existing_packs
        .iter()
        .filter(|p| p.kind == WikiPackKind::PluginPack)
        .map(|p| (p.pack_id.clone(), p.clone()))
        .collect();

    for kp in &loaded.packs {
        let effective_pack_id = if !kp.pack_id.trim().is_empty() {
            kp.pack_id.trim().to_owned()
        } else {
            format!("plugin-{}", kp.plugin_id)
        };
        active_plugin_pack_ids.insert(effective_pack_id.clone());

        // Avoid re-extracting or re-scanning unchanged plugin packs on every listing/sync.
        if let Some(existing) = existing_by_id.get(&effective_pack_id)
            && !existing.root_missing
            && existing.plugin_id.as_deref() == Some(kp.plugin_id.as_str())
            && existing.version.as_deref() == Some(kp.plugin_version.as_str())
            && (kp.target_kind == KnowledgePackTargetKind::KpackArchive
                || existing.root_path == kp.resolved_path.to_string_lossy())
        {
            continue;
        }

        let display_name = {
            let zh = kp.name.resolve("zh");
            if !zh.trim().is_empty() {
                zh.to_owned()
            } else {
                let en = kp.name.resolve("en");
                if !en.trim().is_empty() {
                    en.to_owned()
                } else {
                    effective_pack_id.clone()
                }
            }
        };

        let _ = svc.wiki_register_plugin_pack(
            &kp.plugin_id,
            Some(&kp.plugin_version),
            &effective_pack_id,
            &display_name,
            &kp.resolved_path,
        );
    }

    for existing in &existing_packs {
        if existing.kind == WikiPackKind::PluginPack
            && !active_plugin_pack_ids.contains(&existing.pack_id)
        {
            let _ = svc.wiki_remove_pack(&existing.pack_id);
        }
    }

    Ok(())
}

enum DynamicPluginFetchOutcome {
    Feed(Result<Vec<FeedItemInput>, String>),
    Nav(Result<NavPayloadInput, String>),
    BoardIndex(Result<Vec<BoardContestMeta>, String>),
}

/// Syncs one or all info sources (native `feed_url` / `nav_url` / board sources,
/// Tier-2 `declarative_feed`, and Tier-3 `plugin_feed` / `plugin_nav` / `plugin_board`)
/// with bounded concurrency (`MAX_SYNC_CONCURRENCY = 4`).
pub fn sync_info_sources_with_host(
    pm: &PluginManager,
    svc: &mut InfoService,
    source_id: Option<&str>,
    force: bool,
    http_client: Arc<dyn HttpClient>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<Vec<SyncResult>, InfoError> {
    sync_plugins_into_info_service(pm, svc)?;

    let plugins_by_id: HashMap<String, InstalledPlugin> = pm
        .list_plugins()
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.manifest.id.clone(), p))
        .collect();

    let now = now_unix_secs();

    if let Some(sid) = source_id {
        let source = svc
            .get_source(sid)?
            .ok_or_else(|| InfoError::NotFound(format!("source not found: {sid}")))?;
        if !source.kind.is_plugin() {
            let res = svc.sync_source(sid, force)?;
            return Ok(vec![res]);
        }
        let res = sync_single_plugin_source(
            pm,
            svc,
            &source,
            &plugins_by_id,
            now,
            force,
            http_client,
            credentials,
        )?;
        return Ok(vec![res]);
    }

    // 1. Sync all native & Tier-2 declarative sources (bounded concurrency 4 inside InfoService).
    let mut results = svc.sync_all(force)?;

    // 2. Collect enabled plugin sources that are due for dynamic sync.
    let plugin_sources: Vec<InfoSource> = svc
        .list_sources(None, true)?
        .into_iter()
        .filter(|s| s.kind.is_plugin())
        .collect();

    let mut to_fetch: Vec<(InfoSource, String, String)> = Vec::new();
    for src in plugin_sources {
        let Some((pid, local_id)) =
            parse_plugin_source_id(&src.id).map(|(p, l)| (p.to_owned(), l.to_owned()))
        else {
            continue;
        };
        let Some(plugin) = plugins_by_id.get(pid.as_str()) else {
            continue;
        };
        if !plugin.enabled || plugin.pending_trust {
            continue;
        }
        // Pure declarative nav_packs were already ingested from disk in sync_plugins_into_info_service.
        if src.kind == SourceKind::PluginNav
            && plugin.manifest.nav_packs.iter().any(|np| np.id == local_id)
        {
            continue;
        }
        if !InfoService::should_sync_source(&src, now, force) {
            results.push(SyncResult {
                source_id: src.id,
                status: SyncStatus::SkippedCooldown,
                items_upserted: 0,
                items_pruned: 0,
                warnings: Vec::new(),
                error: None,
            });
            continue;
        }
        to_fetch.push((src, pid, local_id));
    }

    // 3. Execute dynamic QuickJS plugin fetches in bounded batches of MAX_SYNC_CONCURRENCY (4).
    for chunk in to_fetch.chunks(MAX_SYNC_CONCURRENCY) {
        let outcomes: Vec<(&InfoSource, DynamicPluginFetchOutcome)> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(src, pid, local_id)| {
                    let http = Arc::clone(&http_client);
                    let creds = Arc::clone(&credentials);
                    let pid = pid.clone();
                    let local_id = local_id.clone();
                    let source_id_owned = src.id.clone();
                    let since = src.last_synced_at;
                    let kind = src.kind;
                    s.spawn(move || {
                        let outcome = match kind {
                            SourceKind::PluginFeed => {
                                let ctx = InfoFeedFetchContext {
                                    feed_id: local_id,
                                    since,
                                };
                                match pm.fetch_info_feed_with_host(&pid, &ctx, http, creds) {
                                    Ok(res) => DynamicPluginFetchOutcome::Feed(Ok(res
                                        .items
                                        .iter()
                                        .map(plugin_feed_item_to_input)
                                        .collect())),
                                    Err(err) => {
                                        DynamicPluginFetchOutcome::Feed(Err(err.to_string()))
                                    }
                                }
                            }
                            SourceKind::PluginBoard => {
                                let ctx = PluginBoardIndexContext {
                                    board_source_id: local_id,
                                };
                                match pm.fetch_board_index_with_host(&pid, &ctx, http, creds) {
                                    Ok(res) => DynamicPluginFetchOutcome::BoardIndex(Ok(res
                                        .contests
                                        .iter()
                                        .map(|e| {
                                            plugin_board_index_entry_to_meta(&source_id_owned, e)
                                        })
                                        .collect())),
                                    Err(err) => {
                                        DynamicPluginFetchOutcome::BoardIndex(Err(err.to_string()))
                                    }
                                }
                            }
                            _ => match pm.fetch_info_nav_with_host(&pid, http, creds) {
                                Ok(res) => {
                                    DynamicPluginFetchOutcome::Nav(Ok(dynamic_nav_to_payload(&res)))
                                }
                                Err(err) => DynamicPluginFetchOutcome::Nav(Err(err.to_string())),
                            },
                        };
                        (src, outcome)
                    })
                })
                .collect();

            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| panic!("plugin info sync worker panicked"))
                })
                .collect()
        });

        for (src, outcome) in outcomes {
            let res = apply_dynamic_plugin_outcome(svc, &src.id, outcome)?;
            results.push(res);
        }
    }

    Ok(results)
}

#[allow(clippy::too_many_arguments)]
fn sync_single_plugin_source(
    pm: &PluginManager,
    svc: &mut InfoService,
    source: &InfoSource,
    plugins_by_id: &HashMap<String, InstalledPlugin>,
    now: i64,
    force: bool,
    http_client: Arc<dyn HttpClient>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<SyncResult, InfoError> {
    if !InfoService::should_sync_source(source, now, force) {
        return Ok(SyncResult {
            source_id: source.id.clone(),
            status: SyncStatus::SkippedCooldown,
            items_upserted: 0,
            items_pruned: 0,
            warnings: Vec::new(),
            error: None,
        });
    }

    let Some((pid, local_id)) = parse_plugin_source_id(&source.id) else {
        return Err(InfoError::InvalidSource(format!(
            "invalid plugin source id: {}",
            source.id
        )));
    };
    let Some(plugin) = plugins_by_id.get(pid) else {
        let msg = format!("plugin '{pid}' is not installed");
        let _ = svc.record_plugin_sync_error(&source.id, &msg);
        return Ok(SyncResult {
            source_id: source.id.clone(),
            status: SyncStatus::Error,
            items_upserted: 0,
            items_pruned: 0,
            warnings: Vec::new(),
            error: Some(msg),
        });
    };
    if !plugin.enabled || plugin.pending_trust {
        let msg = if plugin.pending_trust {
            format!("plugin '{pid}' is pending trust approval")
        } else {
            format!("plugin '{pid}' is disabled")
        };
        let _ = svc.record_plugin_sync_error(&source.id, &msg);
        return Ok(SyncResult {
            source_id: source.id.clone(),
            status: SyncStatus::Error,
            items_upserted: 0,
            items_pruned: 0,
            warnings: Vec::new(),
            error: Some(msg),
        });
    }

    if source.kind == SourceKind::PluginNav
        && plugin.manifest.nav_packs.iter().any(|np| np.id == local_id)
        && let Some(ref root) = plugin.local_dir
    {
        match load_info_pack_from_dir(root, &plugin.manifest) {
            Ok(single) => {
                if let Some(np) = single.nav_packs.iter().find(|n| n.pack_id == local_id) {
                    let payload = nav_pack_to_payload(&np.document, root);
                    return svc.ingest_plugin_nav(&source.id, &payload);
                }
            }
            Err(err) => {
                let msg = err.to_string();
                let _ = svc.record_plugin_sync_error(&source.id, &msg);
                return Ok(SyncResult {
                    source_id: source.id.clone(),
                    status: SyncStatus::Error,
                    items_upserted: 0,
                    items_pruned: 0,
                    warnings: Vec::new(),
                    error: Some(msg),
                });
            }
        }
    }

    let outcome = match source.kind {
        SourceKind::PluginFeed => {
            let ctx = InfoFeedFetchContext {
                feed_id: local_id.to_owned(),
                since: source.last_synced_at,
            };
            match pm.fetch_info_feed_with_host(pid, &ctx, http_client, credentials) {
                Ok(res) => DynamicPluginFetchOutcome::Feed(Ok(res
                    .items
                    .iter()
                    .map(plugin_feed_item_to_input)
                    .collect())),
                Err(err) => DynamicPluginFetchOutcome::Feed(Err(err.to_string())),
            }
        }
        SourceKind::PluginBoard => {
            let ctx = PluginBoardIndexContext {
                board_source_id: local_id.to_owned(),
            };
            match pm.fetch_board_index_with_host(pid, &ctx, http_client, credentials) {
                Ok(res) => DynamicPluginFetchOutcome::BoardIndex(Ok(res
                    .contests
                    .iter()
                    .map(|e| plugin_board_index_entry_to_meta(&source.id, e))
                    .collect())),
                Err(err) => DynamicPluginFetchOutcome::BoardIndex(Err(err.to_string())),
            }
        }
        _ => match pm.fetch_info_nav_with_host(pid, http_client, credentials) {
            Ok(res) => DynamicPluginFetchOutcome::Nav(Ok(dynamic_nav_to_payload(&res))),
            Err(err) => DynamicPluginFetchOutcome::Nav(Err(err.to_string())),
        },
    };

    apply_dynamic_plugin_outcome(svc, &source.id, outcome)
}

fn apply_dynamic_plugin_outcome(
    svc: &mut InfoService,
    source_id: &str,
    outcome: DynamicPluginFetchOutcome,
) -> Result<SyncResult, InfoError> {
    match outcome {
        DynamicPluginFetchOutcome::Feed(Ok(items)) => svc.ingest_plugin_feed(source_id, &items),
        DynamicPluginFetchOutcome::Nav(Ok(payload)) => svc.ingest_plugin_nav(source_id, &payload),
        DynamicPluginFetchOutcome::BoardIndex(Ok(metas)) => {
            svc.ingest_plugin_board_index(source_id, &metas)
        }
        DynamicPluginFetchOutcome::Feed(Err(msg))
        | DynamicPluginFetchOutcome::Nav(Err(msg))
        | DynamicPluginFetchOutcome::BoardIndex(Err(msg)) => {
            let _ = svc.record_plugin_sync_error(source_id, &msg);
            Ok(SyncResult {
                source_id: source_id.to_owned(),
                status: SyncStatus::Error,
                items_upserted: 0,
                items_pruned: 0,
                warnings: Vec::new(),
                error: Some(msg),
            })
        }
    }
}

fn icon_request(key: &str) -> xcpc_info::IconRequest {
    match key.strip_prefix("img:") {
        Some(url) => xcpc_info::IconRequest::Image(url.to_owned()),
        None => xcpc_info::IconRequest::Page(key.to_owned()),
    }
}

pub fn open_info_service_in_dir(data_dir: &Path) -> Result<InfoService, InfoError> {
    InfoService::open(data_dir.join(DB_FILENAME))
}

/// Opens the Info Hub database (read-only or read-write) together with its [`PluginManager`]
/// for headless callers such as `xcpc info`.
pub fn open_info_context(
    data_dir: &Path,
    read_only: bool,
) -> Result<(InfoService, PluginManager), InfoError> {
    let db_path = data_dir.join(DB_FILENAME);
    let svc = if read_only {
        InfoService::open_read_only_or_empty(db_path)?
    } else {
        InfoService::open(db_path)?
    };
    Ok((svc, PluginManager::new(data_dir)))
}

/// Reads an OPML 2.0 file from disk and imports its native feed sources into `svc`.
pub fn import_opml_file(
    svc: &InfoService,
    path: &Path,
) -> Result<xcpc_info::OpmlImportReport, InfoError> {
    let bytes = std::fs::read(path).map_err(|e| {
        InfoError::Io(std::io::Error::new(
            e.kind(),
            format!("failed to read {}: {e}", path.display()),
        ))
    })?;
    svc.import_opml_bytes(&bytes)
}

/// Exports native `feed_url` sources from `svc` as OPML 2.0 XML to `path`, creating parent
/// directories if needed and returning the number of bytes written.
pub fn export_opml_file(
    svc: &InfoService,
    path: &Path,
    title: Option<&str>,
) -> Result<usize, InfoError> {
    let xml = svc.export_opml_string(title)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, xml.as_bytes()).map_err(|e| {
        InfoError::Io(std::io::Error::new(
            e.kind(),
            format!("failed to write {}: {e}", path.display()),
        ))
    })?;
    Ok(xml.len())
}

#[cfg(test)]
thread_local! {
    pub(crate) static INFO_SERVICE_OPEN_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl State {
    pub(crate) fn open_info_service(
        &self,
    ) -> Result<(std::path::PathBuf, InfoService), (String, String)> {
        #[cfg(test)]
        INFO_SERVICE_OPEN_COUNT.with(|c| c.set(c.get() + 1));
        let dir = self
            .effective_data_dir()
            .map_err(|e| ("data_dir".to_owned(), e))?;
        let svc = open_info_service_in_dir(&dir)
            .map_err(|e| (info_err_code(&e).to_owned(), e.to_string()))?
            .with_shared_board_cache(Arc::clone(&self.services.board_mem_cache));
        Ok((dir, svc))
    }

    /// Cached site icons for `keys` (a page URL, or `img:<url>` for an explicit icon image),
    /// without network access, plus `pending` keys worth resolving in the background.
    pub fn info_icons_cached(&self, keys: &[String]) -> InfoIconsResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(e) => return InfoIconsResultJs::err("data_dir", e),
        };
        let store = xcpc_info::FaviconStore::new(&dir, Arc::new(xcpc_info::HttpFetcher::new()));
        let mut icons = BTreeMap::new();
        let mut pending = Vec::new();
        for key in keys {
            let req = icon_request(key);
            if let Some(uri) = store.cached(&req) {
                icons.insert(key.clone(), uri);
            }
            if store.needs_resolve(&req) {
                pending.push(key.clone());
            }
        }
        InfoIconsResultJs::ok(icons, pending)
    }

    /// Fetches and caches site icons for `keys` (bounded concurrency).
    pub fn info_icons_resolve(&self, keys: &[String]) -> InfoIconsResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(e) => return InfoIconsResultJs::err("data_dir", e),
        };
        let store = xcpc_info::FaviconStore::new(&dir, Arc::new(xcpc_info::HttpFetcher::new()));
        let mut icons = BTreeMap::new();
        for chunk in keys.chunks(6) {
            let resolved: Vec<(String, Option<String>)> = std::thread::scope(|scope| {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|key| {
                        let store = &store;
                        scope.spawn(move || (key.clone(), store.resolve(&icon_request(key))))
                    })
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            for (key, uri) in resolved {
                if let Some(uri) = uri {
                    icons.insert(key, uri);
                }
            }
        }
        InfoIconsResultJs::ok(icons, Vec::new())
    }

    /// Best-effort sync of all installed `info_source` plugins into `<dataDir>/info.db`.
    pub fn sync_plugin_info_sources(&self) {
        if let Ok((dir, mut svc)) = self.open_info_service() {
            let pm = PluginManager::new(dir);
            let _ = sync_plugins_into_info_service(&pm, &mut svc);
        }
    }

    /// Plugin lifecycle hook: called when a plugin is enabled or disabled.
    pub(crate) fn handle_info_plugin_enabled(&self, plugin_id: &str, enabled: bool) {
        if let Ok((dir, mut svc)) = self.open_info_service() {
            let _ = svc.set_plugin_enabled(plugin_id, enabled);
            let pm = PluginManager::new(dir);
            if enabled {
                let _ = sync_plugins_into_info_service(&pm, &mut svc);
            } else {
                // Immediately remove disabled `knowledge_pack` entries from `wiki_index.db`
                // while preserving user notes in `info.db` as `orphaned`.
                let _ = sync_knowledge_packs_into_info_service(&pm, &mut svc);
            }
        }
    }

    /// Plugin lifecycle hook: called when a plugin is trusted.
    pub(crate) fn handle_info_plugin_trusted(&self, plugin_id: &str) {
        if let Ok((dir, mut svc)) = self.open_info_service() {
            let pm = PluginManager::new(dir);
            let is_enabled = pm
                .list_plugins()
                .ok()
                .and_then(|list| list.into_iter().find(|p| p.manifest.id == plugin_id))
                .map(|p| p.enabled)
                .unwrap_or(false);
            if is_enabled {
                let _ = svc.set_plugin_enabled(plugin_id, true);
            }
            let _ = sync_plugins_into_info_service(&pm, &mut svc);
        }
    }

    /// Plugin lifecycle hook: called when a plugin is uninstalled (or reverted to builtin).
    pub(crate) fn handle_info_plugin_uninstalled(&self, plugin_id: &str) {
        if let Ok((dir, mut svc)) = self.open_info_service() {
            let _ = svc.uninstall_plugin_sources(plugin_id);
            let pm = PluginManager::new(dir);
            let _ = sync_plugins_into_info_service(&pm, &mut svc);
        }
    }

    // ---- Source CRUD -------------------------------------------------------------------

    pub fn info_list_sources(
        &self,
        kind: Option<String>,
        enabled_only: bool,
    ) -> InfoSourcesResultJs {
        let parsed_kind = match kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => match SourceKind::from_str(raw) {
                Ok(k) => Some(k),
                Err(e) => return InfoSourcesResultJs::err(info_err_code(&e), e.to_string()),
            },
            None => None,
        };
        let (dir, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoSourcesResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let _ = sync_plugins_into_info_service(&pm, &mut svc);
        match svc.list_sources(parsed_kind, enabled_only) {
            Ok(sources) => {
                InfoSourcesResultJs::ok(sources.into_iter().map(InfoSourceJs::from).collect())
            }
            Err(e) => InfoSourcesResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_add_feed_source(
        &self,
        url: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
    ) -> InfoSourceResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoSourceResultJs::err(code, msg),
        };
        match svc.add_feed_source(url, name, ttl_seconds) {
            Ok(source) => {
                self.write_back_workspace_info(&svc);
                InfoSourceResultJs::ok(InfoSourceJs::from(source))
            }
            Err(e) => InfoSourceResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_add_nav_source(
        &self,
        url_or_path: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
    ) -> InfoSourceResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoSourceResultJs::err(code, msg),
        };
        match svc.add_nav_source(url_or_path, name, ttl_seconds) {
            Ok(source) => {
                self.write_back_workspace_info(&svc);
                InfoSourceResultJs::ok(InfoSourceJs::from(source))
            }
            Err(e) => InfoSourceResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_update_source(
        &self,
        id: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
        enabled: Option<bool>,
    ) -> InfoSourceResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoSourceResultJs::err(code, msg),
        };
        match svc.update_source(id, name, ttl_seconds, enabled) {
            Ok(source) => {
                self.write_back_workspace_info(&svc);
                InfoSourceResultJs::ok(InfoSourceJs::from(source))
            }
            Err(e) => InfoSourceResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_set_source_filter(
        &self,
        id: &str,
        exclude_keywords: Vec<String>,
        include_keywords: Vec<String>,
    ) -> InfoSourceResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoSourceResultJs::err(code, msg),
        };
        let filter = xcpc_info::SourceFilter {
            exclude_keywords,
            include_keywords,
        };
        match svc.set_source_filter(id, &filter) {
            Ok(source) => {
                self.write_back_workspace_info(&svc);
                InfoSourceResultJs::ok(InfoSourceJs::from(source))
            }
            Err(e) => InfoSourceResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_remove_source(&self, id: &str) -> ActionResult {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match svc.remove_source(id) {
            Ok(true) => {
                self.write_back_workspace_info(&svc);
                ActionResult::ok()
            }
            Ok(false) => ActionResult::err("not_found", format!("source not found: {id}")),
            Err(e) => ActionResult::err(info_err_code(&e), e.to_string()),
        }
    }

    // ---- Sync --------------------------------------------------------------------------

    pub fn info_sync(&self, source_id: Option<&str>, force: bool) -> InfoSyncResultsJs {
        self.info_sync_with_host(
            source_id,
            force,
            Arc::new(UreqHttpClient::new()),
            Arc::new(SystemKeyringStore::new()),
        )
    }

    pub fn info_sync_with_host(
        &self,
        source_id: Option<&str>,
        force: bool,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> InfoSyncResultsJs {
        let (dir, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoSyncResultsJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        match sync_info_sources_with_host(&pm, &mut svc, source_id, force, http_client, credentials)
        {
            Ok(results) => {
                InfoSyncResultsJs::ok(results.into_iter().map(InfoSyncResultJs::from).collect())
            }
            Err(e) => InfoSyncResultsJs::err(info_err_code(&e), e.to_string()),
        }
    }

    // ---- Feed Items --------------------------------------------------------------------

    pub fn info_list_items(
        &self,
        source_id: Option<&str>,
        unread_only: bool,
        starred_only: bool,
        query: Option<&str>,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> InfoItemsResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoItemsResultJs::err(code, msg),
        };
        let q = FeedQuery {
            source_id: source_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            unread_only,
            starred_only,
            query: query
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            limit: limit.map(|v| v as usize),
            offset: offset.map(|v| v as usize),
        };
        match svc.list_items(&q) {
            Ok(items) => {
                InfoItemsResultJs::ok(items.into_iter().map(InfoItemSummaryJs::from).collect())
            }
            Err(e) => InfoItemsResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    /// One feed item with its body built for the reader (`{ item, render }`, render being
    /// `FeedRenderDocJs`): the reader shows both at once (9D §4.2).
    pub fn info_render_item(&self, id: &str) -> InfoRenderedItemResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoRenderedItemResultJs::err(code, msg),
        };
        match svc.get_item(id) {
            Ok(Some(item)) => {
                let body = if item.content_md.trim().is_empty() {
                    &item.summary_md
                } else {
                    &item.content_md
                };
                let render = xcpc_info::render_feed_markdown(body, Some(&item.url));
                InfoRenderedItemResultJs::ok(InfoItemJs::from(item), FeedRenderDocJs::from(render))
            }
            Ok(None) => InfoRenderedItemResultJs::err("not_found", format!("item not found: {id}")),
            Err(e) => InfoRenderedItemResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_mark_item_read(&self, id: &str, is_read: bool) -> ActionResult {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match svc.mark_read(id, is_read) {
            Ok(true) => ActionResult::ok(),
            Ok(false) => ActionResult::err("not_found", format!("item not found: {id}")),
            Err(e) => ActionResult::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_mark_all_read(&self, source_id: Option<&str>) -> InfoMarkAllReadResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoMarkAllReadResultJs::err(code, msg),
        };
        let src = source_id.map(str::trim).filter(|s| !s.is_empty());
        match svc.mark_all_read(src) {
            Ok(updated) => InfoMarkAllReadResultJs::ok(updated),
            Err(e) => InfoMarkAllReadResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_set_item_star(&self, id: &str, is_starred: bool) -> ActionResult {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match svc.set_starred(id, is_starred) {
            Ok(true) => ActionResult::ok(),
            Ok(false) => ActionResult::err("not_found", format!("item not found: {id}")),
            Err(e) => ActionResult::err(info_err_code(&e), e.to_string()),
        }
    }

    // ---- Navigation --------------------------------------------------------------------

    pub fn info_list_nav(
        &self,
        category: Option<&str>,
        query: Option<&str>,
        pinned_only: bool,
    ) -> InfoNavListResultJs {
        let (dir, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoNavListResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let _ = sync_plugins_into_info_service(&pm, &mut svc);
        let q = NavQuery {
            category: category
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            query: query
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            pinned_only,
        };
        match svc.list_nav(&q) {
            Ok(nav) => InfoNavListResultJs::ok(NavListJs::from(nav)),
            Err(e) => InfoNavListResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_add_custom_nav(&self, input: &CustomNavInputJs) -> CustomNavEntryResultJs {
        let core_input = CustomNavInput::from(input);
        self.info_add_custom_nav_input(&core_input)
    }

    pub fn info_add_custom_nav_input(&self, input: &CustomNavInput) -> CustomNavEntryResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return CustomNavEntryResultJs::err(code, msg),
        };
        match svc.add_custom_nav(input) {
            Ok(entry) => {
                self.write_back_workspace_info(&svc);
                CustomNavEntryResultJs::ok(CustomNavEntryJs::from(entry))
            }
            Err(e) => CustomNavEntryResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_update_custom_nav(
        &self,
        id: &str,
        patch: &CustomNavPatchJs,
    ) -> CustomNavEntryResultJs {
        let core_patch = CustomNavPatch::from(patch);
        self.info_update_custom_nav_patch(id, &core_patch)
    }

    pub fn info_update_custom_nav_patch(
        &self,
        id: &str,
        patch: &CustomNavPatch,
    ) -> CustomNavEntryResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return CustomNavEntryResultJs::err(code, msg),
        };
        match svc.update_custom_nav(id, patch) {
            Ok(entry) => {
                self.write_back_workspace_info(&svc);
                CustomNavEntryResultJs::ok(CustomNavEntryJs::from(entry))
            }
            Err(e) => CustomNavEntryResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_remove_custom_nav(&self, id: &str) -> ActionResult {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match svc.remove_custom_nav(id) {
            Ok(true) => {
                self.write_back_workspace_info(&svc);
                ActionResult::ok()
            }
            Ok(false) => ActionResult::err("not_found", format!("custom nav not found: {id}")),
            Err(e) => ActionResult::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_pin_nav(&self, entry_id: &str) -> ActionResult {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match svc.pin_nav(entry_id) {
            Ok(()) => ActionResult::ok(),
            Err(e) => ActionResult::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_unpin_nav(&self, entry_id: &str) -> ActionResult {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match svc.unpin_nav(entry_id) {
            Ok(true) => ActionResult::ok(),
            Ok(false) => ActionResult::err("not_found", format!("nav pin not found: {entry_id}")),
            Err(e) => ActionResult::err(info_err_code(&e), e.to_string()),
        }
    }

    // ---- OPML Import / Export ----------------------------------------------------------

    pub fn info_import_opml(&self, opml_content: &str) -> InfoOpmlImportResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoOpmlImportResultJs::err(code, msg),
        };
        match svc.import_opml_bytes(opml_content.as_bytes()) {
            Ok(report) => InfoOpmlImportResultJs::ok(OpmlImportReportJs::from(report)),
            Err(e) => InfoOpmlImportResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_export_opml(&self, title: Option<&str>) -> InfoOpmlExportResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoOpmlExportResultJs::err(code, msg),
        };
        match svc.export_opml_string(title) {
            Ok(opml) => InfoOpmlExportResultJs::ok(opml),
            Err(e) => InfoOpmlExportResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    // ---- Phase 9B: Boards & Local VP ---------------------------------------------------

    pub fn info_add_board_source(
        &self,
        url: &str,
        kind: Option<&str>,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
    ) -> InfoSourceResultJs {
        let resolved_kind = match resolve_board_source_kind(url, kind) {
            Ok(k) => k,
            Err(e) => return InfoSourceResultJs::err(info_err_code(&e), e.to_string()),
        };
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return InfoSourceResultJs::err(code, msg),
        };
        match svc.add_board_source(resolved_kind, url, name, ttl_seconds) {
            Ok(source) => {
                self.write_back_workspace_info(&svc);
                InfoSourceResultJs::ok(InfoSourceJs::from(source))
            }
            Err(e) => InfoSourceResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_import_local_board(&self, path: &str) -> BoardContestSummaryResultJs {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return BoardContestSummaryResultJs::err(
                "invalid_arguments",
                "board path cannot be empty",
            );
        }
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BoardContestSummaryResultJs::err(code, msg),
        };
        match svc.import_local_board(Path::new(trimmed)) {
            Ok(summary) => BoardContestSummaryResultJs::ok(BoardContestSummaryJs::from(summary)),
            Err(e) => BoardContestSummaryResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_clear_board_cache(&self) -> BoardCacheClearResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BoardCacheClearResultJs::err(code, msg),
        };
        match svc.clear_board_cache() {
            Ok(removed) => BoardCacheClearResultJs::ok(removed),
            Err(e) => BoardCacheClearResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn info_list_boards(
        &self,
        source_id: Option<&str>,
        query: Option<&str>,
        year: Option<i32>,
        group: Option<&str>,
        cached_only: bool,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> BoardContestsResultJs {
        let (dir, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BoardContestsResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let _ = sync_plugins_into_info_service(&pm, &mut svc);
        let q = BoardContestQuery {
            source_id: source_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            query: query
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            year,
            group: group
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            cached_only,
            limit: limit.map(|v| v as usize),
            offset: offset.map(|v| v as usize),
        };
        match svc.list_board_contests(&q) {
            Ok(contests) => BoardContestsResultJs::ok(
                contests
                    .into_iter()
                    .map(BoardContestSummaryJs::from)
                    .collect(),
            ),
            Err(e) => BoardContestsResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn info_list_board_directory(
        &self,
        source_id: Option<&str>,
        query: Option<&str>,
        year: Option<i32>,
        group: Option<&str>,
        cached_only: bool,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> BoardDirectoryResultJs {
        let (dir, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BoardDirectoryResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let _ = sync_plugins_into_info_service(&pm, &mut svc);
        let q = BoardContestQuery {
            source_id: source_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            query: query
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            year,
            group: group
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            cached_only,
            limit: limit.map(|v| v as usize),
            offset: offset.map(|v| v as usize),
        };
        match svc.list_board_contests(&q) {
            Ok(contests) => {
                let contests_js: Vec<BoardContestSummaryJs> = contests
                    .iter()
                    .cloned()
                    .map(BoardContestSummaryJs::from)
                    .collect();
                let tabs_js: Vec<BoardTypeTabJs> = build_board_tree(pair_board_warmups(contests))
                    .into_iter()
                    .map(BoardTypeTabJs::from)
                    .collect();
                BoardDirectoryResultJs::ok(contests_js, tabs_js)
            }
            Err(e) => BoardDirectoryResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn info_get_board_standings(
        &self,
        contest_id: &str,
        cutoff_seconds: Option<u64>,
        apply_freeze: bool,
        rule_set: Option<&str>,
        group_filter: Option<&str>,
        team_query: Option<&str>,
        org_query: Option<&str>,
    ) -> BoardStandingsResultJs {
        self.info_get_board_standings_with_host(
            contest_id,
            cutoff_seconds,
            apply_freeze,
            rule_set,
            group_filter,
            team_query,
            org_query,
            Arc::new(UreqHttpClient::new()),
            Arc::clone(&self.services.credentials),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn info_get_board_standings_with_host(
        &self,
        contest_id: &str,
        cutoff_seconds: Option<u64>,
        apply_freeze: bool,
        rule_set: Option<&str>,
        group_filter: Option<&str>,
        team_query: Option<&str>,
        org_query: Option<&str>,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> BoardStandingsResultJs {
        let parsed_rule = match rule_set.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => match BoardRuleSet::from_str(raw) {
                Ok(r) => r,
                Err(e) => return BoardStandingsResultJs::err(info_err_code(&e), e.to_string()),
            },
            None => BoardRuleSet::Original,
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BoardStandingsResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let data = match ensure_board_contest_data_loaded_with_host(
            &pm,
            &svc,
            contest_id,
            false,
            http_client,
            credentials,
        ) {
            Ok(d) => d,
            Err(e) => return BoardStandingsResultJs::err(info_err_code(&e), e.to_string()),
        };
        let opts = StandingsOptions {
            cutoff_seconds,
            apply_freeze,
            rule_set: parsed_rule,
            group_filter: group_filter.map(str::trim).filter(|s| !s.is_empty()),
            team_query: team_query.map(str::trim).filter(|s| !s.is_empty()),
            org_query: org_query.map(str::trim).filter(|s| !s.is_empty()),
            virtual_team: None,
        };
        BoardStandingsResultJs::ok(BoardStandingsJs::from(compute_standings(&data, &opts)))
    }

    pub fn info_get_board_team_timeline(
        &self,
        contest_id: &str,
        team_id: &str,
        cutoff_seconds: Option<u64>,
        apply_freeze: bool,
    ) -> BoardTeamTimelineResultJs {
        self.info_get_board_team_timeline_with_host(
            contest_id,
            team_id,
            cutoff_seconds,
            apply_freeze,
            Arc::new(UreqHttpClient::new()),
            Arc::clone(&self.services.credentials),
        )
    }

    pub fn info_get_board_team_timeline_with_host(
        &self,
        contest_id: &str,
        team_id: &str,
        cutoff_seconds: Option<u64>,
        apply_freeze: bool,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> BoardTeamTimelineResultJs {
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BoardTeamTimelineResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let data = match ensure_board_contest_data_loaded_with_host(
            &pm,
            &svc,
            contest_id,
            false,
            http_client,
            credentials,
        ) {
            Ok(d) => d,
            Err(e) => return BoardTeamTimelineResultJs::err(info_err_code(&e), e.to_string()),
        };
        let entries = team_timeline(&data, team_id, cutoff_seconds, apply_freeze)
            .into_iter()
            .map(TeamTimelineEntryJs::from)
            .collect();
        BoardTeamTimelineResultJs::ok(entries)
    }

    pub fn info_start_vp(&self, input: &VpStartInputJs) -> VpSessionResultJs {
        let core_input = VpStartInput::from(input);
        self.info_start_vp_input(&core_input)
    }

    fn require_vp_workspace(&self) -> Result<Workspace, (String, String)> {
        self.session
            .core
            .lock()
            .unwrap()
            .workspace
            .clone()
            .ok_or_else(|| ("no_workspace".to_owned(), "no workspace is open".to_owned()))
    }

    pub fn info_start_vp_input(&self, input: &VpStartInput) -> VpSessionResultJs {
        let rule_set = match input
            .rule_set
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => match BoardRuleSet::from_str(raw) {
                Ok(r) => r,
                Err(e) => return VpSessionResultJs::err(info_err_code(&e), e.to_string()),
            },
            None => BoardRuleSet::Original,
        };
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpSessionResultJs::err(code, msg),
        };
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return VpSessionResultJs::err(code, msg),
        };
        match crate::vp_store::start_vp(
            &ws,
            &svc,
            &input.contest_id,
            &input.team_name,
            input.apply_freeze,
            rule_set,
        ) {
            Ok(session) => VpSessionResultJs::ok(VpSessionJs::from(session)),
            Err((code, msg)) => VpSessionResultJs::err(code, msg),
        }
    }

    pub fn info_get_vp_session(&self, session_id: &str) -> VpSessionResultJs {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpSessionResultJs::err(code, msg),
        };
        match crate::vp_store::get_vp_session(&ws, session_id) {
            Ok(Some(session)) => VpSessionResultJs::ok(VpSessionJs::from(session)),
            Ok(None) => {
                VpSessionResultJs::err("not_found", format!("VP session not found: {session_id}"))
            }
            Err((code, msg)) => VpSessionResultJs::err(code, msg),
        }
    }

    pub fn info_list_vp_sessions(
        &self,
        contest_id: Option<&str>,
        limit: Option<u32>,
    ) -> VpSessionsResultJs {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpSessionsResultJs::err(code, msg),
        };
        let cid = contest_id.map(str::trim).filter(|s| !s.is_empty());
        match crate::vp_store::list_vp_sessions(&ws, cid, limit.map(|v| v as usize)) {
            Ok(sessions) => {
                VpSessionsResultJs::ok(sessions.into_iter().map(VpSessionJs::from).collect())
            }
            Err((code, msg)) => VpSessionsResultJs::err(code, msg),
        }
    }

    pub fn info_list_vp_runs(&self, session_id: &str) -> VpRunsResultJs {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpRunsResultJs::err(code, msg),
        };
        match crate::vp_store::list_vp_runs(&ws, session_id) {
            Ok(runs) => VpRunsResultJs::ok(runs.into_iter().map(VpRunJs::from).collect()),
            Err((code, msg)) => VpRunsResultJs::err(code, msg),
        }
    }

    pub fn info_update_vp_elapsed(
        &self,
        session_id: &str,
        elapsed_seconds: u64,
    ) -> VpSessionResultJs {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpSessionResultJs::err(code, msg),
        };
        match crate::vp_store::update_vp_elapsed(&ws, session_id, elapsed_seconds) {
            Ok(session) => VpSessionResultJs::ok(VpSessionJs::from(session)),
            Err((code, msg)) => VpSessionResultJs::err(code, msg),
        }
    }

    pub fn info_update_vp_settings(
        &self,
        session_id: &str,
        patch: &VpSettingsPatchJs,
    ) -> VpSessionResultJs {
        let core_patch = VpSettingsPatch::from(patch);
        self.info_update_vp_settings_input(session_id, &core_patch)
    }

    pub fn info_update_vp_settings_input(
        &self,
        session_id: &str,
        patch: &VpSettingsPatch,
    ) -> VpSessionResultJs {
        let rule_set = match patch
            .rule_set
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => match BoardRuleSet::from_str(raw) {
                Ok(r) => Some(r),
                Err(e) => return VpSessionResultJs::err(info_err_code(&e), e.to_string()),
            },
            None => None,
        };
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpSessionResultJs::err(code, msg),
        };
        match crate::vp_store::update_vp_settings(
            &ws,
            session_id,
            patch.apply_freeze,
            rule_set,
            patch.team_name.as_deref(),
        ) {
            Ok(session) => VpSessionResultJs::ok(VpSessionJs::from(session)),
            Err((code, msg)) => VpSessionResultJs::err(code, msg),
        }
    }

    pub fn info_add_vp_run(&self, session_id: &str, input: &VpAddRunInputJs) -> VpRunResultJs {
        let core_input = VpAddRunInput::from(input);
        self.info_add_vp_run_input(session_id, &core_input)
    }

    pub fn info_add_vp_run_input(&self, session_id: &str, input: &VpAddRunInput) -> VpRunResultJs {
        let status = match BoardRunStatus::from_str(&input.status) {
            Ok(s) => s,
            Err(e) => return VpRunResultJs::err(info_err_code(&e), e.to_string()),
        };
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpRunResultJs::err(code, msg),
        };
        let problem_index = match input.problem_index {
            Some(idx) => idx,
            None => {
                let Some(label) = input
                    .problem_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return VpRunResultJs::err(
                        "invalid_arguments",
                        "either 'problem_index' or 'problem_label' is required",
                    );
                };
                let session = match crate::vp_store::get_vp_session(&ws, session_id) {
                    Ok(Some(s)) => s,
                    Ok(None) => {
                        return VpRunResultJs::err(
                            "not_found",
                            format!("VP session not found: {session_id}"),
                        );
                    }
                    Err((code, msg)) => return VpRunResultJs::err(code, msg),
                };
                let (_, svc) = match self.open_info_service() {
                    Ok(pair) => pair,
                    Err((code, msg)) => return VpRunResultJs::err(code, msg),
                };
                let summary = match svc.get_board_contest_meta(&session.contest_id) {
                    Ok(Some(m)) => m,
                    Ok(None) => {
                        return VpRunResultJs::err(
                            "not_found",
                            format!("board contest not found: {}", session.contest_id),
                        );
                    }
                    Err(e) => return VpRunResultJs::err(info_err_code(&e), e.to_string()),
                };
                match summary.meta.resolve_problem_index(label) {
                    Some(idx) => idx,
                    None => {
                        return VpRunResultJs::err(
                            "validation",
                            format!("unknown problem label '{label}' for contest {}", summary.id),
                        );
                    }
                }
            }
        };
        match crate::vp_store::add_vp_run(
            &ws,
            session_id,
            problem_index,
            input.timestamp_seconds,
            status,
            input.source.as_deref(),
            input.external_run_id.as_deref(),
        ) {
            Ok(run) => VpRunResultJs::ok(VpRunJs::from(run)),
            Err((code, msg)) => VpRunResultJs::err(code, msg),
        }
    }

    pub fn info_update_vp_run(&self, run_id: &str, patch: &VpUpdateRunPatchJs) -> VpRunResultJs {
        let core_patch = VpUpdateRunPatch::from(patch);
        self.info_update_vp_run_input(run_id, &core_patch)
    }

    pub fn info_update_vp_run_input(
        &self,
        run_id: &str,
        patch: &VpUpdateRunPatch,
    ) -> VpRunResultJs {
        let status = match patch
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => match BoardRunStatus::from_str(raw) {
                Ok(s) => Some(s),
                Err(e) => return VpRunResultJs::err(info_err_code(&e), e.to_string()),
            },
            None => None,
        };
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpRunResultJs::err(code, msg),
        };
        match crate::vp_store::update_vp_run(
            &ws,
            run_id,
            patch.problem_index,
            patch.timestamp_seconds,
            status,
        ) {
            Ok(run) => VpRunResultJs::ok(VpRunJs::from(run)),
            Err((code, msg)) => VpRunResultJs::err(code, msg),
        }
    }

    pub fn info_delete_vp_run(&self, session_id: &str, run_id: &str) -> ActionResult {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match crate::vp_store::delete_vp_run(&ws, session_id, run_id) {
            Ok(true) => ActionResult::ok(),
            Ok(false) => ActionResult::err("not_found", format!("VP run not found: {run_id}")),
            Err((code, msg)) => ActionResult::err(code, msg),
        }
    }

    pub fn info_compute_vp_standings(
        &self,
        session_id: &str,
        group_filter: Option<&str>,
        team_query: Option<&str>,
        org_query: Option<&str>,
    ) -> BoardStandingsResultJs {
        self.info_compute_vp_standings_with_host(
            session_id,
            group_filter,
            team_query,
            org_query,
            Arc::new(UreqHttpClient::new()),
            Arc::clone(&self.services.credentials),
        )
    }

    pub fn info_compute_vp_standings_with_host(
        &self,
        session_id: &str,
        group_filter: Option<&str>,
        team_query: Option<&str>,
        org_query: Option<&str>,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> BoardStandingsResultJs {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return BoardStandingsResultJs::err(code, msg),
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return BoardStandingsResultJs::err(code, msg),
        };
        let session = match crate::vp_store::get_vp_session(&ws, session_id) {
            Ok(Some(s)) => s,
            Ok(None) => {
                return BoardStandingsResultJs::err(
                    "not_found",
                    format!("VP session not found: {session_id}"),
                );
            }
            Err((code, msg)) => return BoardStandingsResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let data = match ensure_board_contest_data_loaded_with_host(
            &pm,
            &svc,
            &session.contest_id,
            false,
            http_client,
            credentials,
        ) {
            Ok(d) => d,
            Err(e) => return BoardStandingsResultJs::err(info_err_code(&e), e.to_string()),
        };
        match crate::vp_store::compute_vp_standings_with_data(
            &ws,
            session_id,
            &data,
            group_filter.map(str::trim).filter(|s| !s.is_empty()),
            team_query.map(str::trim).filter(|s| !s.is_empty()),
            org_query.map(str::trim).filter(|s| !s.is_empty()),
        ) {
            Ok(standings) => BoardStandingsResultJs::ok(BoardStandingsJs::from(standings)),
            Err((code, msg)) => BoardStandingsResultJs::err(code, msg),
        }
    }

    pub fn info_finish_vp(
        &self,
        session_id: &str,
        elapsed_seconds: Option<u64>,
    ) -> VpFinishSummaryResultJs {
        self.info_finish_vp_with_host(
            session_id,
            elapsed_seconds,
            Arc::new(UreqHttpClient::new()),
            Arc::clone(&self.services.credentials),
        )
    }

    pub fn info_finish_vp_with_host(
        &self,
        session_id: &str,
        elapsed_seconds: Option<u64>,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> VpFinishSummaryResultJs {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return VpFinishSummaryResultJs::err(code, msg),
        };
        let (dir, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return VpFinishSummaryResultJs::err(code, msg),
        };
        let session = match crate::vp_store::get_vp_session(&ws, session_id) {
            Ok(Some(s)) => s,
            Ok(None) => {
                return VpFinishSummaryResultJs::err(
                    "not_found",
                    format!("VP session not found: {session_id}"),
                );
            }
            Err((code, msg)) => return VpFinishSummaryResultJs::err(code, msg),
        };
        let pm = PluginManager::new(dir);
        let data = match ensure_board_contest_data_loaded_with_host(
            &pm,
            &svc,
            &session.contest_id,
            false,
            http_client,
            credentials,
        ) {
            Ok(d) => d,
            Err(e) => return VpFinishSummaryResultJs::err(info_err_code(&e), e.to_string()),
        };
        match crate::vp_store::finish_vp_with_data(&ws, session_id, elapsed_seconds, &data) {
            Ok(summary) => {
                self.record_vp_acs_silently(&svc, session_id);
                VpFinishSummaryResultJs::ok(VpFinishSummaryJs::from(summary))
            }
            Err((code, msg)) => VpFinishSummaryResultJs::err(code, msg),
        }
    }

    pub fn info_delete_vp_session(&self, session_id: &str) -> ActionResult {
        let ws = match self.require_vp_workspace() {
            Ok(w) => w,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match crate::vp_store::delete_vp_session(&ws, session_id) {
            Ok(true) => ActionResult::ok(),
            Ok(false) => {
                ActionResult::err("not_found", format!("VP session not found: {session_id}"))
            }
            Err((code, msg)) => ActionResult::err(code, msg),
        }
    }

    // ── Phase 9C: Offline Algorithm Wiki & Knowledge Packs ───────────────────

    /// Progress of the wiki sync running now (mount, import, relocate, sync): `{ active, done,
    /// total }`, polled by the desktop's progress toast.
    pub fn info_wiki_progress(&self) -> WikiProgressJs {
        let slot = *WIKI_PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        match slot {
            Some((done, total)) => WikiProgressJs {
                active: true,
                done: u32::try_from(done).unwrap_or(u32::MAX),
                total: u32::try_from(total).unwrap_or(u32::MAX),
            },
            None => WikiProgressJs {
                active: false,
                done: 0,
                total: 0,
            },
        }
    }

    pub fn info_wiki_relocate_pack(&self, pack_id: &str, path: &str) -> WikiPackActionResultJs {
        let (_, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiPackActionResultJs::err(code, msg),
        };
        let _guard = attach_wiki_progress(&mut svc);
        match svc.wiki_relocate_pack(pack_id, Path::new(path)) {
            Ok((pack, report)) => {
                WikiPackActionResultJs::ok(WikiPackJs::from(pack), WikiSyncReportJs::from(report))
            }
            Err(e) => WikiPackActionResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_list_packs(&self) -> WikiPacksResultJs {
        let (dir, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiPacksResultJs::err(code, msg),
        };
        let pm = PluginManager::new(&dir);
        let _ = sync_knowledge_packs_into_info_service(&pm, &mut svc);
        match svc.wiki_list_packs() {
            Ok(packs) => WikiPacksResultJs::ok(packs.into_iter().map(WikiPackJs::from).collect()),
            Err(e) => WikiPacksResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_mount_local(&self, path: &str, name: Option<&str>) -> WikiPackActionResultJs {
        let (_, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiPackActionResultJs::err(code, msg),
        };
        let _guard = attach_wiki_progress(&mut svc);
        match svc.wiki_mount_local(Path::new(path), name) {
            Ok((pack, report)) => {
                WikiPackActionResultJs::ok(WikiPackJs::from(pack), WikiSyncReportJs::from(report))
            }
            Err(e) => WikiPackActionResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_import_kpack(&self, path: &str) -> WikiPackActionResultJs {
        let (_, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiPackActionResultJs::err(code, msg),
        };
        let _guard = attach_wiki_progress(&mut svc);
        match svc.wiki_import_kpack(Path::new(path)) {
            Ok((pack, report)) => {
                WikiPackActionResultJs::ok(WikiPackJs::from(pack), WikiSyncReportJs::from(report))
            }
            Err(e) => WikiPackActionResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_remove_pack(&self, pack_id: &str) -> ActionResult {
        let (_, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match svc.wiki_remove_pack(pack_id) {
            Ok(true) => ActionResult::ok(),
            Ok(false) => ActionResult::err("not_found", format!("wiki pack not found: {pack_id}")),
            Err(e) => ActionResult::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_sync(&self, pack_id: Option<&str>) -> WikiSyncResultJs {
        let (dir, mut svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiSyncResultJs::err(code, msg),
        };
        let pm = PluginManager::new(&dir);
        let _ = sync_knowledge_packs_into_info_service(&pm, &mut svc);
        let target = pack_id.map(str::trim).filter(|s| !s.is_empty());
        let _guard = attach_wiki_progress(&mut svc);
        match svc.wiki_sync(target, false) {
            Ok(reports) => {
                WikiSyncResultJs::ok(reports.into_iter().map(WikiSyncReportJs::from).collect())
            }
            Err(e) => WikiSyncResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_get_nav(&self, pack_id: &str) -> WikiNavResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiNavResultJs::err(code, msg),
        };
        match svc.wiki_get_pack_nav(pack_id) {
            Ok(nodes) => WikiNavResultJs::ok(nodes.into_iter().map(WikiNavNodeJs::from).collect()),
            Err(e) => WikiNavResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_get_doc(&self, doc_uid: &str) -> WikiDocResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiDocResultJs::err(code, msg),
        };
        match svc.wiki_get_doc(doc_uid) {
            Ok(doc) => WikiDocResultJs::ok(WikiDocJs::from(doc)),
            Err(e) => WikiDocResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_resolve_path(&self, pack_id: &str, rel_path: &str) -> WikiResolvePathResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiResolvePathResultJs::err(code, msg),
        };
        match svc.wiki_resolve_doc_by_path(pack_id, rel_path) {
            Ok(doc_uid) => WikiResolvePathResultJs::ok(doc_uid),
            Err(e) => WikiResolvePathResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_read_asset(&self, pack_id: &str, rel_path: &str) -> WikiAssetResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiAssetResultJs::err(code, msg),
        };
        match svc.wiki_read_asset(pack_id, rel_path) {
            Ok(asset) => {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&asset.bytes);
                WikiAssetResultJs::ok(WikiAssetPayloadJs {
                    pack_id: asset.pack_id,
                    rel_path: asset.rel_path,
                    mime_type: asset.mime_type,
                    data_uri: None,
                    base64: Some(b64),
                })
            }
            Err(e) => WikiAssetResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_search(
        &self,
        query: &str,
        pack_id: Option<&str>,
        skill_node_id: Option<&str>,
        limit: Option<usize>,
    ) -> WikiSearchResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiSearchResultJs::err(code, msg),
        };
        let q = WikiSearchQuery {
            query: query.to_owned(),
            pack_id: pack_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            skill_node_id: skill_node_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            limit,
        };
        match svc.wiki_search(&q) {
            Ok(hits) => {
                WikiSearchResultJs::ok(hits.into_iter().map(WikiSearchHitJs::from).collect())
            }
            Err(e) => WikiSearchResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    pub fn info_wiki_resolve_skill(&self, skill_node_id: &str) -> WikiSkillResolutionResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiSkillResolutionResultJs::err(code, msg),
        };
        let res = match svc.wiki_resolve_skill(skill_node_id) {
            Ok(r) => r,
            Err(e) => return WikiSkillResolutionResultJs::err(info_err_code(&e), e.to_string()),
        };

        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };

        let mut proficiency: Option<u32> = None;
        let mut level: Option<String> = None;
        let mut skill_name: Option<LocalizedTextJs> = None;
        let mut node_tags: Vec<String> = Vec::new();
        let mut verified_slugs: HashSet<String> = HashSet::new();

        if ws.is_some()
            && let Ok(prog) = self.compute_current_progression(None)
            && let Some(node) = prog.nodes.iter().find(|n| n.id == skill_node_id)
        {
            proficiency = Some(u32::from(node.proficiency));
            level = Some(format!("{:?}", node.level).to_ascii_lowercase());
            skill_name = Some(LocalizedTextJs::from(node.name.clone()));
            node_tags = node.tags.clone();
            for vs in &node.verified_snippets {
                verified_slugs.insert(vs.slug.clone());
            }
        }

        let snippets: Vec<WikiSkillSnippetJs> = ws
            .as_ref()
            .map(|w| {
                find_workspace_snippets_for_skill(w, skill_node_id, &node_tags, &verified_slugs)
                    .into_iter()
                    .filter_map(|v| {
                        let obj = v.as_object()?;
                        Some(WikiSkillSnippetJs {
                            slug: obj.get("slug")?.as_str()?.to_owned(),
                            title: obj.get("title")?.as_str()?.to_owned(),
                            path: obj.get("path")?.as_str()?.to_owned(),
                            verified: obj.get("verified")?.as_bool().unwrap_or(false),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        WikiSkillResolutionResultJs::ok(WikiSkillResolutionJs {
            skill_node_id: res.skill_node_id,
            docs: res.docs.into_iter().map(WikiDocTocJs::from).collect(),
            proficiency,
            level,
            skill_name,
            snippets,
        })
    }

    pub fn info_wiki_get_skill_links_for_doc(&self, doc_uid: &str) -> WikiSkillLinksResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiSkillLinksResultJs::err(code, msg),
        };
        let links = match svc.wiki_get_skill_links_for_doc(doc_uid) {
            Ok(l) => l,
            Err(e) => return WikiSkillLinksResultJs::err(info_err_code(&e), e.to_string()),
        };

        let ws_open = self.session.core.lock().unwrap().workspace.is_some();
        let prog_nodes: HashMap<String, (u8, String, xcpc_domain::LocalizedText)> = if ws_open
            && !links.is_empty()
            && let Ok(prog) = self.compute_current_progression(None)
        {
            prog.nodes
                .into_iter()
                .map(|n| {
                    let lvl = format!("{:?}", n.level).to_ascii_lowercase();
                    (n.id, (n.proficiency, lvl, n.name))
                })
                .collect()
        } else {
            HashMap::new()
        };

        let enriched: Vec<SkillWikiLinkJs> = links
            .into_iter()
            .map(|link| {
                let mut dto = SkillWikiLinkJs::from(link);
                if let Some((prof, lvl, name)) = prog_nodes.get(&dto.skill_node_id) {
                    dto.proficiency = Some(u32::from(*prof));
                    dto.level = Some(lvl.clone());
                    dto.skill_name = Some(LocalizedTextJs::from(name.clone()));
                }
                dto
            })
            .collect();

        WikiSkillLinksResultJs::ok(enriched)
    }

    /// Manually link a skill node ID to a wiki document (`origin = "user"`).
    pub fn info_wiki_link_skill(
        &self,
        skill_node_id: &str,
        doc_uid: &str,
        anchor_hint: Option<&str>,
        link_kind: Option<&str>,
    ) -> WikiSkillLinkResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiSkillLinkResultJs::err(code, msg),
        };
        match svc.wiki_link_skill(skill_node_id, doc_uid, anchor_hint, link_kind) {
            Ok(link) => WikiSkillLinkResultJs::ok(SkillWikiLinkJs::from(link)),
            Err(e) => WikiSkillLinkResultJs::err(info_err_code(&e), e.to_string()),
        }
    }

    /// Remove a user-created skill-to-wiki link (`origin = "user"`).
    pub fn info_wiki_unlink_skill(
        &self,
        skill_node_id: &str,
        doc_uid: &str,
    ) -> WikiUnlinkSkillResultJs {
        let (_, svc) = match self.open_info_service() {
            Ok(pair) => pair,
            Err((code, msg)) => return WikiUnlinkSkillResultJs::err(code, msg),
        };
        match svc.wiki_unlink_skill(skill_node_id, doc_uid) {
            Ok(deleted) => WikiUnlinkSkillResultJs::ok(deleted),
            Err(e) => WikiUnlinkSkillResultJs::err(info_err_code(&e), e.to_string()),
        }
    }
}

/// Finds workspace snippets (`snippets/<slug>/`) matching `skill_node_id`
/// or any of `node_tags` (plus any snippets already verified for this skill node).
pub fn find_workspace_snippets_for_skill(
    ws: &Workspace,
    skill_node_id: &str,
    node_tags: &[String],
    verified_slugs: &HashSet<String>,
) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    let skill_lower = skill_node_id.to_ascii_lowercase();
    let tag_set: HashSet<String> = node_tags
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    if let Ok(summaries) = ws.list_snippet_summaries() {
        for s in summaries {
            let is_verified = verified_slugs.contains(&s.slug);
            let slug_lower = s.slug.to_ascii_lowercase();
            let tag_match = s.tags.iter().any(|t| {
                let tl = t.trim().to_ascii_lowercase();
                tl == skill_lower || tag_set.contains(&tl)
            });
            let slug_match = slug_lower == skill_lower
                || skill_lower
                    .split(['.', '-', '_'])
                    .filter(|seg| seg.len() >= 3)
                    .any(|seg| slug_lower.contains(seg));
            if is_verified || tag_match || slug_match {
                let path = if s.has_code {
                    format!("snippets/{}/code.hpp", s.slug)
                } else {
                    format!("snippets/{}/snippet.toml", s.slug)
                };
                if seen_paths.insert(path.clone()) {
                    out.push(json!({
                        "slug": s.slug,
                        "title": s.title,
                        "path": path,
                        "verified": is_verified,
                    }));
                }
            }
        }
    }

    out
}

fn default_true() -> bool {
    true
}

/// JSON input DTO for starting a local VP session.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VpStartInput {
    pub contest_id: String,
    pub team_name: String,
    #[serde(default = "default_true")]
    pub apply_freeze: bool,
    #[serde(default)]
    pub rule_set: Option<String>,
}

/// JSON patch DTO for updating VP session settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VpSettingsPatch {
    #[serde(default)]
    pub apply_freeze: Option<bool>,
    #[serde(default)]
    pub rule_set: Option<String>,
    #[serde(default)]
    pub team_name: Option<String>,
}

/// JSON input DTO for manually adding a VP run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VpAddRunInput {
    #[serde(default)]
    pub problem_index: Option<usize>,
    #[serde(default)]
    pub problem_label: Option<String>,
    pub timestamp_seconds: u64,
    pub status: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub external_run_id: Option<String>,
}

/// JSON patch DTO for updating an existing VP run.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VpUpdateRunPatch {
    #[serde(default)]
    pub problem_index: Option<usize>,
    #[serde(default)]
    pub timestamp_seconds: Option<u64>,
    #[serde(default)]
    pub status: Option<String>,
}

/// Ensures full `BoardContestData` (`meta + teams + runs`) is cached locally, lazily fetching
/// either via native protocol parsers (`srk` / `xcpcio` / `clics`) or `PluginManager::fetch_board_contest`.
pub fn ensure_board_contest_data_loaded_with_host(
    pm: &PluginManager,
    svc: &InfoService,
    contest_id: &str,
    force_fetch: bool,
    http_client: Arc<dyn HttpClient>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<Arc<BoardContestData>, InfoError> {
    let summary = svc
        .get_board_contest_meta(contest_id)?
        .ok_or_else(|| InfoError::NotFound(format!("board contest not found: {contest_id}")))?;

    if !force_fetch
        && summary.is_cached
        && let Ok(cached) = svc.load_board_contest_data(contest_id, false)
    {
        return Ok(cached);
    }

    let source = svc
        .get_source(&summary.source_id)?
        .ok_or_else(|| InfoError::NotFound(format!("source not found: {}", summary.source_id)))?;

    if source.kind != SourceKind::PluginBoard {
        return svc.load_board_contest_data(contest_id, force_fetch);
    }

    let contest_key = contest_id
        .split_once("::")
        .map(|(_, k)| k)
        .unwrap_or(contest_id);

    // If the plugin index provided a direct open-protocol `data_url` + `protocol` (`srk|xcpcio|clics`),
    // fetch and parse with Core's native open-protocol parser, then cache via `ingest_plugin_board_data`.
    if let Some(data_url) = summary
        .meta
        .data_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(proto) = summary
            .meta
            .extra
            .get("protocol")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
        && matches!(proto.as_str(), "srk" | "xcpcio" | "clics")
    {
        let fetcher = svc.fetcher();
        let mut data = match proto.as_str() {
            "srk" => {
                let opts = FetchOptions {
                    etag: None,
                    last_modified: None,
                    max_bytes: MAX_BOARD_BYTES,
                };
                let body = match fetcher.fetch(data_url, &opts)? {
                    FetchOutcome::Ok { body, .. } => body,
                    FetchOutcome::NotModified { .. } => {
                        return Err(InfoError::Http(format!(
                            "unexpected 304 for SRK fetch {data_url}"
                        )));
                    }
                };
                parse_srk_bytes(&body, &source.id, Some(contest_key))?
            }
            "xcpcio" => fetch_xcpcio_contest_remote(fetcher, data_url, &source.id, contest_key)?,
            "clics" => fetch_clics_contest_remote(fetcher, data_url, &source.id)?,
            _ => unreachable!(),
        };
        data.meta.id = summary.id.clone();
        data.meta.source_id = summary.source_id.clone();
        data.meta.data_url = Some(data_url.to_owned());
        if data.meta.year.is_none() {
            data.meta.year = summary.meta.year;
        }
        for (k, v) in &summary.meta.extra {
            data.meta
                .extra
                .entry(k.clone())
                .or_insert_with(|| v.clone());
        }
        data.meta.ensure_problem_labels();
        let data = Arc::new(data);
        svc.ingest_plugin_board_data(&data)?;
        return Ok(data);
    }

    // Otherwise invoke the plugin's `fetchBoardContest` export inside the QuickJS sandbox.
    let (pid, board_source_id) = parse_plugin_source_id(&source.id).ok_or_else(|| {
        InfoError::InvalidSource(format!("invalid plugin board source id: {}", source.id))
    })?;
    let ctx = PluginBoardContestContext {
        board_source_id: board_source_id.to_owned(),
        contest_id: contest_key.to_owned(),
    };
    let plugin_data = pm
        .fetch_board_contest_with_host(pid, &ctx, http_client, credentials)
        .map_err(|e| InfoError::Parse(format!("plugin fetchBoardContest failed: {e}")))?;
    let data = Arc::new(plugin_board_contest_to_data(
        &source.id,
        &summary.id,
        Some(&summary.meta),
        &plugin_data,
    ));
    svc.ingest_plugin_board_data(&data)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::thread;

    use xcpc_plugin::{MemoryCredentialStore, MockHttpClient};

    use crate::AppController;

    fn temp_dir(prefix: &str) -> std::path::PathBuf {
        let unique = format!(
            "{prefix}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn spawn_single_http_server(
        body: &'static str,
        content_type: &'static str,
    ) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{}/", addr.port()), handle)
    }

    #[test]
    fn plugin_lifecycle_sync_declarative_nav_and_declarative_feed() {
        let data_dir = temp_dir("xcpc-app-info-decl-data");
        let plugin_src = temp_dir("xcpc-app-info-decl-plugin");
        let (url, server) = spawn_single_http_server(
            r#"<html><body><table><tbody><tr><td><a href="/news/1">CCPC Final Notice</a></td><td>2026-11-01</td><td>Official notice</td></tr></tbody></table></body></html>"#,
            "text/html; charset=utf-8",
        );

        std::fs::create_dir_all(plugin_src.join("nav")).unwrap();
        std::fs::create_dir_all(plugin_src.join("feeds")).unwrap();
        std::fs::write(
            plugin_src.join("manifest.toml"),
            r#"
id = "decl-info-pack"
name = "Declarative Info Pack"
version = "1.0.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "starter"
name = { zh = "常用入口", en = "Starter Links" }
entry = "nav/starter.toml"

[[declarative_feeds]]
id = "ccpc-news"
name = { zh = "CCPC 公告", en = "CCPC News" }
entry = "feeds/ccpc.toml"
"#,
        )
        .unwrap();
        std::fs::write(
            plugin_src.join("nav/starter.toml"),
            r#"
schema_version = 1
name = "Starter"

[[categories]]
id = "oj"
name = { zh = "评测平台", en = "Online Judges" }
order = 1

[[entries]]
id = "cf"
category = "oj"
title = "Codeforces"
url = "https://codeforces.com"
description = "CP platform"
tags = ["contest"]
"#,
        )
        .unwrap();
        std::fs::write(
            plugin_src.join("feeds/ccpc.toml"),
            format!(
                r#"
schema_version = 1
id = "ccpc-news"
name = "CCPC News"
url = "{url}"
mode = "html"
ttl_seconds = 3600

[extract]
item_selector = "table tbody tr"
title = "td:nth-child(1) a"
url = "td:nth-child(1) a@href"
published_at = "td:nth-child(2)"
summary = "td:nth-child(3)"
"#
            ),
        )
        .unwrap();

        let ctrl = AppController::new(Some(data_dir.display().to_string()));
        let install = ctrl.state.install_plugin_from_path(&plugin_src, false);
        assert!(install.ok, "install failed: {:?}", install.error);

        // Declarative nav pack & declarative feed should be auto-registered & enabled (no pending_trust).
        let sources_res = ctrl.info_list_sources(None, false);
        assert!(sources_res.ok, "{:?}", sources_res.error);
        let sources = sources_res.sources;
        assert!(sources.iter().any(|s| {
            s.id == "plugin:decl-info-pack/starter" && s.kind.as_str() == "plugin_nav" && s.enabled
        }));
        assert!(sources.iter().any(|s| {
            s.id == "plugin:decl-info-pack/ccpc-news"
                && s.kind.as_str() == "declarative_feed"
                && s.enabled
        }));

        // Nav entries from declarative nav pack are immediately available.
        let nav_res = ctrl.info_list_nav(None, None, false);
        assert!(nav_res.ok);
        let nav = nav_res.nav.unwrap();
        assert_eq!(nav.categories[0].entries[0].title, "Codeforces");

        // Sync declarative feed against loopback HTTP server.
        let sync_res = ctrl.info_sync(Some("plugin:decl-info-pack/ccpc-news".to_owned()), true);
        assert!(sync_res.ok, "{:?}", sync_res.error);
        let results = sync_res.results;
        assert_eq!(results[0].status.as_str(), "updated");
        assert_eq!(results[0].items_upserted, 1);
        let _ = server.join();

        let items_res =
            ctrl.info_list_items(None, false, false, Some("CCPC".to_owned()), None, None);
        assert!(items_res.ok);
        let items = items_res.items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "CCPC Final Notice");

        // Disabling plugin marks its info sources as enabled = false.
        let dis = ctrl.state.set_plugin_enabled("decl-info-pack", false);
        assert!(dis.ok);
        let after_dis = ctrl.info_list_sources(None, false).sources;
        assert!(
            after_dis
                .iter()
                .filter(|s| s.plugin_id.as_deref() == Some("decl-info-pack"))
                .all(|s| !s.enabled)
        );

        // Uninstalling cleans up plugin sources.
        let uninst = ctrl.uninstall_plugin("decl-info-pack".to_owned());
        assert!(uninst.ok);
        let after_uninst = ctrl.info_list_sources(None, false).sources;
        assert!(
            after_uninst
                .iter()
                .all(|s| s.plugin_id.as_deref() != Some("decl-info-pack"))
        );

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&plugin_src);
    }

    #[test]
    fn plugin_lifecycle_sync_dynamic_quickjs_feed_and_nav() {
        let data_dir = temp_dir("xcpc-app-info-dyn-data");
        let plugin_src = temp_dir("xcpc-app-info-dyn-plugin");

        std::fs::write(
            plugin_src.join("manifest.toml"),
            r#"
id = "dyn-info-plugin"
name = "Dynamic Info Plugin"
version = "1.0.0"
entry = "index.js"
capabilities = ["info_source"]
nav_dynamic = true

[permissions]
domains = ["example.com"]

[[info_feeds]]
id = "updates"
name = { zh = "动态更新", en = "Updates" }
ttl_seconds = 600
"#,
        )
        .unwrap();
        std::fs::write(
            plugin_src.join("index.js"),
            r#"
function fetchInfoFeed(ctx) {
  return {
    items: [
      {
        id: "post-1",
        title: "ICPC World Finals Announcement",
        url: "https://example.com/posts/1",
        author: "ICPC",
        published_at: 1730000000,
        summary: "Short summary",
        content: "<p>Hello <b>World</b></p>",
        content_format: "html",
        tags: ["icpc", "finals"]
      }
    ]
  };
}

function fetchInfoNav() {
  return {
    categories: [{ id: "tools", name: { zh: "工具", en: "Tools" }, order: 1 }],
    entries: [
      {
        id: "board",
        category: "tools",
        title: "XCPC Board",
        url: "https://board.xcpcio.com",
        description: "Live scoreboard",
        tags: ["board"]
      }
    ]
  };
}

module.exports = { fetchInfoFeed, fetchInfoNav };
"#,
        )
        .unwrap();

        let ctrl = AppController::new(Some(data_dir.display().to_string()));
        let install = ctrl.state.install_plugin_from_path(&plugin_src, false);
        assert!(install.ok, "install failed: {:?}", install.error);

        // Plugin declares domains => pending_trust = true => sources are disabled until trusted.
        let before_trust = ctrl.info_list_sources(None, false).sources;
        assert!(
            before_trust
                .iter()
                .filter(|s| s.plugin_id.as_deref() == Some("dyn-info-plugin"))
                .all(|s| !s.enabled)
        );

        // Trust plugin => sources become enabled.
        let trust = ctrl.state.trust_plugin("dyn-info-plugin");
        assert!(trust.ok, "{:?}", trust.error);

        let sync_res = ctrl.state.info_sync_with_host(
            None,
            true,
            Arc::new(MockHttpClient::new(|_| {
                Err(xcpc_plugin::PluginError::InvalidArgument(
                    "no network expected".to_owned(),
                ))
            })),
            Arc::new(MemoryCredentialStore::default()),
        );
        assert!(sync_res.ok, "{:?}", sync_res.error);

        let items = ctrl
            .info_list_items(None, true, false, None, None, None)
            .items;
        assert_eq!(items.len(), 1);
        let item_id = items[0].id.clone();

        // Mark item read.
        assert!(ctrl.info_mark_item_read(item_id, true).ok);

        // Dynamic nav entries should be ingested.
        let nav = ctrl.info_list_nav(None, None, false).nav.unwrap();
        assert_eq!(nav.categories[0].entries[0].title, "XCPC Board");

        // Custom nav & pin/unpin + OPML roundtrip.
        let custom_res = ctrl.info_add_custom_nav(crate::CustomNavInputJs {
            title: "My Blog".to_owned(),
            url: Some("https://blog.example.com".to_owned()),
            description: Some("Notes".to_owned()),
            tags: vec!["blog".to_owned()],
            ..Default::default()
        });
        assert!(custom_res.ok, "{:?}", custom_res.error);
        let custom = custom_res.entry.unwrap();
        let custom_id = custom.id;
        assert!(ctrl.info_pin_nav(custom_id.clone()).ok);
        let pinned_nav = ctrl.info_list_nav(None, None, true).nav.unwrap();
        assert_eq!(pinned_nav.pinned.len(), 1);

        // Update custom nav to add copy_value/meta/note/detail and clear url.
        let updated_res = ctrl.info_update_custom_nav(
            custom_id.clone(),
            crate::CustomNavPatchJs {
                url: xcpc_domain::Patch::Clear,
                copy_value: xcpc_domain::Patch::Set("123456789".to_owned()),
                copy_label: xcpc_domain::Patch::Set("QQ 群".to_owned()),
                meta: xcpc_domain::Patch::Set("2026 赛季".to_owned()),
                note: xcpc_domain::Patch::Set("验证：学校+姓名".to_owned()),
                detail: xcpc_domain::Patch::Set("赛前通知群".to_owned()),
                ..Default::default()
            },
        );
        assert!(updated_res.ok, "{:?}", updated_res.error);
        let updated = updated_res.entry.unwrap();
        assert!(updated.url.is_none());
        assert_eq!(updated.copy_value.as_deref(), Some("123456789"));
        assert_eq!(updated.meta.as_deref(), Some("2026 赛季"));

        assert!(ctrl.info_unpin_nav(custom_id.clone()).ok);
        assert!(ctrl.info_remove_custom_nav(custom_id).ok);

        let opml_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<opml version="2.0">
  <body>
    <outline text="Codeforces Blog" type="rss" xmlUrl="https://codeforces.com/rss" />
  </body>
</opml>"#;
        let imp = ctrl.info_import_opml(opml_xml.to_owned());
        assert!(imp.ok, "{:?}", imp.error);
        let exp = ctrl.info_export_opml(None);
        assert!(exp.ok);
        assert!(
            exp.opml
                .as_deref()
                .unwrap()
                .contains("https://codeforces.com/rss")
        );

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&plugin_src);
    }

    #[test]
    fn plugin_table_nav_pack_preserves_layout_column_labels_and_copy_fields() {
        let data_dir = temp_dir("xcpc-app-info-table-data");
        let plugin_src = temp_dir("xcpc-app-info-table-plugin");

        std::fs::create_dir_all(plugin_src.join("nav")).unwrap();
        std::fs::write(
            plugin_src.join("manifest.toml"),
            r#"
id = "table-dir-pack"
name = "Table Directory Pack"
version = "1.0.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "groups"
name = { zh = "赛事交流群", en = "Contest Groups" }
entry = "nav/groups.toml"
"#,
        )
        .unwrap();
        std::fs::write(
            plugin_src.join("nav/groups.toml"),
            r#"
schema_version = 1
name = "Contest Groups"

[[categories]]
id = "contest-groups"
name = { zh = "赛事通知群", en = "Contest Groups" }
order = 1
layout = "table"

[categories.column_labels]
copy = { zh = "群号", en = "Group ID" }
meta = { zh = "赛季", en = "Season" }
note = { zh = "加群备注", en = "Join Note" }

[[entries]]
id = "icpc-nanjing-2026"
category = "contest-groups"
title = "ICPC 南京站选手群"
copy_value = "987654321"
copy_label = { zh = "QQ 群", en = "QQ" }
meta = { zh = "2026 秋季", en = "2026 Fall" }
note = { zh = "学校+队名", en = "School + Team" }
detail = { zh = "用于发布热身赛与正式赛通知", en = "Official contest announcements" }
tags = ["icpc", "qq"]
"#,
        )
        .unwrap();

        let ctrl = AppController::new(Some(data_dir.display().to_string()));
        let install = ctrl.state.install_plugin_from_path(&plugin_src, false);
        assert!(install.ok, "install failed: {:?}", install.error);

        let nav_res = ctrl.info_list_nav(None, Some("987654321".to_owned()), false);
        assert!(nav_res.ok, "{:?}", nav_res.error);
        let nav = nav_res.nav.unwrap();
        let cat = &nav.categories[0];
        assert_eq!(cat.layout.as_str(), "table");
        fn loc_get<'a>(v: Option<&'a crate::LocalizedTextJs>, k: &str) -> Option<&'a str> {
            match v {
                Some(crate::LocalizedTextJs::Map(m)) => m.get(k).map(String::as_str),
                _ => None,
            }
        }
        let labels = cat.column_labels.as_ref().unwrap();
        assert_eq!(loc_get(labels.copy.as_ref(), "zh"), Some("群号"));
        assert_eq!(loc_get(labels.meta.as_ref(), "en"), Some("Season"));
        let entry = &cat.entries[0];
        assert_eq!(entry.title, "ICPC 南京站选手群");
        assert!(entry.url.is_none());
        assert_eq!(entry.copy_value.as_deref(), Some("987654321"));
        assert_eq!(loc_get(entry.copy_label.as_ref(), "zh"), Some("QQ 群"));
        assert_eq!(loc_get(entry.meta.as_ref(), "zh"), Some("2026 秋季"));
        assert_eq!(loc_get(entry.note.as_ref(), "zh"), Some("学校+队名"));
        assert_eq!(
            loc_get(entry.detail.as_ref(), "zh"),
            Some("用于发布热身赛与正式赛通知")
        );

        // Search by meta should also match.
        let by_meta = ctrl
            .info_list_nav(None, Some("2026 秋季".to_owned()), false)
            .nav
            .unwrap();
        assert_eq!(by_meta.categories[0].entries.len(), 1);

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&plugin_src);
    }

    const SAMPLE_SRK_JSON: &str = r#"{
  "type": "general",
  "version": "0.3.14",
  "contest": {
    "title": { "zh-CN": "2026 ICPC 测试赛站", "en": "2026 ICPC Test Regional" },
    "startAt": "2026-05-01T01:00:00Z",
    "duration": [5, "h"],
    "frozenDuration": [1, "h"]
  },
  "problems": [
    { "alias": "A" },
    { "alias": "B" },
    { "alias": "C" }
  ],
  "series": [
    {
      "title": "All",
      "segments": [
        { "title": "Gold", "count": 1, "style": "gold" },
        { "title": "Silver", "count": 1, "style": "silver" },
        { "title": "Bronze", "count": 1, "style": "bronze" }
      ]
    }
  ],
  "rows": [
    {
      "user": { "id": "t1", "name": "Alpha", "organization": "Tsinghua" },
      "score": { "value": 3, "time": [120, "min"] },
      "statuses": [
        { "result": "FB", "time": [10, "min"], "tries": 1 },
        { "result": "AC", "time": [40, "min"], "tries": 2 },
        { "result": "AC", "time": [50, "min"], "tries": 1 }
      ]
    },
    {
      "user": { "id": "t2", "name": "Beta", "organization": "Peking" },
      "score": { "value": 2, "time": [90, "min"] },
      "statuses": [
        { "result": "AC", "time": [20, "min"], "tries": 1 },
        { "result": "AC", "time": [70, "min"], "tries": 1 },
        { "result": "RJ", "tries": 2 }
      ]
    },
    {
      "user": { "id": "t3", "name": "Gamma", "organization": "Fudan" },
      "score": { "value": 1, "time": [30, "min"] },
      "statuses": [
        { "result": "AC", "time": [30, "min"], "tries": 1 },
        { "result": null },
        { "result": null }
      ]
    }
  ]
}"#;

    #[test]
    fn board_plugin_sync_lazy_load_and_native_sources() {
        let data_dir = temp_dir("xcpc-app-board-plugin-data");
        let plugin_src = temp_dir("xcpc-app-board-plugin-src");
        let srk_file = data_dir.join("local-test.srk.json");
        std::fs::write(&srk_file, SAMPLE_SRK_JSON).unwrap();

        let (srk_url, srk_server) =
            spawn_single_http_server(SAMPLE_SRK_JSON, "application/json; charset=utf-8");

        std::fs::write(
            plugin_src.join("manifest.toml"),
            r#"
id = "mock-board-index"
name = "Mock Board Index"
version = "1.0.0"
entry = "index.js"
capabilities = ["info_source"]

[permissions]
domains = ["example.com"]

[[board_sources]]
id = "boards"
name = { zh = "测试榜单", en = "Test Boards" }
"#,
        )
        .unwrap();
        std::fs::write(
            plugin_src.join("index.js"),
            format!(
                r#"
function fetchBoardIndex(ctx) {{
  return {{
    contests: [
      {{
        id: "srk-remote-1",
        title: "Remote SRK Contest",
        year: 2026,
        category: "icpc",
        problem_count: 3,
        protocol: "srk",
        data_url: "{srk_url}"
      }},
      {{
        id: "plugin-custom-1",
        title: "Plugin Custom Contest",
        year: 2025,
        category: "ccpc",
        problem_count: 2,
        protocol: "plugin"
      }}
    ]
  }};
}}

function fetchBoardContest(ctx) {{
  return {{
    meta: {{
      id: ctx.contestId,
      title: "Plugin Custom Contest",
      year: 2025,
      category: "ccpc",
      duration_seconds: 18000,
      frozen_seconds: 3600,
      problem_count: 2,
      problem_labels: ["A", "B"],
      penalty_minutes: 20,
      medals: {{ gold: 1, silver: 1, bronze: 0 }},
      groups: [{{ id: "official", name: "Official" }}]
    }},
    teams: [
      {{ team_id: "p1", name: "PluginTeamA", organization: "ZJU", members: ["u1"], groups: ["official"] }},
      {{ team_id: "p2", name: "PluginTeamB", organization: "SJTU", members: ["u2"], groups: ["official"] }}
    ],
    runs: [
      {{ run_id: "r1", team_id: "p1", problem_index: 0, timestamp_seconds: 600, status: "AC" }},
      {{ run_id: "r2", team_id: "p1", problem_index: 1, timestamp_seconds: 1800, status: "AC" }},
      {{ run_id: "r3", team_id: "p2", problem_index: 0, timestamp_seconds: 1200, status: "AC" }}
    ]
  }};
}}

module.exports = {{ fetchBoardIndex, fetchBoardContest }};
"#
            ),
        )
        .unwrap();

        let ctrl = AppController::new(Some(data_dir.display().to_string()));

        // 1. Native add-board auto-detection & explicit kind.
        let s1 = ctrl.info_add_board_source(
            "https://board.xcpcio.com/index/contest_list.json".to_owned(),
            None,
            Some("XCPCIO".to_owned()),
            None,
        );
        assert!(s1.ok, "{:?}", s1.error);
        assert_eq!(s1.source.unwrap().kind.as_str(), "xcpcio_board");

        let s2 = ctrl.info_add_board_source(
            "https://domjudge.example.com/api/v4".to_owned(),
            None,
            None,
            None,
        );
        assert!(s2.ok, "{:?}", s2.error);
        assert_eq!(s2.source.unwrap().kind.as_str(), "clics_board");

        let s3 = ctrl.info_add_board_source(
            "https://cdn.example.com/2026.srk.json".to_owned(),
            None,
            None,
            None,
        );
        assert!(s3.ok, "{:?}", s3.error);
        assert_eq!(s3.source.unwrap().kind.as_str(), "srk_board");

        // 2. Local import + standings + timeline.
        let imp = ctrl.info_import_local_board(srk_file.to_str().unwrap().to_owned());
        assert!(imp.ok, "{:?}", imp.error);
        let imp_board = imp.contest.unwrap();
        let local_cid = imp_board.id;
        assert!(imp_board.is_cached);

        let standings_res =
            ctrl.info_get_board_standings(local_cid.clone(), None, false, None, None, None, None);
        assert!(standings_res.ok, "{:?}", standings_res.error);
        let st = standings_res.standings.unwrap();
        assert_eq!(st.total_teams, 3);
        assert_eq!(st.rows[0].team_name, "Alpha");

        let tl_res = ctrl.info_get_board_team_timeline(local_cid, "t1".to_owned(), None, false);
        assert!(tl_res.ok, "{:?}", tl_res.error);
        assert!(!tl_res.entries.is_empty());

        // 3. Install & trust plugin board source, sync index, lazy-load both contests.
        assert!(ctrl.state.install_plugin_from_path(&plugin_src, false).ok);
        assert!(ctrl.state.trust_plugin("mock-board-index").ok);

        let sync_res = ctrl.state.info_sync_with_host(
            Some("plugin:mock-board-index/boards"),
            true,
            Arc::new(MockHttpClient::new(|_| {
                Err(xcpc_plugin::PluginError::InvalidArgument(
                    "no plugin network expected".to_owned(),
                ))
            })),
            Arc::new(MemoryCredentialStore::default()),
        );
        assert!(sync_res.ok, "{:?}", sync_res.error);

        let boards_res = ctrl.info_list_boards(
            Some("plugin:mock-board-index/boards".to_owned()),
            None,
            None,
            None,
            false,
            None,
            None,
        );
        assert!(boards_res.ok, "{:?}", boards_res.error);
        let boards = boards_res.contests;
        assert_eq!(boards.len(), 2);
        assert!(boards.iter().all(|b| !b.is_cached));

        // 3a. Lazy-load plugin-protocol contest via fetchBoardContest.
        let p_st_res = ctrl.state.info_get_board_standings_with_host(
            "plugin:mock-board-index/boards::plugin-custom-1",
            None,
            false,
            Some("ccpc2026"),
            None,
            None,
            None,
            Arc::new(MockHttpClient::new(|_| {
                Err(xcpc_plugin::PluginError::InvalidArgument(
                    "no network".to_owned(),
                ))
            })),
            Arc::new(MemoryCredentialStore::default()),
        );
        assert!(p_st_res.ok, "{:?}", p_st_res.error);
        let p_st = p_st_res.standings.unwrap();
        assert_eq!(p_st.total_teams, 2);
        assert_eq!(p_st.rows[0].team_name, "PluginTeamA");
        assert_eq!(p_st.rule_set.as_str(), "ccpc2026");

        // 3b. Lazy-load SRK-protocol contest via direct loopback data_url.
        let srk_st_res = ctrl.info_get_board_standings(
            "plugin:mock-board-index/boards::srk-remote-1".to_owned(),
            None,
            false,
            None,
            None,
            None,
            None,
        );
        assert!(srk_st_res.ok, "{:?}", srk_st_res.error);
        let srk_st = srk_st_res.standings.unwrap();
        assert_eq!(srk_st.total_teams, 3);
        let _ = srk_server.join();

        // 4. Clear cache removes cached files.
        let cleared = ctrl.info_clear_board_cache();
        assert!(cleared.ok, "{:?}", cleared.error);
        assert!(cleared.removed >= 3);

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&plugin_src);
    }

    #[test]
    fn practice_groups_vp_problems_with_bindings_and_oj_upsolve() {
        use crate::info::open_info_service_in_dir;
        use xcpc_domain::{ProblemSource, TrainingLogEntry, TrainingLogStatus, TrainingStatus};
        use xcpc_info::{BoardRuleSet, BoardRunStatus};
        use xcpc_plugin::PluginManager;
        use xcpc_sync::SyncDb;

        let data_dir = temp_dir("xcpc-app-practice-data");
        let ws_dir = temp_dir("xcpc-app-practice-ws");
        let plugin_src = temp_dir("xcpc-app-practice-oj");
        xcpc_storage::init_workspace(&ws_dir).unwrap();
        let ws = xcpc_storage::Workspace::open(&ws_dir, false).unwrap();
        std::fs::write(
            plugin_src.join("manifest.toml"),
            "id = \"mock-oj\"\nname = \"Mock OJ\"\nversion = \"1.0.0\"\nentry = \"index.js\"\ncapabilities = [\"oj_source\"]\n",
        )
        .unwrap();
        std::fs::write(
            plugin_src.join("index.js"),
            r#"
function parseProblemUrl(url) {
  const m = /^https:\/\/oj\.example\/contest\/(\d+)\/problem\/([A-Z])$/.exec(url);
  if (!m) return null;
  return { platform: "mock-oj", problem_id: m[1] + m[2], contest_id: m[1], problem_index: m[2], url };
}
module.exports = { parseProblemUrl };
"#,
        )
        .unwrap();
        let ctrl = AppController::new(Some(data_dir.display().to_string()));
        assert!(ctrl.state.install_plugin_from_path(&plugin_src, false).ok);

        let srk_file = data_dir.join("practice.srk.json");
        std::fs::write(&srk_file, SAMPLE_SRK_JSON).unwrap();
        let svc = open_info_service_in_dir(&data_dir).unwrap();
        let contest_id = svc.import_local_board(&srk_file).unwrap().id;
        let session =
            crate::vp_store::start_vp(&ws, &svc, &contest_id, "me", false, BoardRuleSet::default())
                .unwrap();
        crate::vp_store::add_vp_run(&ws, &session.id, 0, 600, BoardRunStatus::Ac, None, None)
            .unwrap();
        crate::vp_store::add_vp_run(&ws, &session.id, 1, 900, BoardRunStatus::Wa, None, None)
            .unwrap();
        crate::vp_store::finish_vp(&ws, &svc, &session.id, None).unwrap();

        // Only A is written, once.
        assert_eq!(
            crate::practice::record_vp_acs(&svc, &ws, &session.id),
            Ok(1)
        );
        assert_eq!(
            crate::practice::record_vp_acs(&svc, &ws, &session.id),
            Ok(0)
        );

        // Bind the contest; B is re-bound by hand to a page no plugin recognises.
        let pm = PluginManager::new(&data_dir);
        let bound = crate::practice::bind_contest(
            &svc,
            &ws,
            &pm,
            &data_dir,
            &contest_id,
            "https://oj.example/contest/77/",
        )
        .unwrap();
        let binding = &bound.contests[&contest_id];
        assert_eq!(binding.url, "https://oj.example/contest/77");
        assert_eq!(binding.problems["C"].id.as_deref(), Some("77C"));
        crate::practice::bind_problem(&ws, &pm, &data_dir, &contest_id, "B", "https://x.example/b")
            .unwrap();
        let rebound = crate::practice::bind_contest(
            &svc,
            &ws,
            &pm,
            &data_dir,
            &contest_id,
            "https://oj.example/contest/77",
        )
        .unwrap();
        assert!(rebound.contests[&contest_id].problems["B"].manual);
        assert_eq!(
            rebound.contests[&contest_id].problems["B"].url,
            "https://x.example/b"
        );

        // OJ sync pulled an AC for the bound C → upsolved.
        let mut db = SyncDb::open(&data_dir).unwrap();
        db.upsert_submissions(
            "mock-oj",
            &[xcpc_plugin::OjSubmission {
                submission_id: "s1".into(),
                handle: "me".into(),
                contest_id: Some("77".into()),
                problem_index: Some("C".into()),
                problem_key: "77C".into(),
                problem_title: "C".into(),
                problem_url: None,
                raw_rating: None,
                normalized_rating: None,
                tags: vec![],
                verdict: "AC".into(),
                language: None,
                submitted_at: 1_800_000_000,
            }],
            "2026-12-04T00:00:00Z",
        )
        .unwrap();
        // A loose problem added by hand.
        ws.append_training_log(&TrainingLogEntry {
            title: Some("N-choice".into()),
            ..TrainingLogEntry::for_problem(
                "2026-12-04T00:00:00Z",
                None,
                Some(ProblemSource {
                    platform: "atcoder".into(),
                    id: "abc300_a".into(),
                    url: None,
                    difficulty: None,
                }),
                TrainingLogStatus::Todo,
            )
        })
        .unwrap();

        let view = crate::practice::practice_view(&svc, &ws, &db).unwrap();
        assert_eq!(view.vp_groups.len(), 1);
        let group = &view.vp_groups[0];
        assert!(!group.active);
        assert_eq!((group.done, group.total), (2, 3));
        let rows: Vec<(&str, TrainingStatus)> = group
            .problems
            .iter()
            .map(|p| (p.label.as_str(), p.status))
            .collect();
        assert_eq!(
            rows,
            [
                ("B", TrainingStatus::Attempted),
                ("A", TrainingStatus::Ac),
                ("C", TrainingStatus::Ac),
            ]
        );
        assert_eq!(group.problems[0].key, format!("board:{contest_id}/B"));
        assert!(group.problems[0].manual_binding);
        assert_eq!(
            group.problems[2].url.as_deref(),
            Some("https://oj.example/contest/77/problem/C")
        );
        // The VP's AC stays out of the loose list.
        assert_eq!(view.loose.len(), 1);
        assert_eq!(view.loose[0].key, "atcoder:abc300_a");
        assert!(view.done.is_empty());

        // A manual status wins over the VP result; clearing falls back to it.
        ws.append_training_log(&TrainingLogEntry::for_problem(
            "2026-12-04T01:00:00Z",
            None,
            Some(ProblemSource::board(&contest_id, "B")),
            TrainingLogStatus::Ac,
        ))
        .unwrap();
        let view = crate::practice::practice_view(&svc, &ws, &db).unwrap();
        assert_eq!(view.vp_groups[0].done, 3);

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&ws_dir);
        let _ = std::fs::remove_dir_all(&plugin_src);
    }

    #[test]
    fn vp_lifecycle_oj_sync_dedup_and_training_log_guards() {
        let data_dir = temp_dir("xcpc-app-vp-data");
        let ws_dir = temp_dir("xcpc-app-vp-ws");
        let oj_plugin_src = temp_dir("xcpc-app-vp-oj-plugin");
        xcpc_storage::init_workspace(&ws_dir).unwrap();

        let srk_file = data_dir.join("vp-test.srk.json");
        std::fs::write(&srk_file, SAMPLE_SRK_JSON).unwrap();

        // Create a mock oj_source plugin returning submissions for alice & bob.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        std::fs::write(
            oj_plugin_src.join("manifest.toml"),
            r#"
id = "mock-oj"
name = "Mock OJ"
version = "1.0.0"
entry = "index.js"
capabilities = ["oj_source"]
"#,
        )
        .unwrap();
        std::fs::write(
            oj_plugin_src.join("index.js"),
            format!(
                r#"
function syncSummary(ctx) {{
  return {{ handle: ctx.handle, solved_count: 1, solved_problem_keys: [] }};
}}
function syncSubmissions(ctx, cursor) {{
  if (ctx.handle === "alice") {{
    return {{
      submissions: [
        {{
          submission_id: "sub-alice-old",
          handle: "alice",
          contest_id: "1999",
          problem_index: "A",
          problem_key: "1999A",
          problem_title: "Old",
          verdict: "AC",
          submitted_at: {old_ts}
        }},
        {{
          submission_id: "sub-alice-other",
          handle: "alice",
          contest_id: "9999",
          problem_index: "A",
          problem_key: "9999A",
          problem_title: "Other Contest",
          verdict: "AC",
          submitted_at: {sub1_ts}
        }},
        {{
          submission_id: "sub-alice-1",
          handle: "alice",
          contest_id: "1999",
          problem_index: "A",
          problem_key: "1999A",
          problem_title: "Prob A",
          verdict: "AC",
          submitted_at: {sub1_ts}
        }}
      ]
    }};
  }}
  return {{
    submissions: [
      {{
        submission_id: "sub-bob-1",
        handle: "bob",
        contest_id: "1999",
        problem_index: "B",
        problem_key: "1999B",
        problem_title: "Prob B",
        verdict: "WA",
        submitted_at: {sub2_ts}
      }}
    ]
  }};
}}
module.exports = {{ syncSummary, syncSubmissions }};
"#,
                old_ts = now - 3600,
                sub1_ts = now + 900,
                sub2_ts = now + 1500,
            ),
        )
        .unwrap();

        let ws_dir = data_dir.join("ws");
        xcpc_storage::init_workspace(&ws_dir).unwrap();
        let ctrl = AppController::new(Some(data_dir.display().to_string()));
        assert!(
            ctrl.open_workspace(ws_dir.display().to_string(), false)
                .error
                .is_none()
        );
        assert!(
            ctrl.state
                .install_plugin_from_path(&oj_plugin_src, false)
                .ok
        );

        let imp = ctrl.info_import_local_board(srk_file.to_str().unwrap().to_owned());
        assert!(imp.ok, "{:?}", imp.error);
        let contest_id = imp.contest.unwrap().id;

        // 1. Start VP session.
        let start_res = ctrl.info_start_vp(crate::VpStartInputJs {
            contest_id: contest_id.clone(),
            team_name: "DreamTeam".to_owned(),
            apply_freeze: Some(true),
            rule_set: Some("icpc".to_owned()),
        });
        assert!(start_res.ok, "{:?}", start_res.error);
        let session_id = start_res.session.unwrap().id;

        // 2. Manual run add (by label), update, delete, elapsed & settings update.
        let add_run = ctrl.info_add_vp_run(
            session_id.clone(),
            crate::VpAddRunInputJs {
                problem_label: Some("C".to_owned()),
                timestamp_seconds: 600.0,
                status: "WA".to_owned(),
                ..Default::default()
            },
        );
        assert!(add_run.ok, "{:?}", add_run.error);
        let run_id = add_run.run.unwrap().id;

        let upd_run = ctrl.info_update_vp_run(
            run_id.clone(),
            crate::VpUpdateRunPatchJs {
                status: Some("TLE".to_owned()),
                timestamp_seconds: Some(720.0),
                ..Default::default()
            },
        );
        assert!(upd_run.ok, "{:?}", upd_run.error);
        assert!(ctrl.info_delete_vp_run(session_id.clone(), run_id).ok);

        assert!(ctrl.info_update_vp_elapsed(session_id.clone(), 2400).ok);
        let upd_set = ctrl.info_update_vp_settings(
            session_id.clone(),
            crate::VpSettingsPatchJs {
                rule_set: Some("ccpc2026".to_owned()),
                ..Default::default()
            },
        );
        assert!(upd_set.ok, "{:?}", upd_set.error);
        let renamed = ctrl.info_update_vp_settings(
            session_id.clone(),
            crate::VpSettingsPatchJs {
                team_name: Some("  Renamed Team ".to_owned()),
                ..Default::default()
            },
        );
        assert!(renamed.ok, "{:?}", renamed.error);
        assert_eq!(renamed.session.unwrap().team_name, "Renamed Team");
        let blank = ctrl.info_update_vp_settings(
            session_id.clone(),
            crate::VpSettingsPatchJs {
                team_name: Some("   ".to_owned()),
                ..Default::default()
            },
        );
        assert!(!blank.ok);
        assert!(
            ctrl.info_update_vp_settings(
                session_id.clone(),
                crate::VpSettingsPatchJs {
                    team_name: Some("DreamTeam".to_owned()),
                    ..Default::default()
                },
            )
            .ok
        );

        // 3. Add manual runs (A AC + B WA).
        let add_a = ctrl.info_add_vp_run(
            session_id.clone(),
            crate::VpAddRunInputJs {
                problem_label: Some("A".to_owned()),
                timestamp_seconds: 900.0,
                status: "AC".to_owned(),
                ..Default::default()
            },
        );
        assert!(add_a.ok, "{:?}", add_a.error);
        let add_b = ctrl.info_add_vp_run(
            session_id.clone(),
            crate::VpAddRunInputJs {
                problem_label: Some("B".to_owned()),
                timestamp_seconds: 1500.0,
                status: "WA".to_owned(),
                ..Default::default()
            },
        );
        assert!(add_b.ok, "{:?}", add_b.error);

        // 4. Live VP standings & finish.
        let vp_st = ctrl.info_compute_vp_standings(session_id.clone(), None, None, None);
        assert!(vp_st.ok, "{:?}", vp_st.error);
        let virtual_row = vp_st.standings.unwrap().virtual_row.unwrap();
        assert_eq!(virtual_row.team_name, "DreamTeam");
        assert_eq!(virtual_row.solved, 1);

        // Finishing with a writable workspace open records the VP's AC problems silently.
        ctrl.switch(xcpc_storage::Workspace::open(&ws_dir, false).unwrap());
        let fin = ctrl.info_finish_vp(session_id.clone(), None);
        assert!(fin.ok, "{:?}", fin.error);
        let summary = fin.summary.unwrap();
        assert_eq!(summary.session.solved_count, 1);
        assert!(summary.session.ended_at.is_some());
        assert!(!summary.upsolve_recommendations.is_empty());

        // 5. Only the VP's AC (A) is written, keyed by its stable board identity.
        let check_ws = xcpc_storage::Workspace::open(&ws_dir, true).unwrap();
        let logs = check_ws.read_training_logs().unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].status, xcpc_domain::TrainingLogStatus::Ac);
        assert_eq!(
            logs[0].source,
            Some(xcpc_domain::ProblemSource::board(&contest_id, "A"))
        );

        // VP history survives clear_board_cache.
        assert!(ctrl.info_clear_board_cache().ok);
        let got_sess = ctrl.info_get_vp_session(session_id.clone());
        assert!(got_sess.ok);
        assert!(got_sess.session.is_some());

        // Delete VP session.
        assert!(ctrl.info_delete_vp_session(session_id).ok);
        let list_after = ctrl.info_list_vp_sessions(None, None).sessions;
        assert!(list_after.is_empty());

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&ws_dir);
        let _ = std::fs::remove_dir_all(&oj_plugin_src);
    }

    #[test]
    fn wiki_lifecycle_mount_plugin_pack_search_notes_and_skill() {
        let data_dir = temp_dir("xcpc-app-wiki-data");
        let ws_dir = temp_dir("xcpc-app-wiki-ws");
        let local_wiki = temp_dir("xcpc-app-wiki-local");
        let plugin_src = temp_dir("xcpc-app-wiki-plugin");
        xcpc_storage::init_workspace(&ws_dir).unwrap();

        // 1. Create a mini local OI-wiki-like directory with mkdocs.yml, docs/ds/seg.md, and an image.
        std::fs::create_dir_all(local_wiki.join("docs/ds")).unwrap();
        std::fs::create_dir_all(local_wiki.join("docs/assets")).unwrap();
        std::fs::write(
            local_wiki.join("mkdocs.yml"),
            r#"site_name: Mini OI-wiki
docs_dir: docs
repo_url: https://github.com/OI-wiki/OI-wiki
nav:
  - 数据结构:
      - 线段树: ds/seg.md
"#,
        )
        .unwrap();
        std::fs::write(
            local_wiki.join("docs/ds/seg.md"),
            r#"# 线段树

线段树维护区间和与区间修改，支持 $O(\log n)$ 查询。

## 区间求和

```cpp
struct SegTree {
    int sum[400005];
};
```
"#,
        )
        .unwrap();
        std::fs::write(local_wiki.join("docs/assets/fig.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let ctrl = AppController::new(Some(data_dir.display().to_string()));

        // 2. Mount local wiki directory.
        let mounted = ctrl.info_wiki_mount_local(
            local_wiki.display().to_string(),
            Some("Mini OI-wiki".to_owned()),
        );
        assert!(mounted.ok, "{:?}", mounted.error);
        let mounted_pack = mounted.pack.unwrap();
        let pack_id = mounted_pack.pack_id;
        assert_eq!(mounted_pack.doc_count, 1);

        // 3. Scaffold and install a pure declarative `knowledge_pack` plugin (zero JS, no pending_trust).
        xcpc_plugin::init_plugin_scaffold(&plugin_src, xcpc_plugin::ScaffoldKind::KnowledgePack)
            .unwrap();
        let inst = ctrl.state.install_plugin_from_path(&plugin_src, false);
        assert!(inst.ok, "{:?}", inst.error);

        // Listing packs auto-syncs the installed `knowledge_pack` plugin.
        let packs_res = ctrl.info_wiki_list_packs();
        assert!(packs_res.ok, "{:?}", packs_res.error);
        let packs = packs_res.packs;
        assert_eq!(packs.len(), 2, "expected local + plugin pack: {packs:?}");
        assert!(packs.iter().any(|p| p.kind.as_str() == "plugin_pack"));

        // 4. Nav, path resolution, doc read, asset read, search.
        let nav_res = ctrl.info_wiki_get_nav(pack_id.clone());
        assert!(nav_res.ok, "{:?}", nav_res.error);
        let resolved_res = ctrl.info_wiki_resolve_path(pack_id.clone(), "ds/seg.md".to_owned());
        assert!(resolved_res.ok, "{:?}", resolved_res.error);
        let doc_uid = resolved_res.doc_uid.unwrap();

        let doc_res = ctrl.info_wiki_get_doc(doc_uid.clone());
        assert!(doc_res.ok, "{:?}", doc_res.error);
        let doc = doc_res.doc.unwrap();
        assert_eq!(doc.title, "线段树");

        let asset_res = ctrl.info_wiki_read_asset(pack_id.clone(), "assets/fig.png".to_owned());
        assert!(asset_res.ok, "{:?}", asset_res.error);
        let asset = asset_res.asset.unwrap();
        assert_eq!(asset.mime_type, "image/png");
        assert!(!asset.base64.as_deref().unwrap().is_empty());

        let search_res =
            ctrl.info_wiki_search("线段树".to_owned(), Some(pack_id.clone()), None, Some(5));
        assert!(search_res.ok, "{:?}", search_res.error);
        let hits = search_res.hits;
        assert!(!hits.is_empty());
        assert_eq!(hits[0].doc_uid, doc_uid);

        // 6. Skill resolution & doc skill links enriched with workspace proficiency & snippets.
        let rw_ws = xcpc_storage::Workspace::open(&ws_dir, false).unwrap();
        ctrl.switch(rw_ws);
        let skill_res = ctrl.info_wiki_resolve_skill("segtree".to_owned());
        assert!(skill_res.ok, "{:?}", skill_res.error);
        let skill_val = skill_res.resolution.unwrap();
        assert!(skill_val.proficiency.is_some());

        let links_res = ctrl.info_wiki_get_skill_links_for_doc(doc_uid.clone());
        assert!(links_res.ok, "{:?}", links_res.error);
        let links = links_res.links;
        assert!(
            links
                .iter()
                .any(|l| l.skill_node_id == "segtree" && l.proficiency.is_some())
        );

        // 8. User manual skill link & unlink via AppController.
        let link_res = ctrl.info_wiki_link_skill(
            "custom-user-skill".to_owned(),
            doc_uid.clone(),
            Some("sec-a".to_owned()),
            Some("reference".to_owned()),
        );
        assert!(link_res.ok, "{:?}", link_res.error);
        let links_after_add = ctrl
            .info_wiki_get_skill_links_for_doc(doc_uid.clone())
            .links;
        assert!(links_after_add.iter().any(|l| {
            l.skill_node_id == "custom-user-skill"
                && l.origin == "user"
                && l.anchor_hint.as_deref() == Some("sec-a")
        }));
        let unlink_res =
            ctrl.info_wiki_unlink_skill("custom-user-skill".to_owned(), doc_uid.clone());
        assert!(unlink_res.ok, "{:?}", unlink_res.error);

        // 9. Knowledge pack plugin disable immediately removes from wiki_index,
        //    and re-enable restores it cleanly.
        let plugin_pack = packs
            .iter()
            .find(|p| p.kind.as_str() == "plugin_pack")
            .expect("plugin pack installed");
        let plugin_id = plugin_pack.plugin_id.clone().unwrap();
        let plugin_pack_id = plugin_pack.pack_id.clone();
        let disable_res = ctrl.set_plugin_enabled(plugin_id.clone(), false);
        assert!(disable_res.ok, "{:?}", disable_res.error);
        let packs_after_disable = ctrl.info_wiki_list_packs().packs;
        assert!(
            !packs_after_disable
                .iter()
                .any(|p| p.pack_id == plugin_pack_id)
        );
        let enable_res = ctrl.set_plugin_enabled(plugin_id, true);
        assert!(enable_res.ok, "{:?}", enable_res.error);
        let packs_after_enable = ctrl.info_wiki_list_packs().packs;
        assert!(
            packs_after_enable
                .iter()
                .any(|p| p.pack_id == plugin_pack_id)
        );

        // 10. Remove pack.
        assert!(ctrl.info_wiki_remove_pack(pack_id).ok);

        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&ws_dir);
        let _ = std::fs::remove_dir_all(&local_wiki);
        let _ = std::fs::remove_dir_all(&plugin_src);
    }

    #[test]
    fn builtin_xcpc_official_syncs_announcements_and_releases_sources() {
        use super::{
            DB_FILENAME, InfoService, PluginManager, SourceKind, sync_plugins_into_info_service,
        };

        let data_dir =
            std::env::temp_dir().join(format!("xcpc-official-info-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        std::fs::create_dir_all(&data_dir).unwrap();

        let pm = PluginManager::new(&data_dir);
        let mut svc = InfoService::open(data_dir.join(DB_FILENAME)).unwrap();
        sync_plugins_into_info_service(&pm, &mut svc).unwrap();

        let sources = svc.list_sources(None, false).unwrap();
        let ann = sources
            .iter()
            .find(|s| s.id == "plugin:xcpc-official/announcements")
            .expect("announcements builtin source registered");
        let rel = sources
            .iter()
            .find(|s| s.id == "plugin:xcpc-official/releases")
            .expect("releases builtin source registered");

        assert!(ann.enabled);
        assert!(rel.enabled);
        assert_eq!(ann.kind, SourceKind::PluginFeed);
        assert_eq!(rel.kind, SourceKind::PluginFeed);
        assert_eq!(ann.plugin_id.as_deref(), Some("xcpc-official"));
        assert_eq!(rel.plugin_id.as_deref(), Some("xcpc-official"));

        // Disabling the builtin plugin turns both feed sources off cleanly.
        pm.set_enabled("xcpc-official", false).unwrap();
        sync_plugins_into_info_service(&pm, &mut svc).unwrap();
        let sources_after = svc.list_sources(None, false).unwrap();
        assert!(
            !sources_after
                .iter()
                .find(|s| s.id == "plugin:xcpc-official/announcements")
                .unwrap()
                .enabled
        );
        assert!(
            !sources_after
                .iter()
                .find(|s| s.id == "plugin:xcpc-official/releases")
                .unwrap()
                .enabled
        );

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn state_shared_board_cache_skips_disk_reads_and_avoids_vp_double_load() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!(
            "xcpc-board-mem-cache-{}-{nonce}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&data_dir);
        std::fs::create_dir_all(&data_dir).unwrap();

        let srk_path = data_dir.join("sample.srk.json");
        let srk_v1 = r#"{
            "type": "general",
            "version": "0.3.14",
            "contest": {
                "title": { "text": "Cache Regression Contest" },
                "startAt": "2025-10-01T00:00:00Z",
                "duration": [5, "h"],
                "frozenDuration": [1, "h"]
            },
            "problems": [{ "alias": "A" }, { "alias": "B" }],
            "rows": [
                {
                    "user": { "id": "t1", "name": { "text": "Alpha Original" }, "organization": { "text": "Uni" } },
                    "score": { "value": 1, "time": [20, "min"] },
                    "statuses": [{ "result": "AC", "time": [20, "min"], "tries": 1 }, {}]
                }
            ]
        }"#;
        std::fs::write(&srk_path, srk_v1).unwrap();

        let ws_dir = data_dir.join("ws");
        xcpc_storage::init_workspace(&ws_dir).unwrap();
        let state =
            crate::State::new_with_sources(Some(data_dir.clone()), Some(&ws_dir), &data_dir);
        let imported = state.info_import_local_board(srk_path.to_str().unwrap());
        assert!(imported.ok, "{:?}", imported.error);
        let contest_id = imported.contest.unwrap().id;

        let started = state.info_start_vp(&crate::VpStartInputJs {
            contest_id: contest_id.clone(),
            team_name: "MyVPTeam".to_owned(),
            apply_freeze: Some(false),
            rule_set: Some("original".to_owned()),
        });
        assert!(started.ok, "{:?}", started.error);
        let session_id = started.session.unwrap().id;

        // Simulate a cold in-memory cache (e.g., fresh app start with existing .json.gz on disk).
        state.services.board_mem_cache.clear();
        assert_eq!(state.services.board_mem_cache.disk_read_count(), 0);

        // Cold VP standings call must read .json.gz at most once (no double load).
        let vp_cold = state.info_compute_vp_standings(&session_id, None, None, None);
        assert!(vp_cold.ok, "{:?}", vp_cold.error);
        assert_eq!(
            state.services.board_mem_cache.disk_read_count(),
            1,
            "cold info_compute_vp_standings must perform at most 1 BoardCache::read"
        );

        // Warm calls to standings, timeline, and VP standings must perform zero disk reads.
        for _ in 0..5 {
            let st =
                state.info_get_board_standings(&contest_id, None, false, None, None, None, None);
            assert!(st.ok, "{:?}", st.error);
            let tl = state.info_get_board_team_timeline(&contest_id, "t1", None, false);
            assert!(tl.ok, "{:?}", tl.error);
            let vp = state.info_compute_vp_standings(&session_id, None, None, None);
            assert!(vp.ok, "{:?}", vp.error);
        }
        assert_eq!(
            state.services.board_mem_cache.disk_read_count(),
            1,
            "warm standings, timeline, and VP calls must skip BoardCache::read"
        );

        // Cold info_finish_vp must also read .json.gz at most once (no double load).
        state.services.board_mem_cache.clear();
        let fin = state.info_finish_vp(&session_id, Some(18_000));
        assert!(fin.ok, "{:?}", fin.error);
        assert_eq!(
            state.services.board_mem_cache.disk_read_count(),
            2,
            "cold info_finish_vp must perform at most 1 BoardCache::read"
        );

        // External modification of the .json.gz file on disk invalidates the cached entry.
        let disk_cache = xcpc_info::BoardCache::new(data_dir.join(xcpc_info::BOARD_CACHE_DIRNAME));
        let blob_path = disk_cache.path_for(&contest_id);
        let mut edited = disk_cache.read(&blob_path).unwrap();
        edited.teams[0].name = "Alpha Externally Updated".to_owned();
        disk_cache.write(&contest_id, &edited).unwrap();

        let st_edited =
            state.info_get_board_standings(&contest_id, None, false, None, None, None, None);
        assert!(st_edited.ok, "{:?}", st_edited.error);
        assert!(
            st_edited
                .standings
                .unwrap()
                .rows
                .iter()
                .any(|r| r.team_name == "Alpha Externally Updated")
        );
        assert_eq!(
            state.services.board_mem_cache.disk_read_count(),
            3,
            "external .json.gz edit must invalidate cache and trigger a fresh read"
        );

        // Re-importing the contest refreshes the shared cache immediately.
        let srk_v2 = srk_v1.replace("Alpha Original", "Alpha Reimported");
        std::fs::write(&srk_path, srk_v2).unwrap();
        let reimported = state.info_import_local_board(srk_path.to_str().unwrap());
        assert!(reimported.ok, "{:?}", reimported.error);
        let st_reimported =
            state.info_get_board_standings(&contest_id, None, false, None, None, None, None);
        assert!(st_reimported.ok, "{:?}", st_reimported.error);
        assert!(
            st_reimported
                .standings
                .unwrap()
                .rows
                .iter()
                .any(|r| r.team_name == "Alpha Reimported")
        );
        assert_eq!(
            state.services.board_mem_cache.disk_read_count(),
            3,
            "re-import should update shared cache without requiring an extra disk read"
        );

        // Clearing board cache evicts in-memory entries immediately.
        let cleared = state.info_clear_board_cache();
        assert!(cleared.ok, "{:?}", cleared.error);
        assert!(state.services.board_mem_cache.is_empty());
        let st_after_clear =
            state.info_get_board_standings(&contest_id, None, false, None, None, None, None);
        assert!(!st_after_clear.ok);

        let _ = std::fs::remove_dir_all(&data_dir);
    }
}
