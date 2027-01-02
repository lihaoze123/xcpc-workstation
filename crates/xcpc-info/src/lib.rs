//! Core engine for XCPC Workstation Info Hub (`<dataDir>/info.db`).
//!
//! Provides:
//! - SQLite + FTS5 persistence with versioned migrations (`db`)
//! - Tier-1 RSS 2.0 / Atom 1.0 / JSON Feed 1.1 parsers (`feed`), OPML 2.0 (`opml`),
//!   and TOML/JSON navigation manifests (`nav`)
//! - Tier-2 non-Turing-complete declarative HTML/JSON feed extraction (`declarative`)
//! - HTML/Markdown/Text sanitization to safe Markdown with zero remote image fetches (`sanitize`)
//! - HTTPS-only conditional HTTP fetching with hop-by-hop redirect validation (`fetch`, `security`)
//! - Unified Board & VP models (`board_model`), RankLand / XCPCIO / CLICS protocol parsers
//!   (`board_parsers`), millisecond in-memory standings engine (`board_engine`), and gzip
//!   compressed board cache (`board_cache`)
//! - High-level `InfoService` facade for `xcpc-app`, `xcpc-mcp`, and CLI (`service`)

pub mod board_cache;
pub mod board_engine;
pub mod board_model;
pub mod board_parsers;
pub mod date;
pub mod db;
pub mod declarative;
pub mod encoding;
pub mod error;
pub mod favicon;
pub mod feed;
pub mod feed_render;
pub mod fetch;
pub mod model;
pub mod nav;
pub mod opml;
pub mod sanitize;
pub mod security;
pub mod service;
pub mod wiki_db;
pub mod wiki_kpack;
pub mod wiki_model;
pub mod wiki_nav;
pub mod wiki_parser;
pub mod wiki_render;
pub mod wiki_service;
pub mod wiki_sync;

pub use board_cache::{
    BOARD_CACHE_DIRNAME, BoardBlobFingerprint, BoardCache, BoardMemoryCache,
    DEFAULT_BOARD_MEM_CACHE_MAX_BYTES, DEFAULT_BOARD_MEM_CACHE_MAX_ENTRIES,
    estimate_board_contest_bytes,
};
pub use board_engine::{
    StandingsOptions, VIRTUAL_TEAM_ID, compute_problem_solved_counts, compute_standings,
    team_timeline,
};
pub use board_model::{
    BOARD_FALLBACK_SECTION_UNDATED, BOARD_FALLBACK_TYPE_OTHER, BOARD_TYPE_ORDER, BoardContestData,
    BoardContestMeta, BoardContestQuery, BoardContestSummary, BoardGroupPath, BoardListEntry,
    BoardMedal, BoardMedalConfig, BoardMedalLine, BoardMedalLines, BoardProblemCell,
    BoardProblemCellStatus, BoardProblemStat, BoardRow, BoardRuleSet, BoardRun, BoardRunStatus,
    BoardSection, BoardStandings, BoardTeam, BoardTypeTab, DEFAULT_BOARD_DURATION_SECONDS,
    DEFAULT_BOARD_FROZEN_SECONDS, DEFAULT_BOARD_PENALTY_MINUTES, TeamTimelineEntry,
    UpsolveRecommendation, VirtualMedalDelta, VpFinishSummary, VpRun, VpSession, board_group_path,
    build_board_tree, default_problem_label, is_warmup_contest, pair_board_warmups,
    warmup_base_title,
};
pub use board_parsers::{
    fetch_clics_contest_remote, fetch_xcpcio_contest_remote, import_local_board_from_path,
    normalize_epoch_seconds, normalize_run_timestamp_seconds, parse_clics_contest_json,
    parse_clics_contests_list, parse_clics_event_feed, parse_srk_bytes, parse_xcpcio_contest,
    parse_xcpcio_contest_list,
};
pub use db::{
    DB_FILENAME, InfoDb, LEGACY_VP_EXPORT_FILENAME, LEGACY_VP_EXPORT_IMPORTED_FILENAME,
    LEGACY_VP_EXPORT_SCHEMA_VERSION, LegacyVpExportFile, LegacyVpRunRecord, LegacyVpSessionRecord,
    SCHEMA_VERSION,
};
pub use declarative::{
    DeclarativeExtractSpec, DeclarativeFeedSpec, DeclarativeMode, MAX_DECLARATIVE_ITEMS,
    extract_declarative_items, validate_declarative_spec,
};
pub use error::{InfoError, Result};
pub use favicon::{FaviconStore, IconData, IconRequest, load_bundled_icon, normalize_icon};
pub use feed::{ParsedFeed, parse_feed};
pub use feed_render::{FeedRenderDoc, render_feed_markdown, render_note_markdown};
pub use fetch::{FetchOptions, FetchOutcome, Fetcher, HttpFetcher};
pub use model::{
    ContentFormat, CustomNavEntry, CustomNavInput, CustomNavPatch, DEFAULT_RETENTION_LIMIT,
    DEFAULT_TTL_SECONDS, FeedItemInput, FeedQuery, InfoItem, InfoItemSummary, InfoSource,
    LocalizedText, MAX_NAV_COPY_VALUE_CHARS, MAX_NAV_DETAIL_CHARS, NavCategoryGroup,
    NavCategoryInput, NavColumnLabels, NavEntry, NavEntryInput, NavLayout, NavListResult,
    NavPayloadInput, NavQuery, OpmlImportReport, SourceFilter, SourceKind, SyncResult, SyncStatus,
};
pub use nav::{
    MAX_NAV_CATEGORIES, MAX_NAV_ENTRIES, NavManifest, NavManifestCategory, NavManifestEntry,
    ParsedNavManifest, parse_nav_manifest, validate_nav_manifest,
};
pub use opml::{OpmlOutline, ParsedOpml, export_opml, parse_opml};
pub use sanitize::{SUMMARY_MAX_CHARS, build_summary, html_to_markdown, sanitize_content};
pub use security::{
    MAX_BOARD_BYTES, MAX_BOARD_ZIP_ENTRIES, MAX_BOARD_ZIP_UNCOMPRESSED_BYTES,
    MAX_DECLARATIVE_DESCRIPTOR_BYTES, MAX_DECLARATIVE_RESPONSE_BYTES, MAX_FEED_BYTES,
    MAX_NAV_BYTES, MAX_OPML_BYTES, MAX_REDIRECT_HOPS, compute_stable_item_key,
    normalize_url_for_dedup, resolve_and_validate_external_url, validate_external_url,
    validate_source_url,
};
pub use service::{InfoService, LOCAL_BOARD_SOURCE_ID, MAX_SYNC_CONCURRENCY};
pub use wiki_db::{
    BUILTIN_ALGO_ALIASES, WIKI_INDEX_DB_FILENAME, WIKI_INDEX_SCHEMA_VERSION, WikiIndexDb,
    tokenize_for_short_fts, tokenize_query_for_short_fts,
};
pub use wiki_kpack::{
    build_kpack, build_kpack_with_limit, import_kpack, parse_and_validate_kpack_manifest,
    validate_kpack_manifest,
};
pub use wiki_model::{
    KPACK_MAX_BYTES, KPACK_MAX_ENTRIES, KPACK_MAX_UNCOMPRESSED_BYTES, KpackBuildReport,
    KpackManifest, SkillWikiLink, TaslAttribution, WIKI_EXCERPT_MAX_CHARS, WIKI_MAX_SNIPPET_DEPTH,
    WikiAssetData, WikiCodeBlock, WikiDoc, WikiDocRegistryEntry, WikiDocStatus, WikiDocToc,
    WikiLayoutFlavor, WikiMathDiagnostic, WikiMathFormula, WikiNavNode, WikiPack, WikiPackKind,
    WikiRedirect, WikiRedirectSource, WikiSearchHit, WikiSearchQuery, WikiSection, WikiSectionMeta,
    WikiSkillResolution, WikiSyncReport, estimate_tokens, normalize_rel_path,
};
pub use wiki_nav::{
    ParsedPackConfig, build_flat_dir_nav, detect_cp_redirect_stub, detect_pack_config,
    parse_literate_nav, parse_mkdocs_yml, parse_redirects_file, parse_zensical_toml,
    resolve_relative_md,
};
pub use wiki_parser::{
    ParsedWikiChunk, ParsedWikiDocument, SnippetExpansionResult, WikiFrontmatter, WikiParseContext,
    apply_mitex_compat_preamble, convert_wiki_math_isolated, expand_snippets,
    normalize_math_delimiters, parse_wiki_document, sanitize_wiki_html, strip_frontmatter,
    transform_admonitions_and_tabs, uslugify,
};
pub use wiki_render::{
    RenderBlock, RenderFootnote, RenderInline, WikiRenderDoc, WikiRenderSection,
    render_wiki_markdown,
};
pub use wiki_sync::{BUILTIN_SKILL_WIKI_PATHS, sync_wiki_pack};

#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wiki_tests;
