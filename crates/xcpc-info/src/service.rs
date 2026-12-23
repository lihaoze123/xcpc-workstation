use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use url::Url;

use crate::board_cache::{BOARD_CACHE_DIRNAME, BoardBlobFingerprint, BoardCache, BoardMemoryCache};
use crate::board_engine::{
    StandingsOptions, compute_problem_solved_counts, compute_standings, team_timeline,
};
use crate::board_model::{
    BoardContestData, BoardContestMeta, BoardContestQuery, BoardContestSummary, BoardRuleSet,
    BoardRunStatus, BoardStandings, TeamTimelineEntry, VpFinishSummary, VpRun, VpSession,
};
use crate::board_parsers::{
    XcpcioHtmlTarget, extract_xcpcio_html_config, fetch_clics_contest_remote,
    fetch_xcpcio_contest_remote, import_local_board_from_path, is_xcpcio_single_contest_config,
    parse_clics_contests_list, parse_srk_bytes, parse_xcpcio_contest_list,
};
use crate::date::now_unix_secs;
use crate::db::InfoDb;
use crate::declarative::{
    DeclarativeFeedSpec, extract_declarative_items, validate_declarative_spec,
};
use crate::error::{InfoError, Result};
use crate::feed::parse_feed;
use crate::fetch::{FetchOptions, FetchOutcome, Fetcher, HttpFetcher};
use crate::model::{
    CustomNavEntry, CustomNavInput, CustomNavPatch, DEFAULT_RETENTION_LIMIT, DEFAULT_TTL_SECONDS,
    FeedItemInput, FeedQuery, InfoItem, InfoItemSummary, InfoSource, LocalizedText, NavListResult,
    NavPayloadInput, NavQuery, OpmlImportReport, SourceFilter, SourceKind, SyncResult, SyncStatus,
};
use crate::nav::parse_nav_manifest;
use crate::opml::{export_opml, parse_opml};
use crate::security::{
    MAX_BOARD_BYTES, MAX_DECLARATIVE_RESPONSE_BYTES, MAX_FEED_BYTES, MAX_NAV_BYTES,
    native_source_id, plugin_source_id, sha256_hex, short_hash, validate_source_url,
};
use crate::wiki_db::{WIKI_INDEX_DB_FILENAME, WikiIndexDb};

/// Default concurrency cap for silent/manual multi-source network refreshes (§4.3).
pub const MAX_SYNC_CONCURRENCY: usize = 4;

/// Built-in source ID for locally imported board contests.
pub const LOCAL_BOARD_SOURCE_ID: &str = "local:boards";

static VP_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// High-level facade for `xcpc-app`, `xcpc-mcp`, and CLI consumers.
pub struct InfoService {
    pub(crate) db: InfoDb,
    fetcher: Arc<dyn Fetcher>,
    retention_limit: usize,
    board_cache: Option<BoardCache>,
    mem_board_cache: Arc<BoardMemoryCache>,
    pub(crate) wiki_index: WikiIndexDb,
    pub(crate) wiki_packs_dir: Option<PathBuf>,
    /// Called with `(done, total)` pages while a wiki pack syncs.
    pub(crate) wiki_progress: Option<Box<WikiProgressFn>>,
}

/// Progress of a wiki sync: pages processed so far, pages in the pack.
pub type WikiProgressFn = dyn FnMut(usize, usize) + Send;

impl InfoService {
    /// Reports `(done, total)` pages while wiki packs sync (mount, import, relocate, sync).
    pub fn set_wiki_progress(&mut self, progress: Box<WikiProgressFn>) {
        self.wiki_progress = Some(progress);
    }

    /// Returns the shared HTTP fetcher backing this service instance.
    pub fn fetcher(&self) -> &dyn Fetcher {
        self.fetcher.as_ref()
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let db = InfoDb::open(path)?;
        let data_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let cache_dir = data_dir.join(BOARD_CACHE_DIRNAME);
        let wiki_index = WikiIndexDb::open(data_dir.join(WIKI_INDEX_DB_FILENAME))?;
        let wiki_packs_dir = Some(data_dir.join("wiki_packs"));
        Ok(Self {
            db,
            fetcher: Arc::new(HttpFetcher::new()),
            retention_limit: DEFAULT_RETENTION_LIMIT,
            board_cache: Some(BoardCache::new(cache_dir)),
            mem_board_cache: Arc::new(BoardMemoryCache::new()),
            wiki_index,
            wiki_packs_dir,
            wiki_progress: None,
        })
    }

    /// Opens `info.db` (and sibling `wiki_index.db`) in SQLite read-only mode when present,
    /// or falls back to empty in-memory databases without creating any directories or files on disk.
    pub fn open_read_only_or_empty(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let db = match InfoDb::open_read_only(path)? {
            Some(db) => db,
            None => InfoDb::open_in_memory()?,
        };
        let data_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let cache_dir = data_dir.join(BOARD_CACHE_DIRNAME);
        let board_cache = cache_dir.is_dir().then(|| BoardCache::new(cache_dir));
        let wiki_index = match WikiIndexDb::open_read_only(data_dir.join(WIKI_INDEX_DB_FILENAME))? {
            Some(idx) => idx,
            None => WikiIndexDb::open_in_memory()?,
        };
        let wiki_packs_dir = {
            let dir = data_dir.join("wiki_packs");
            dir.is_dir().then_some(dir)
        };
        Ok(Self {
            db,
            fetcher: Arc::new(HttpFetcher::new()),
            retention_limit: DEFAULT_RETENTION_LIMIT,
            board_cache,
            mem_board_cache: Arc::new(BoardMemoryCache::new()),
            wiki_index,
            wiki_packs_dir,
            wiki_progress: None,
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let db = InfoDb::open_in_memory()?;
        let wiki_index = WikiIndexDb::open_in_memory()?;
        Ok(Self {
            db,
            fetcher: Arc::new(HttpFetcher::new()),
            retention_limit: DEFAULT_RETENTION_LIMIT,
            board_cache: None,
            mem_board_cache: Arc::new(BoardMemoryCache::new()),
            wiki_index,
            wiki_packs_dir: None,
            wiki_progress: None,
        })
    }

    pub fn with_fetcher(db: InfoDb, fetcher: Arc<dyn Fetcher>) -> Self {
        let wiki_index = WikiIndexDb::open_in_memory()
            .expect("in-memory wiki_index.db initialization should not fail");
        Self {
            db,
            fetcher,
            retention_limit: DEFAULT_RETENTION_LIMIT,
            board_cache: None,
            mem_board_cache: Arc::new(BoardMemoryCache::new()),
            wiki_index,
            wiki_packs_dir: None,
            wiki_progress: None,
        }
    }

    pub fn with_wiki_packs_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.wiki_packs_dir = Some(dir.into());
        self
    }

    pub fn wiki_index(&self) -> &WikiIndexDb {
        &self.wiki_index
    }

    pub fn wiki_index_mut(&mut self) -> &mut WikiIndexDb {
        &mut self.wiki_index
    }

    pub fn with_board_cache_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.board_cache = Some(BoardCache::new(dir));
        self
    }

    /// Attach a shared bounded in-memory board cache (e.g. owned by `State`) so repeated
    /// `InfoService::open` calls reuse parsed `Arc<BoardContestData>` payloads.
    pub fn with_shared_board_cache(mut self, cache: Arc<BoardMemoryCache>) -> Self {
        self.mem_board_cache = cache;
        self
    }

    pub fn shared_board_cache(&self) -> &Arc<BoardMemoryCache> {
        &self.mem_board_cache
    }

    pub fn with_retention_limit(mut self, limit: usize) -> Self {
        self.retention_limit = limit.max(1);
        self
    }

    pub fn db(&self) -> &InfoDb {
        &self.db
    }

    pub fn db_mut(&mut self) -> &mut InfoDb {
        &mut self.db
    }

    // -----------------------------------------------------------------------
    // Source CRUD
    // -----------------------------------------------------------------------

    pub fn add_feed_source(
        &self,
        url: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
    ) -> Result<InfoSource> {
        let parsed = validate_source_url(url)?;
        let normalized_url = parsed.to_string();
        let id = native_source_id("feed", &normalized_url);
        let display_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| default_source_name(&normalized_url));

        let source = InfoSource {
            id,
            kind: SourceKind::FeedUrl,
            name: LocalizedText::Plain(display_name),
            url: Some(normalized_url),
            plugin_id: None,
            enabled: true,
            ttl_seconds: ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS).max(60),
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: None,
            filter: SourceFilter::default(),
            created_at: now_unix_secs(),
        };
        self.db.upsert_source(&source)?;
        Ok(self.db.get_source(&source.id)?.unwrap_or(source))
    }

    /// Add a remote HTTPS or local file navigation manifest source.
    pub fn add_nav_source(
        &self,
        url_or_path: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
    ) -> Result<InfoSource> {
        let trimmed = url_or_path.trim();
        if trimmed.is_empty() {
            return Err(InfoError::InvalidUrl(
                "nav source URL or path must not be empty".to_string(),
            ));
        }

        let stored_loc = if is_http_like(trimmed) {
            validate_source_url(trimmed)?.to_string()
        } else {
            trimmed.to_string()
        };
        let default_name = default_source_name(&stored_loc);

        let id = native_source_id("nav", &stored_loc);
        let display_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or(default_name);

        let source = InfoSource {
            id,
            kind: SourceKind::NavUrl,
            name: LocalizedText::Plain(display_name),
            url: Some(stored_loc),
            plugin_id: None,
            enabled: true,
            ttl_seconds: ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS).max(60),
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: None,
            filter: SourceFilter::default(),
            created_at: now_unix_secs(),
        };
        self.db.upsert_source(&source)?;
        Ok(self.db.get_source(&source.id)?.unwrap_or(source))
    }

    /// Add or update a Tier-2 declarative feed source (native or plugin-declared).
    pub fn add_declarative_feed(
        &self,
        spec: &DeclarativeFeedSpec,
        plugin_id: Option<&str>,
    ) -> Result<InfoSource> {
        validate_declarative_spec(spec)?;
        let id = match plugin_id {
            Some(pid) => plugin_source_id(pid, &spec.id),
            None => native_source_id("decl", &format!("{}:{}", spec.id, spec.url)),
        };
        let config_json = serde_json::to_string(spec)?;
        let source = InfoSource {
            id,
            kind: SourceKind::DeclarativeFeed,
            name: spec.name.clone(),
            url: Some(spec.url.clone()),
            plugin_id: plugin_id.map(ToOwned::to_owned),
            enabled: true,
            ttl_seconds: spec.ttl_seconds.max(60),
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: Some(config_json),
            filter: SourceFilter::default(),
            created_at: now_unix_secs(),
        };
        self.db.upsert_source(&source)?;
        Ok(self.db.get_source(&source.id)?.unwrap_or(source))
    }

    /// Register or update a Tier-3 plugin feed/nav source.
    pub fn upsert_plugin_source(
        &self,
        plugin_id: &str,
        source_id: &str,
        kind: SourceKind,
        name: impl Into<LocalizedText>,
        ttl_seconds: Option<i64>,
        enabled: bool,
    ) -> Result<InfoSource> {
        self.upsert_plugin_source_with_filter(
            plugin_id,
            source_id,
            kind,
            name,
            ttl_seconds,
            enabled,
            SourceFilter::default(),
        )
    }

    /// Register or update a Tier-3 plugin feed/nav source with an optional initial filter
    /// applied only on first insertion (existing user-configured filters are preserved on update).
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_plugin_source_with_filter(
        &self,
        plugin_id: &str,
        source_id: &str,
        kind: SourceKind,
        name: impl Into<LocalizedText>,
        ttl_seconds: Option<i64>,
        enabled: bool,
        initial_filter: SourceFilter,
    ) -> Result<InfoSource> {
        let name = match name.into() {
            LocalizedText::Plain(p) => LocalizedText::Plain(p.trim().to_string()),
            other => other,
        };
        if !kind.is_plugin() {
            return Err(InfoError::InvalidSource(format!(
                "expected plugin_feed or plugin_nav, got {kind}"
            )));
        }
        let id = plugin_source_id(plugin_id, source_id);
        let source = InfoSource {
            id,
            kind,
            name,
            url: None,
            plugin_id: Some(plugin_id.to_string()),
            enabled,
            ttl_seconds: ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS).max(60),
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: None,
            filter: initial_filter.normalized(),
            created_at: now_unix_secs(),
        };
        self.db.upsert_source(&source)?;
        Ok(self.db.get_source(&source.id)?.unwrap_or(source))
    }

    pub fn set_source_filter(&self, id: &str, filter: &SourceFilter) -> Result<InfoSource> {
        self.db.set_source_filter(id, filter)
    }

    pub fn list_sources(
        &self,
        kind: Option<SourceKind>,
        enabled_only: bool,
    ) -> Result<Vec<InfoSource>> {
        self.db.list_sources(kind, enabled_only)
    }

    pub fn get_source(&self, id: &str) -> Result<Option<InfoSource>> {
        self.db.get_source(id)
    }

    pub fn update_source(
        &self,
        id: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
        enabled: Option<bool>,
    ) -> Result<InfoSource> {
        self.db.update_source(id, name, ttl_seconds, enabled)
    }

    pub fn set_source_enabled(&self, id: &str, enabled: bool) -> Result<InfoSource> {
        self.db.update_source(id, None, None, Some(enabled))
    }

    pub fn remove_source(&self, id: &str) -> Result<bool> {
        self.db.remove_source(id)
    }

    // -----------------------------------------------------------------------
    // Sync (Single + Bounded-Concurrency Batch)
    // -----------------------------------------------------------------------

    /// Check whether a source is due for sync at `now` (respecting TTL cooldown and backoff).
    pub fn should_sync_source(source: &InfoSource, now: i64, force: bool) -> bool {
        if !source.enabled {
            return false;
        }
        if force {
            return true;
        }
        if let Some(next_retry) = source.next_retry_at
            && now < next_retry
        {
            return false;
        }
        if let Some(last_synced) = source.last_synced_at
            && now < last_synced.saturating_add(source.ttl_seconds)
        {
            return false;
        }
        true
    }

    /// Sync a single native (`feed_url`, `nav_url`) or Tier-2 (`declarative_feed`) source.
    pub fn sync_source(&mut self, source_id: &str, force: bool) -> Result<SyncResult> {
        let source = self
            .db
            .get_source(source_id)?
            .ok_or_else(|| InfoError::NotFound(format!("source not found: {source_id}")))?;
        let now = now_unix_secs();

        if !Self::should_sync_source(&source, now, force) {
            return Ok(SyncResult {
                source_id: source.id,
                status: SyncStatus::SkippedCooldown,
                items_upserted: 0,
                items_pruned: 0,
                warnings: Vec::new(),
                error: None,
            });
        }

        let fetched = fetch_source_payload(&source, self.fetcher.as_ref());
        self.apply_fetched_source(&source, fetched, now)
    }

    /// Sync all enabled native & declarative sources with bounded concurrency (`MAX_SYNC_CONCURRENCY = 4`).
    pub fn sync_all(&mut self, force: bool) -> Result<Vec<SyncResult>> {
        let now = now_unix_secs();
        let all_sources = self.db.list_sources(None, true)?;

        let mut results = Vec::new();
        let mut to_fetch = Vec::new();

        for src in all_sources {
            if src.kind.is_plugin() || src.kind == SourceKind::LocalBoard {
                continue; // Tier-3 QuickJS plugins are orchestrated by xcpc-app; local boards are imported on demand
            }
            if !Self::should_sync_source(&src, now, force) {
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
            to_fetch.push(src);
        }

        // Fetch in chunks of MAX_SYNC_CONCURRENCY using scoped threads, then apply sequentially to SQLite.
        for chunk in to_fetch.chunks(MAX_SYNC_CONCURRENCY) {
            let fetcher = Arc::clone(&self.fetcher);
            let fetched_batch: Vec<(&InfoSource, Result<FetchedPayload>)> =
                std::thread::scope(|s| {
                    let handles: Vec<_> = chunk
                        .iter()
                        .map(|src| {
                            let f = Arc::clone(&fetcher);
                            s.spawn(move || (src, fetch_source_payload(src, f.as_ref())))
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| {
                            h.join().unwrap_or_else(|_| {
                                panic!("sync worker thread panicked unexpectedly")
                            })
                        })
                        .collect()
                });

            for (src, payload) in fetched_batch {
                let res = self.apply_fetched_source(src, payload, now)?;
                results.push(res);
            }
        }

        Ok(results)
    }

    fn apply_fetched_source(
        &mut self,
        source: &InfoSource,
        fetched: Result<FetchedPayload>,
        now: i64,
    ) -> Result<SyncResult> {
        let payload = match fetched {
            Ok(p) => p,
            Err(err) => {
                let msg = err.to_string();
                self.db.record_sync_failure(&source.id, now, &msg)?;
                return Ok(SyncResult {
                    source_id: source.id.clone(),
                    status: SyncStatus::Error,
                    items_upserted: 0,
                    items_pruned: 0,
                    warnings: Vec::new(),
                    error: Some(msg),
                });
            }
        };

        match payload {
            FetchedPayload::NotModified {
                etag,
                last_modified,
            } => {
                self.db.record_sync_success(
                    &source.id,
                    now,
                    etag.as_deref(),
                    last_modified.as_deref(),
                    None,
                )?;
                Ok(SyncResult {
                    source_id: source.id.clone(),
                    status: SyncStatus::NotModified,
                    items_upserted: 0,
                    items_pruned: 0,
                    warnings: Vec::new(),
                    error: None,
                })
            }
            FetchedPayload::Body {
                body,
                body_hash,
                content_type,
                etag,
                last_modified,
                final_url,
                hint_ext,
            } => {
                // Layer 2: SHA-256 body hash skip (§4.3)
                if source.body_hash.as_deref() == Some(body_hash.as_str()) {
                    self.db.record_sync_success(
                        &source.id,
                        now,
                        etag.as_deref(),
                        last_modified.as_deref(),
                        Some(&body_hash),
                    )?;
                    return Ok(SyncResult {
                        source_id: source.id.clone(),
                        status: SyncStatus::UnchangedHash,
                        items_upserted: 0,
                        items_pruned: 0,
                        warnings: Vec::new(),
                        error: None,
                    });
                }

                // Parse/apply failures must stay scoped to this source: record them and
                // keep syncing the rest instead of aborting the whole round with `?`.
                let mut apply = || -> Result<(usize, usize, Vec<String>, Option<LocalizedText>)> {
                    match source.kind {
                        SourceKind::FeedUrl => {
                            let parsed = parse_feed(
                                &body,
                                content_type.as_deref(),
                                final_url.as_deref().or(source.url.as_deref()),
                            )?;
                            let base = parsed
                                .link
                                .as_deref()
                                .or(final_url.as_deref())
                                .or(source.url.as_deref())
                                .and_then(|u| Url::parse(u).ok());
                            let (upserted, pruned) = self.db.upsert_feed_items(
                                &source.id,
                                &parsed.items,
                                now,
                                self.retention_limit,
                                base.as_ref(),
                            )?;
                            Ok((
                                upserted,
                                pruned,
                                parsed.warnings,
                                parsed.title.map(LocalizedText::Plain),
                            ))
                        }
                        SourceKind::NavUrl => {
                            let mut parsed = parse_nav_manifest(&body, hint_ext.as_deref())?;
                            let manifest_loc = final_url.as_deref().or(source.url.as_deref());
                            for entry in &mut parsed.payload.entries {
                                entry.icon = entry
                                    .icon
                                    .take()
                                    .and_then(|icon| resolve_manifest_icon(manifest_loc, &icon));
                            }
                            let count = self.db.replace_source_nav(&source.id, &parsed.payload)?;
                            Ok((count, 0, parsed.warnings, Some(parsed.name)))
                        }
                        SourceKind::DeclarativeFeed => {
                            let raw_cfg = source.config_json.as_deref().ok_or_else(|| {
                                InfoError::InvalidSource(format!(
                                    "declarative source '{}' missing config_json",
                                    source.id
                                ))
                            })?;
                            let spec: DeclarativeFeedSpec = serde_json::from_str(raw_cfg)?;
                            let (items, warnings) =
                                extract_declarative_items(&spec, &body, content_type.as_deref())?;
                            let base = Url::parse(&spec.url).ok();
                            let (upserted, pruned) = self.db.upsert_feed_items(
                                &source.id,
                                &items,
                                now,
                                self.retention_limit,
                                base.as_ref(),
                            )?;
                            Ok((upserted, pruned, warnings, None))
                        }
                        SourceKind::XcpcioBoard => {
                            let base_url = final_url.as_deref().or(source.url.as_deref());
                            if let Some(page_url) = base_url
                                && let Ok(html) = std::str::from_utf8(&body)
                                && let Some(target) = extract_xcpcio_html_config(html, page_url)
                            {
                                match target {
                                    XcpcioHtmlTarget::SingleContest {
                                        contest_key,
                                        data_base_url,
                                    } => {
                                        let mut data = fetch_xcpcio_contest_remote(
                                            self.fetcher.as_ref(),
                                            &data_base_url,
                                            &source.id,
                                            &contest_key,
                                        )?;
                                        data.meta.data_url = Some(data_base_url);
                                        self.store_board_contest_data(&data, now)?;
                                        Ok((
                                            1,
                                            0,
                                            Vec::new(),
                                            Some(LocalizedText::Plain(data.meta.title)),
                                        ))
                                    }
                                    XcpcioHtmlTarget::Index { index_url } => {
                                        validate_source_url(&index_url)?;
                                        let idx_body = match self.fetcher.fetch(
                                            &index_url,
                                            &FetchOptions {
                                                etag: None,
                                                last_modified: None,
                                                max_bytes: MAX_BOARD_BYTES,
                                            },
                                        )? {
                                            FetchOutcome::Ok { body, .. } => body,
                                            FetchOutcome::NotModified { .. } => Vec::new(),
                                        };
                                        let contests = parse_xcpcio_contest_list(
                                            &idx_body,
                                            &source.id,
                                            Some(&index_url),
                                        )?;
                                        let count =
                                            self.db.upsert_board_contests_batch(&contests)?;
                                        Ok((count, 0, Vec::new(), None))
                                    }
                                }
                            } else if is_xcpcio_single_contest_config(&body)
                                && let Some(cfg_url) = base_url
                            {
                                let data_base_url = cfg_url
                                    .trim_end_matches('/')
                                    .strip_suffix("/config.json")
                                    .unwrap_or(cfg_url.trim_end_matches('/'))
                                    .to_string();
                                let contest_key = Url::parse(&data_base_url)
                                    .ok()
                                    .map(|u| u.path().trim_matches('/').to_string())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| default_source_name(&data_base_url));
                                let mut data = fetch_xcpcio_contest_remote(
                                    self.fetcher.as_ref(),
                                    &data_base_url,
                                    &source.id,
                                    &contest_key,
                                )?;
                                data.meta.data_url = Some(data_base_url);
                                self.store_board_contest_data(&data, now)?;
                                Ok((
                                    1,
                                    0,
                                    Vec::new(),
                                    Some(LocalizedText::Plain(data.meta.title)),
                                ))
                            } else {
                                let contests =
                                    parse_xcpcio_contest_list(&body, &source.id, base_url)?;
                                let count = self.db.upsert_board_contests_batch(&contests)?;
                                Ok((count, 0, Vec::new(), None))
                            }
                        }
                        SourceKind::ClicsBoard => {
                            let api_base =
                                final_url.as_deref().or(source.url.as_deref()).map(|u| {
                                    u.trim_end_matches('/')
                                        .strip_suffix("/contests")
                                        .unwrap_or(u.trim_end_matches('/'))
                                });
                            let contests = parse_clics_contests_list(&body, &source.id, api_base)?;
                            let count = self.db.upsert_board_contests_batch(&contests)?;
                            Ok((count, 0, Vec::new(), None))
                        }
                        SourceKind::SrkBoard => {
                            let url_ref = final_url.as_deref().or(source.url.as_deref());
                            let key_hint = url_ref.map(default_source_name);
                            let mut data = parse_srk_bytes(&body, &source.id, key_hint.as_deref())?;
                            data.meta.data_url = url_ref.map(ToOwned::to_owned);
                            self.store_board_contest_data(&data, now)?;
                            Ok((
                                1,
                                0,
                                Vec::new(),
                                Some(LocalizedText::Plain(data.meta.title)),
                            ))
                        }
                        SourceKind::LocalBoard => Err(InfoError::InvalidSource(
                            "local board sources are populated via import_local_board".to_string(),
                        )),
                        SourceKind::PluginFeed
                        | SourceKind::PluginNav
                        | SourceKind::PluginBoard => Err(InfoError::InvalidSource(
                            "plugin sources must be ingested via ingest_plugin_* methods"
                                .to_string(),
                        )),
                    }
                };
                let apply_result = apply();

                match apply_result {
                    Ok((items_upserted, items_pruned, warnings, title)) => {
                        // Sources added without an explicit name default to the host / file
                        // stem; replace that placeholder with the feed's or manifest's own title.
                        if let Some(title) = title.filter(|t| !t.is_empty())
                            && source.url.as_deref().is_some_and(|u| {
                                source.name == LocalizedText::Plain(default_source_name(u))
                            })
                        {
                            self.db.rename_source(&source.id, &title)?;
                        }
                        self.db.record_sync_success(
                            &source.id,
                            now,
                            etag.as_deref(),
                            last_modified.as_deref(),
                            Some(&body_hash),
                        )?;
                        Ok(SyncResult {
                            source_id: source.id.clone(),
                            status: SyncStatus::Updated,
                            items_upserted,
                            items_pruned,
                            warnings,
                            error: None,
                        })
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        self.db.record_sync_failure(&source.id, now, &msg)?;
                        Ok(SyncResult {
                            source_id: source.id.clone(),
                            status: SyncStatus::Error,
                            items_upserted: 0,
                            items_pruned: 0,
                            warnings: Vec::new(),
                            error: Some(msg),
                        })
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Plugin Ingestion & Lifecycle
    // -----------------------------------------------------------------------

    pub fn ingest_plugin_feed(
        &mut self,
        source_id: &str,
        items: &[FeedItemInput],
    ) -> Result<SyncResult> {
        let _source = self
            .db
            .get_source(source_id)?
            .ok_or_else(|| InfoError::NotFound(format!("source not found: {source_id}")))?;
        let now = now_unix_secs();
        let (upserted, pruned) =
            self.db
                .upsert_feed_items(source_id, items, now, self.retention_limit, None)?;
        self.db
            .record_sync_success(source_id, now, None, None, None)?;
        Ok(SyncResult {
            source_id: source_id.to_string(),
            status: SyncStatus::Updated,
            items_upserted: upserted,
            items_pruned: pruned,
            warnings: Vec::new(),
            error: None,
        })
    }

    pub fn ingest_plugin_nav(
        &mut self,
        source_id: &str,
        payload: &NavPayloadInput,
    ) -> Result<SyncResult> {
        let _source = self
            .db
            .get_source(source_id)?
            .ok_or_else(|| InfoError::NotFound(format!("source not found: {source_id}")))?;
        let now = now_unix_secs();
        let count = self.db.replace_source_nav(source_id, payload)?;
        self.db
            .record_sync_success(source_id, now, None, None, None)?;
        Ok(SyncResult {
            source_id: source_id.to_string(),
            status: SyncStatus::Updated,
            items_upserted: count,
            items_pruned: 0,
            warnings: Vec::new(),
            error: None,
        })
    }

    pub fn record_plugin_sync_error(&self, source_id: &str, error: &str) -> Result<()> {
        self.db
            .record_sync_failure(source_id, now_unix_secs(), error)?;
        Ok(())
    }

    pub fn set_plugin_enabled(&self, plugin_id: &str, enabled: bool) -> Result<usize> {
        self.db.set_plugin_enabled(plugin_id, enabled)
    }

    pub fn uninstall_plugin_sources(&mut self, plugin_id: &str) -> Result<usize> {
        self.db.uninstall_plugin_sources(plugin_id)
    }

    // -----------------------------------------------------------------------
    // Feed Item Queries & Actions
    // -----------------------------------------------------------------------

    pub fn list_items(&self, query: &FeedQuery) -> Result<Vec<InfoItemSummary>> {
        self.db.list_items(query)
    }

    pub fn get_item(&self, id: &str) -> Result<Option<InfoItem>> {
        self.db.get_item(id)
    }

    pub fn mark_read(&self, id: &str, is_read: bool) -> Result<bool> {
        self.db.set_item_read(id, is_read)
    }

    pub fn mark_all_read(&self, source_id: Option<&str>) -> Result<usize> {
        self.db.mark_all_read(source_id)
    }

    pub fn set_starred(&self, id: &str, is_starred: bool) -> Result<bool> {
        self.db.set_item_starred(id, is_starred)
    }

    pub fn toggle_starred(&self, id: &str) -> Result<bool> {
        self.db.toggle_item_starred(id)
    }

    // -----------------------------------------------------------------------
    // Navigation Queries & Actions
    // -----------------------------------------------------------------------

    pub fn list_nav(&self, query: &NavQuery) -> Result<NavListResult> {
        self.db.list_nav(query)
    }

    pub fn add_custom_nav(&self, input: &CustomNavInput) -> Result<CustomNavEntry> {
        self.db.add_custom_nav(input)
    }

    pub fn list_custom_nav(&self) -> Result<Vec<CustomNavEntry>> {
        self.db.list_custom_nav()
    }

    pub fn upsert_custom_nav_with_id(
        &self,
        id: &str,
        input: &CustomNavInput,
    ) -> Result<CustomNavEntry> {
        self.db.upsert_custom_nav_with_id(id, input)
    }

    pub fn upsert_portable_source(&self, source: &InfoSource) -> Result<()> {
        self.db.upsert_source(source)
    }

    pub fn update_custom_nav(&self, id: &str, patch: &CustomNavPatch) -> Result<CustomNavEntry> {
        self.db.update_custom_nav(id, patch)
    }

    pub fn remove_custom_nav(&self, id: &str) -> Result<bool> {
        self.db.remove_custom_nav(id)
    }

    pub fn pin_nav(&self, entry_id: &str) -> Result<()> {
        self.db.pin_nav(entry_id)
    }

    pub fn unpin_nav(&self, entry_id: &str) -> Result<bool> {
        self.db.unpin_nav(entry_id)
    }

    // -----------------------------------------------------------------------
    // OPML Import / Export
    // -----------------------------------------------------------------------

    pub fn import_opml_bytes(&self, bytes: &[u8]) -> Result<OpmlImportReport> {
        let parsed = parse_opml(bytes)?;
        let existing_urls: std::collections::HashSet<String> = self
            .db
            .list_sources(Some(SourceKind::FeedUrl), false)?
            .into_iter()
            .filter_map(|s| s.url)
            .collect();

        let mut report = OpmlImportReport {
            added: Vec::new(),
            skipped_duplicates: parsed.skipped_duplicates,
            warnings: parsed.warnings,
        };

        for outline in parsed.outlines {
            if existing_urls.contains(&outline.xml_url) {
                report.skipped_duplicates += 1;
                continue;
            }
            let src = self.add_feed_source(&outline.xml_url, Some(&outline.title), None)?;
            report.added.push(src);
        }

        Ok(report)
    }

    pub fn export_opml_string(&self, title: Option<&str>) -> Result<String> {
        let sources = self.db.list_sources(Some(SourceKind::FeedUrl), false)?;
        Ok(export_opml(
            &sources,
            title.unwrap_or("XCPC Workstation Feeds"),
        ))
    }

    // -----------------------------------------------------------------------
    // Board Sources, Cache & Standings (Phase 9B)
    // -----------------------------------------------------------------------

    /// Add a native remote board source (`XcpcioBoard`, `ClicsBoard`, or `SrkBoard`).
    pub fn add_board_source(
        &self,
        kind: SourceKind,
        url: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
    ) -> Result<InfoSource> {
        if !kind.is_native_remote_board() {
            return Err(InfoError::InvalidSource(format!(
                "expected xcpcio_board, clics_board, or srk_board, got {kind}"
            )));
        }
        let parsed = validate_source_url(url)?;
        let normalized_url = parsed.to_string();
        let prefix = match kind {
            SourceKind::XcpcioBoard => "xcpcio",
            SourceKind::ClicsBoard => "clics",
            SourceKind::SrkBoard => "srk",
            _ => "board",
        };
        let id = native_source_id(prefix, &normalized_url);
        let display_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| default_source_name(&normalized_url));

        let source = InfoSource {
            id,
            kind,
            name: LocalizedText::Plain(display_name),
            url: Some(normalized_url),
            plugin_id: None,
            enabled: true,
            ttl_seconds: ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS * 2).max(60),
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: None,
            filter: SourceFilter::default(),
            created_at: now_unix_secs(),
        };
        self.db.upsert_source(&source)?;
        Ok(self.db.get_source(&source.id)?.unwrap_or(source))
    }

    /// Ensure the built-in `"local:boards"` source exists for locally imported contests.
    pub fn ensure_local_board_source(&self) -> Result<InfoSource> {
        if let Some(existing) = self.db.get_source(LOCAL_BOARD_SOURCE_ID)? {
            return Ok(existing);
        }
        let source = InfoSource {
            id: LOCAL_BOARD_SOURCE_ID.to_string(),
            kind: SourceKind::LocalBoard,
            name: LocalizedText::Map {
                zh: Some("本地导入榜单".to_string()),
                en: Some("Local Imported Boards".to_string()),
            },
            url: None,
            plugin_id: None,
            enabled: true,
            ttl_seconds: 0,
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: None,
            filter: SourceFilter::default(),
            created_at: now_unix_secs(),
        };
        self.db.upsert_source(&source)?;
        Ok(self.db.get_source(&source.id)?.unwrap_or(source))
    }

    /// Upsert plugin-provided `BoardContestMeta` index entries for a `plugin_board` source.
    pub fn ingest_plugin_board_index(
        &mut self,
        source_id: &str,
        contests: &[BoardContestMeta],
    ) -> Result<SyncResult> {
        let _source = self
            .db
            .get_source(source_id)?
            .ok_or_else(|| InfoError::NotFound(format!("source not found: {source_id}")))?;
        let now = now_unix_secs();
        let normalized: Vec<BoardContestMeta> = contests
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, mut m)| {
                m.source_id = source_id.to_string();
                if !m.id.contains("::") {
                    m.id = format!("{source_id}::{}", m.id);
                }
                m.index_order = Some(u32::try_from(i).unwrap_or(u32::MAX));
                m.ensure_problem_labels();
                m
            })
            .collect();
        let upserted = self.db.upsert_board_contests_batch(&normalized)?;
        // The index is the source's whole catalog: contests it dropped go too (unless a VP uses them).
        let keep: Vec<String> = normalized.iter().map(|m| m.id.clone()).collect();
        let (pruned, blobs) = self.db.prune_board_contests_for_source(source_id, &keep)?;
        self.remove_board_blobs(&blobs);
        self.db
            .record_sync_success(source_id, now, None, None, None)?;
        Ok(SyncResult {
            source_id: source_id.to_string(),
            status: SyncStatus::Updated,
            items_upserted: upserted,
            items_pruned: pruned,
            warnings: Vec::new(),
            error: None,
        })
    }

    /// Cache full plugin-provided `BoardContestData` to disk (or memory) and update DB metadata.
    pub fn ingest_plugin_board_data(&self, data: &BoardContestData) -> Result<BoardContestSummary> {
        let now = now_unix_secs();
        self.store_board_contest_data(data, now)?;
        let (summary, _) = self.db.get_board_contest(&data.meta.id)?.ok_or_else(|| {
            InfoError::NotFound(format!("board contest not found: {}", data.meta.id))
        })?;
        Ok(summary)
    }

    /// Import a local board file (`.srk.json`, `.zip`) or directory (XCPCIO / CLICS) into the DB & cache.
    pub fn import_local_board(&self, path: impl AsRef<Path>) -> Result<BoardContestSummary> {
        let local_source = self.ensure_local_board_source()?;
        let data = import_local_board_from_path(path.as_ref(), &local_source.id)?;
        let now = now_unix_secs();
        self.store_board_contest_data(&data, now)?;
        let (summary, _) = self.db.get_board_contest(&data.meta.id)?.ok_or_else(|| {
            InfoError::NotFound(format!("board contest not found: {}", data.meta.id))
        })?;
        Ok(summary)
    }

    /// List indexed board contests matching the query.
    pub fn list_board_contests(
        &self,
        query: &BoardContestQuery,
    ) -> Result<Vec<BoardContestSummary>> {
        self.db.list_board_contests(query)
    }

    /// Fetch indexed metadata for a single board contest.
    pub fn get_board_contest_meta(&self, contest_id: &str) -> Result<Option<BoardContestSummary>> {
        Ok(self.db.get_board_contest(contest_id)?.map(|(s, _)| s))
    }

    /// Load full `BoardContestData` (`meta + teams + runs`) from local memory or disk cache only,
    /// without fetching remote sources or mutating `info.db`. Returns `Ok(None)` if not cached.
    pub fn load_cached_board_contest_data(
        &self,
        contest_id: &str,
    ) -> Result<Option<Arc<BoardContestData>>> {
        let Some((_, blob_path)) = self.db.get_board_contest(contest_id)? else {
            return Ok(None);
        };
        let Some(ref bp) = blob_path else {
            return Ok(None);
        };
        if bp.starts_with("mem://") {
            return Ok(self.mem_board_cache.get_mem(contest_id));
        }
        if let Some(ref cache) = self.board_cache {
            let path = Path::new(bp);
            if let Some(fp) = BoardBlobFingerprint::from_path(path)? {
                if let Some(cached) = self.mem_board_cache.get_disk(contest_id, &fp) {
                    return Ok(Some(cached));
                }
                let data = Arc::new(cache.read(path)?);
                self.mem_board_cache.record_disk_read();
                self.mem_board_cache.insert(
                    contest_id.to_string(),
                    bp.clone(),
                    Arc::clone(&data),
                    Some(fp),
                );
                return Ok(Some(data));
            }
        }
        Ok(None)
    }

    /// Fetch indexed metadata for a board contest, lazily backfilling persisted `solved_counts`
    /// and normalized `problem_labels` once from the cached board archive if missing.
    /// Steady-state calls perform zero `.json.gz` decompressions.
    pub fn ensure_board_solved_counts(
        &self,
        contest_id: &str,
    ) -> Result<Option<BoardContestSummary>> {
        let Some(mut summary) = self.get_board_contest_meta(contest_id)? else {
            return Ok(None);
        };
        if !summary.is_cached {
            return Ok(Some(summary));
        }
        let needs_counts = summary.solved_counts.is_none();
        let mut meta_check = summary.meta.clone();
        if meta_check.problem_count == 0 && summary.problem_count > 0 {
            meta_check.problem_count = summary.problem_count;
        }
        meta_check.ensure_problem_labels();
        let needs_labels = meta_check.problem_labels.is_empty();
        if !needs_counts && !needs_labels {
            return Ok(Some(summary));
        }
        if let Ok(data) = self.load_board_contest_data(contest_id, false) {
            let solved_counts = compute_problem_solved_counts(&data);
            let mut meta = summary.meta.clone();
            if meta.problem_labels.is_empty() && !data.meta.problem_labels.is_empty() {
                meta.problem_labels = data.meta.problem_labels.clone();
            }
            meta.problem_count = meta
                .problem_count
                .max(summary.problem_count)
                .max(data.meta.problem_count)
                .max(solved_counts.len());
            meta.ensure_problem_labels();
            let _ = self.db.upsert_board_contest(&meta);
            let _ = self
                .db
                .set_board_contest_solved_counts(contest_id, &solved_counts);
            summary.problem_count = meta.problem_count;
            summary.meta = meta;
            summary.solved_counts = Some(solved_counts);
        }
        Ok(Some(summary))
    }

    /// Load full `BoardContestData` (`meta + teams + runs`) from cache, or fetch lazily from
    /// native remote sources (`XcpcioBoard`, `ClicsBoard`, `SrkBoard`) if not yet cached.
    pub fn load_board_contest_data(
        &self,
        contest_id: &str,
        force_fetch: bool,
    ) -> Result<Arc<BoardContestData>> {
        let (summary, blob_path) = self
            .db
            .get_board_contest(contest_id)?
            .ok_or_else(|| InfoError::NotFound(format!("board contest not found: {contest_id}")))?;

        if !force_fetch && let Some(ref bp) = blob_path {
            if bp.starts_with("mem://") {
                if let Some(cached) = self.mem_board_cache.get_mem(contest_id) {
                    return Ok(cached);
                }
            } else if let Some(ref cache) = self.board_cache {
                let path = Path::new(bp);
                if let Some(fp) = BoardBlobFingerprint::from_path(path)? {
                    if let Some(cached) = self.mem_board_cache.get_disk(contest_id, &fp) {
                        return Ok(cached);
                    }
                    let data = Arc::new(cache.read(path)?);
                    self.mem_board_cache.record_disk_read();
                    self.mem_board_cache.insert(
                        contest_id.to_string(),
                        bp.clone(),
                        Arc::clone(&data),
                        Some(fp),
                    );
                    return Ok(data);
                }
                self.mem_board_cache.remove(contest_id);
            }
        }

        // Lazy remote fetch for native board sources
        let source = self.db.get_source(&summary.source_id)?.ok_or_else(|| {
            InfoError::NotFound(format!("source not found: {}", summary.source_id))
        })?;

        let data_url = summary.meta.data_url.as_deref().ok_or_else(|| {
            InfoError::NotFound(format!(
                "contest '{contest_id}' is not cached locally and has no remote data_url"
            ))
        })?;

        let contest_key = contest_id
            .split_once("::")
            .map(|(_, k)| k)
            .unwrap_or(contest_id);

        let fetched = match source.kind {
            SourceKind::XcpcioBoard => fetch_xcpcio_contest_remote(
                self.fetcher.as_ref(),
                data_url,
                &source.id,
                contest_key,
            )?,
            SourceKind::ClicsBoard => {
                fetch_clics_contest_remote(self.fetcher.as_ref(), data_url, &source.id)?
            }
            SourceKind::SrkBoard => {
                let opts = FetchOptions {
                    etag: None,
                    last_modified: None,
                    max_bytes: MAX_BOARD_BYTES,
                };
                let body = match self.fetcher.fetch(data_url, &opts)? {
                    FetchOutcome::Ok { body, .. } => body,
                    FetchOutcome::NotModified { .. } => {
                        return Err(InfoError::Http(format!(
                            "unexpected 304 for SRK fetch {data_url}"
                        )));
                    }
                };
                let mut d = parse_srk_bytes(&body, &source.id, Some(contest_key))?;
                d.meta.data_url = Some(data_url.to_string());
                d
            }
            _ => {
                return Err(InfoError::NotFound(format!(
                    "contest '{contest_id}' must be fetched via plugin or re-imported locally"
                )));
            }
        };

        let fetched = Arc::new(fetched);
        self.store_board_contest_arc(Arc::clone(&fetched), now_unix_secs())?;
        Ok(fetched)
    }

    /// Recompute standings for a contest (loading from cache or fetching lazily).
    pub fn compute_board_standings(
        &self,
        contest_id: &str,
        opts: &StandingsOptions<'_>,
    ) -> Result<BoardStandings> {
        let data = self.load_board_contest_data(contest_id, false)?;
        Ok(compute_standings(&data, opts))
    }

    /// Extract a single team's submission timeline for a contest.
    pub fn get_team_timeline(
        &self,
        contest_id: &str,
        team_id: &str,
        cutoff_seconds: Option<u64>,
        apply_freeze: bool,
    ) -> Result<Vec<TeamTimelineEntry>> {
        let data = self.load_board_contest_data(contest_id, false)?;
        Ok(team_timeline(&data, team_id, cutoff_seconds, apply_freeze))
    }

    /// Clear all cached board contest payloads from disk/memory and reset DB cache columns.
    /// Does NOT touch `vp_sessions` or `vp_runs`.
    pub fn clear_board_cache(&self) -> Result<usize> {
        let blob_paths = self.db.clear_board_contest_cache_refs()?;
        let mut removed = 0usize;
        if let Some(ref cache) = self.board_cache {
            removed += cache.clear_all()?;
            for bp in &blob_paths {
                if !bp.starts_with("mem://") {
                    let p = Path::new(bp);
                    if p.exists() && cache.remove_file(p)? {
                        removed += 1;
                    }
                }
            }
            let _ = self.mem_board_cache.clear();
        } else {
            removed += self.mem_board_cache.clear();
        }
        Ok(removed)
    }

    /// Best-effort removal of cached contest blobs (disk files or in-memory entries).
    fn remove_board_blobs(&self, blob_paths: &[String]) {
        self.mem_board_cache.remove_by_blob_paths(blob_paths);
        for bp in blob_paths {
            if bp.starts_with("mem://") {
                continue;
            }
            if let Some(ref cache) = self.board_cache {
                let _ = cache.remove_file(Path::new(bp));
            }
        }
    }

    fn store_board_contest_data(&self, data: &BoardContestData, now: i64) -> Result<()> {
        self.store_board_contest_arc(Arc::new(data.clone()), now)
    }

    fn store_board_contest_arc(&self, data: Arc<BoardContestData>, now: i64) -> Result<()> {
        let solved_counts = compute_problem_solved_counts(&data);
        let mut meta = data.meta.clone();
        if meta.problem_count < solved_counts.len() {
            meta.problem_count = solved_counts.len();
        }
        meta.ensure_problem_labels();
        // Full contest data rarely carries the index's browse placement: keep what the index set.
        if let Some((existing, _)) = self.db.get_board_contest(&meta.id)? {
            if meta.group.is_empty() {
                meta.group = existing.meta.group;
            }
            if meta.short_title.is_none() {
                meta.short_title = existing.meta.short_title;
            }
            if meta.index_order.is_none() {
                meta.index_order = existing.meta.index_order;
            }
        }
        self.db.upsert_board_contest(&meta)?;

        let blob_path = if let Some(ref cache) = self.board_cache {
            let p = cache.write(&meta.id, &data)?;
            let bp = p.to_string_lossy().into_owned();
            if let Ok(Some(fp)) = BoardBlobFingerprint::from_path(&p) {
                self.mem_board_cache
                    .insert(meta.id.clone(), bp.clone(), data, Some(fp));
            } else {
                self.mem_board_cache.remove(&meta.id);
            }
            bp
        } else {
            let bp = format!("mem://{}", sha256_hex(meta.id.as_bytes()));
            self.mem_board_cache
                .insert(meta.id.clone(), bp.clone(), data, None);
            bp
        };

        self.db.set_board_contest_cache(&meta.id, now, &blob_path)?;
        self.db
            .set_board_contest_solved_counts(&meta.id, &solved_counts)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Local VP Lifecycle (Phase 9B)
    // -----------------------------------------------------------------------

    /// Start a new local Virtual Participation (VP) session for an indexed contest.
    pub fn start_vp(
        &self,
        contest_id: &str,
        team_name: &str,
        apply_freeze: bool,
        rule_set: BoardRuleSet,
    ) -> Result<VpSession> {
        let trimmed_team = team_name.trim();
        if trimmed_team.is_empty() {
            return Err(InfoError::Validation(
                "VP team_name must not be empty".to_string(),
            ));
        }

        let (summary, _) = self
            .db
            .get_board_contest(contest_id)?
            .ok_or_else(|| InfoError::NotFound(format!("board contest not found: {contest_id}")))?;

        let now = now_unix_secs();
        let seq = VP_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!(
            "vp-{}",
            short_hash(&format!("{contest_id}:{trimmed_team}:{now}:{seq}"))
        );

        let session = VpSession {
            id,
            contest_id: summary.id,
            contest_title: summary.title,
            team_name: trimmed_team.to_string(),
            started_at: now,
            ended_at: None,
            elapsed_seconds: 0,
            apply_freeze,
            rule_set,
            final_rank: None,
            final_medal: None,
            solved_count: 0,
            penalty_minutes: 0,
        };
        self.db.insert_vp_session(&session)?;
        Ok(session)
    }

    pub fn get_vp_session(&self, session_id: &str) -> Result<Option<VpSession>> {
        self.db.get_vp_session(session_id)
    }

    pub fn list_vp_sessions(
        &self,
        contest_id: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Vec<VpSession>> {
        self.db.list_vp_sessions(contest_id, limit)
    }

    pub fn list_vp_runs(&self, session_id: &str) -> Result<Vec<VpRun>> {
        self.db.list_vp_runs(session_id)
    }

    pub fn update_vp_elapsed(&self, session_id: &str, elapsed_seconds: u64) -> Result<VpSession> {
        self.db.update_vp_elapsed(session_id, elapsed_seconds)
    }

    pub fn update_vp_settings(
        &self,
        session_id: &str,
        apply_freeze: Option<bool>,
        rule_set: Option<BoardRuleSet>,
        team_name: Option<&str>,
    ) -> Result<VpSession> {
        self.db
            .update_vp_settings(session_id, apply_freeze, rule_set, team_name)
    }

    pub fn add_vp_run(
        &self,
        session_id: &str,
        problem_index: usize,
        timestamp_seconds: u64,
        status: BoardRunStatus,
        source: Option<&str>,
        external_run_id: Option<&str>,
    ) -> Result<VpRun> {
        if self.db.get_vp_session(session_id)?.is_none() {
            return Err(InfoError::NotFound(format!(
                "VP session not found: {session_id}"
            )));
        }
        let seq = VP_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let run_id = format!(
            "vprun:{}",
            short_hash(&format!(
                "{session_id}:{problem_index}:{timestamp_seconds}:{}:{seq}",
                now_unix_secs()
            ))
        );
        let run = VpRun {
            id: run_id,
            session_id: session_id.to_string(),
            problem_index,
            timestamp_seconds,
            status,
            source: source.unwrap_or("manual").to_string(),
            external_run_id: external_run_id.map(ToOwned::to_owned),
        };
        self.db.add_vp_run(&run)
    }

    pub fn update_vp_run(
        &self,
        run_id: &str,
        problem_index: Option<usize>,
        timestamp_seconds: Option<u64>,
        status: Option<BoardRunStatus>,
    ) -> Result<VpRun> {
        self.db
            .update_vp_run(run_id, problem_index, timestamp_seconds, status)
    }

    pub fn delete_vp_run(&self, run_id: &str) -> Result<bool> {
        self.db.delete_vp_run(run_id)
    }

    /// Recompute live (or finished) standings for an in-memory VP session + runs using
    /// already-loaded [`BoardContestData`], performing no disk or DB I/O.
    pub fn compute_vp_standings_from_session_with_data(
        session: &VpSession,
        runs: &[VpRun],
        data: &BoardContestData,
        group_filter: Option<&str>,
        team_query: Option<&str>,
        org_query: Option<&str>,
    ) -> BoardStandings {
        let is_finished = session.ended_at.is_some();
        let opts = StandingsOptions {
            cutoff_seconds: if is_finished {
                None
            } else {
                Some(session.elapsed_seconds)
            },
            apply_freeze: !is_finished && session.apply_freeze,
            rule_set: session.rule_set,
            group_filter,
            team_query,
            org_query,
            virtual_team: Some((session.team_name.as_str(), runs)),
        };
        compute_standings(data, &opts)
    }

    /// Recompute live (or finished) standings for an in-memory VP session + runs, decoupled
    /// from `info.db`'s `vp_sessions` / `vp_runs` tables. Contest board data is still loaded
    /// from `info.db` + `board_cache/`.
    pub fn compute_vp_standings_from_session(
        &self,
        session: &VpSession,
        runs: &[VpRun],
        group_filter: Option<&str>,
        team_query: Option<&str>,
        org_query: Option<&str>,
    ) -> Result<BoardStandings> {
        let data = self.load_board_contest_data(&session.contest_id, false)?;
        Ok(Self::compute_vp_standings_from_session_with_data(
            session,
            runs,
            &data,
            group_filter,
            team_query,
            org_query,
        ))
    }

    /// Compute final unfrozen standings and updated finished [`VpSession`] from an in-memory
    /// session + runs and already-loaded [`BoardContestData`], performing no disk or DB I/O.
    pub fn compute_vp_finish_from_session_with_data(
        session: &VpSession,
        runs: &[VpRun],
        elapsed_seconds: Option<u64>,
        data: &BoardContestData,
    ) -> VpFinishSummary {
        let final_elapsed =
            elapsed_seconds.unwrap_or(session.elapsed_seconds.max(data.meta.duration_seconds));
        let opts = StandingsOptions {
            cutoff_seconds: None,
            apply_freeze: false,
            rule_set: session.rule_set,
            group_filter: None,
            team_query: None,
            org_query: None,
            virtual_team: Some((session.team_name.as_str(), runs)),
        };
        let standings = compute_standings(data, &opts);

        let (final_rank, final_medal, solved_count, penalty_minutes) = standings
            .virtual_row
            .as_ref()
            .map(|vr| {
                (
                    vr.official_rank.or(vr.rank),
                    vr.medal,
                    vr.solved,
                    vr.penalty_minutes,
                )
            })
            .unwrap_or((None, None, 0, 0));

        let mut updated = session.clone();
        updated.ended_at = Some(now_unix_secs());
        updated.elapsed_seconds = final_elapsed;
        updated.apply_freeze = false;
        updated.final_rank = final_rank;
        updated.final_medal = final_medal;
        updated.solved_count = solved_count;
        updated.penalty_minutes = penalty_minutes;

        let upsolve_recommendations = standings.upsolve_recommendations.clone();
        VpFinishSummary {
            session: updated,
            standings,
            upsolve_recommendations,
        }
    }

    /// Compute final unfrozen standings and updated finished [`VpSession`] from an in-memory
    /// session + runs without mutating `info.db`.
    pub fn compute_vp_finish_from_session(
        &self,
        session: &VpSession,
        runs: &[VpRun],
        elapsed_seconds: Option<u64>,
    ) -> Result<VpFinishSummary> {
        let data = self.load_board_contest_data(&session.contest_id, false)?;
        Ok(Self::compute_vp_finish_from_session_with_data(
            session,
            runs,
            elapsed_seconds,
            &data,
        ))
    }

    /// Recompute live (or finished) standings for a VP session stored in `info.db`.
    pub fn compute_vp_standings(
        &self,
        session_id: &str,
        group_filter: Option<&str>,
        team_query: Option<&str>,
        org_query: Option<&str>,
    ) -> Result<BoardStandings> {
        let session = self
            .db
            .get_vp_session(session_id)?
            .ok_or_else(|| InfoError::NotFound(format!("VP session not found: {session_id}")))?;
        let runs = self.db.list_vp_runs(session_id)?;
        self.compute_vp_standings_from_session(&session, &runs, group_filter, team_query, org_query)
    }

    /// Finish a VP session stored in `info.db` using already-loaded [`BoardContestData`].
    pub fn finish_vp_with_data(
        &self,
        session_id: &str,
        elapsed_seconds: Option<u64>,
        data: &BoardContestData,
    ) -> Result<VpFinishSummary> {
        let session = self
            .db
            .get_vp_session(session_id)?
            .ok_or_else(|| InfoError::NotFound(format!("VP session not found: {session_id}")))?;
        let runs = self.db.list_vp_runs(session_id)?;
        let mut summary =
            Self::compute_vp_finish_from_session_with_data(&session, &runs, elapsed_seconds, data);
        let ended_at = summary.session.ended_at.unwrap_or_else(now_unix_secs);
        summary.session = self.db.finish_vp_session(
            session_id,
            ended_at,
            summary.session.elapsed_seconds,
            summary.session.final_rank,
            summary.session.final_medal,
            summary.session.solved_count,
            summary.session.penalty_minutes,
        )?;
        Ok(summary)
    }

    /// Finish a VP session: unfreeze standings, lock final rank/medal/solved/penalty,
    /// and return upsolve recommendations sorted by real contest solve rate descending.
    pub fn finish_vp(
        &self,
        session_id: &str,
        elapsed_seconds: Option<u64>,
    ) -> Result<VpFinishSummary> {
        let session = self
            .db
            .get_vp_session(session_id)?
            .ok_or_else(|| InfoError::NotFound(format!("VP session not found: {session_id}")))?;
        let data = self.load_board_contest_data(&session.contest_id, false)?;
        self.finish_vp_with_data(session_id, elapsed_seconds, &data)
    }

    pub fn delete_vp_session(&self, session_id: &str) -> Result<bool> {
        self.db.delete_vp_session(session_id)
    }
}

enum FetchedPayload {
    NotModified {
        etag: Option<String>,
        last_modified: Option<String>,
    },
    Body {
        body: Vec<u8>,
        body_hash: String,
        content_type: Option<String>,
        etag: Option<String>,
        last_modified: Option<String>,
        final_url: Option<String>,
        hint_ext: Option<String>,
    },
}

fn fetch_source_payload(source: &InfoSource, fetcher: &dyn Fetcher) -> Result<FetchedPayload> {
    let loc = source.url.as_deref().ok_or_else(|| {
        InfoError::InvalidSource(format!("source '{}' has no URL/path", source.id))
    })?;

    // Local file support for nav_url (§5.1 B)
    if source.kind == SourceKind::NavUrl && !is_http_like(loc) {
        let path = Path::new(loc);
        let meta = std::fs::metadata(path)?;
        if meta.len() as usize > MAX_NAV_BYTES {
            return Err(InfoError::PayloadTooLarge {
                limit: MAX_NAV_BYTES,
                actual: meta.len() as usize,
            });
        }
        let body = std::fs::read(path)?;
        let body_hash = sha256_hex(&body);
        let hint_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(ToOwned::to_owned);
        return Ok(FetchedPayload::Body {
            body,
            body_hash,
            content_type: None,
            etag: None,
            last_modified: None,
            final_url: None,
            hint_ext,
        });
    }

    let max_bytes = match source.kind {
        SourceKind::FeedUrl => MAX_FEED_BYTES,
        SourceKind::NavUrl => MAX_NAV_BYTES,
        SourceKind::DeclarativeFeed => MAX_DECLARATIVE_RESPONSE_BYTES,
        SourceKind::XcpcioBoard | SourceKind::ClicsBoard | SourceKind::SrkBoard => MAX_BOARD_BYTES,
        SourceKind::LocalBoard => {
            return Err(InfoError::InvalidSource(
                "local board sources cannot be fetched via HttpFetcher".to_string(),
            ));
        }
        SourceKind::PluginFeed | SourceKind::PluginNav | SourceKind::PluginBoard => {
            return Err(InfoError::InvalidSource(
                "plugin sources cannot be fetched directly by HttpFetcher".to_string(),
            ));
        }
    };

    let fetch_url = if source.kind == SourceKind::ClicsBoard {
        let trimmed = loc.trim_end_matches('/');
        if trimmed.ends_with("/contests") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/contests")
        }
    } else {
        loc.to_string()
    };

    let opts = FetchOptions {
        etag: source.etag.clone(),
        last_modified: source.last_modified.clone(),
        max_bytes,
    };

    match fetcher.fetch(&fetch_url, &opts)? {
        FetchOutcome::NotModified {
            etag,
            last_modified,
        } => Ok(FetchedPayload::NotModified {
            etag,
            last_modified,
        }),
        FetchOutcome::Ok {
            body,
            body_hash,
            content_type,
            etag,
            last_modified,
            final_url,
        } => {
            let hint_ext = Url::parse(&final_url).ok().and_then(|u| {
                u.path()
                    .rsplit('.')
                    .next()
                    .filter(|ext| ext.len() <= 8)
                    .map(ToOwned::to_owned)
            });
            Ok(FetchedPayload::Body {
                body,
                body_hash,
                content_type,
                etag,
                last_modified,
                final_url: Some(final_url),
                hint_ext,
            })
        }
    }
}

fn is_http_like(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// Placeholder name for a source added without an explicit name: the URL host, or the file stem
/// of a local manifest path. Replaced by the feed's / manifest's own title after the first sync.
fn default_source_name(url_or_path: &str) -> String {
    if is_http_like(url_or_path)
        && let Ok(parsed) = Url::parse(url_or_path)
        && let Some(host) = parsed.host_str()
    {
        return host.to_string();
    }
    Path::new(url_or_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(url_or_path)
        .to_string()
}

/// Resolves a manifest entry's `icon` against the manifest location: remote manifests yield an
/// absolute `https://` image URL; local manifests embed the file next to them as a `data:` URI.
fn resolve_manifest_icon(manifest_loc: Option<&str>, icon: &str) -> Option<String> {
    let icon = icon.trim();
    if icon.is_empty() {
        return None;
    }
    if icon.starts_with("https://") {
        return Some(icon.to_owned());
    }
    let loc = manifest_loc?;
    if is_http_like(loc) {
        let joined = Url::parse(loc).ok()?.join(icon).ok()?;
        return (joined.scheme() == "https"
            || crate::security::validate_source_url(joined.as_str()).is_ok())
        .then(|| joined.to_string());
    }
    let dir = Path::new(loc).parent()?;
    crate::favicon::load_bundled_icon(dir, icon)
        .ok()
        .map(|d| d.to_data_uri())
}
