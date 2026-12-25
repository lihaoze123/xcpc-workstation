use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use url::Url;

use crate::board_model::{
    BoardContestMeta, BoardContestQuery, BoardContestSummary, BoardMedal, BoardRuleSet,
    BoardRunStatus, VpRun, VpSession,
};
use crate::date::now_unix_secs;
use crate::error::{InfoError, Result};
use crate::model::{
    CustomNavEntry, CustomNavInput, CustomNavPatch, FeedItemInput, FeedQuery, InfoItem,
    InfoItemSummary, InfoSource, LocalizedText, MAX_NAV_COPY_VALUE_CHARS, MAX_NAV_DETAIL_CHARS,
    NavCategoryGroup, NavColumnLabels, NavEntry, NavLayout, NavListResult, NavPayloadInput,
    NavQuery, SourceFilter, SourceKind,
};
use crate::sanitize::{build_summary, sanitize_content};
use crate::security::{compute_stable_item_key, short_hash, validate_external_url};
use crate::wiki_model::{
    SkillWikiLink, WikiDocRegistryEntry, WikiDocStatus, WikiRedirect, WikiRedirectSource,
};

pub const DB_FILENAME: &str = "info.db";
pub const SCHEMA_VERSION: i32 = 12;

const MIGRATION_V7_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS wiki_doc_registry (
    doc_uid             TEXT PRIMARY KEY,
    pack_id             TEXT NOT NULL,
    current_rel_path    TEXT NOT NULL,
    title_norm          TEXT NOT NULL,
    first_h1            TEXT NOT NULL DEFAULT '',
    content_fingerprint TEXT NOT NULL,
    status              TEXT NOT NULL DEFAULT 'active'
);
CREATE INDEX IF NOT EXISTS idx_wiki_doc_reg_pack_path ON wiki_doc_registry(pack_id, current_rel_path);
CREATE INDEX IF NOT EXISTS idx_wiki_doc_reg_fp ON wiki_doc_registry(pack_id, title_norm, content_fingerprint);

CREATE TABLE IF NOT EXISTS pack_redirects (
    pack_id       TEXT NOT NULL,
    old_rel_path  TEXT NOT NULL,
    new_rel_path  TEXT NOT NULL,
    source        TEXT NOT NULL,
    PRIMARY KEY (pack_id, old_rel_path)
);

CREATE TABLE IF NOT EXISTS skill_wiki_links (
    skill_node_id   TEXT NOT NULL,
    pack_id         TEXT NOT NULL,
    target_doc_uid  TEXT NOT NULL REFERENCES wiki_doc_registry(doc_uid) ON DELETE CASCADE,
    fallback_path   TEXT,
    anchor_hint     TEXT,
    link_kind       TEXT NOT NULL DEFAULT 'primary',
    origin          TEXT NOT NULL DEFAULT 'builtin',
    PRIMARY KEY (skill_node_id, target_doc_uid)
);
CREATE INDEX IF NOT EXISTS idx_skill_wiki_links_doc ON skill_wiki_links(target_doc_uid);

"#;

/// Board browse paths come from the source (`meta_json.group`), not a keyword-inferred column.
const MIGRATION_V8_SQL: &str = "ALTER TABLE board_contests DROP COLUMN category;";

/// Clear legacy fallback timestamps where undated items copied `fetched_at` into `published_at`.
const MIGRATION_V9_SQL: &str =
    "UPDATE info_items SET published_at = NULL WHERE published_at = fetched_at;";

/// Phase 10: OJ bindings moved to the workspace (`training/bindings.json`); VP results go to
/// training automatically, so the per-session sync marker is gone too.
const MIGRATION_V10_DROPPED_VP_COLUMNS: [&str; 2] = ["oj_bindings_json", "synced_workspace"];

/// Phase 10 §4.5: notes moved to the workspace (`notes/`); wiki and VP notes are dropped as they
/// are, without conversion.
const MIGRATION_V11_SQL: &str = "DROP TABLE IF EXISTS wiki_notes;";
const MIGRATION_V11_DROPPED_VP_COLUMNS: [&str; 1] = ["notes_md"];

/// Persist per-problem on-site solve counts alongside cached board metadata so practice views
/// do not need to decompress `.json.gz` board archives on steady-state loads.
const MIGRATION_V12_SQL: &str = "ALTER TABLE board_contests ADD COLUMN solved_counts_json TEXT;";

const MIGRATION_V5_SQL: &str = "ALTER TABLE info_sources ADD COLUMN filter_json TEXT;";

const MIGRATION_V6_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS board_contests (
    id                TEXT PRIMARY KEY,
    source_id         TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
    title             TEXT NOT NULL,
    year              INTEGER,
    category          TEXT,
    start_time        INTEGER,
    duration_seconds  INTEGER NOT NULL DEFAULT 18000,
    frozen_seconds    INTEGER NOT NULL DEFAULT 3600,
    problem_count     INTEGER NOT NULL DEFAULT 0,
    meta_json         TEXT NOT NULL,
    data_cached_at    INTEGER,
    data_blob_path    TEXT
);
CREATE INDEX IF NOT EXISTS idx_board_contests_source ON board_contests(source_id, year DESC);

CREATE TABLE IF NOT EXISTS vp_sessions (
    id                TEXT PRIMARY KEY,
    contest_id        TEXT NOT NULL,
    contest_title     TEXT NOT NULL,
    team_name         TEXT NOT NULL,
    started_at        INTEGER NOT NULL,
    ended_at          INTEGER,
    elapsed_seconds   INTEGER NOT NULL DEFAULT 0,
    apply_freeze      INTEGER NOT NULL DEFAULT 1,
    rule_set          TEXT NOT NULL DEFAULT 'original',
    oj_bindings_json  TEXT NOT NULL DEFAULT '[]',
    final_rank        INTEGER,
    final_medal       TEXT,
    solved_count      INTEGER NOT NULL DEFAULT 0,
    penalty_minutes   INTEGER NOT NULL DEFAULT 0,
    notes_md          TEXT NOT NULL DEFAULT '',
    synced_workspace  TEXT
);
CREATE INDEX IF NOT EXISTS idx_vp_sessions_started ON vp_sessions(started_at DESC);

CREATE TABLE IF NOT EXISTS vp_runs (
    id                TEXT PRIMARY KEY,
    session_id        TEXT NOT NULL REFERENCES vp_sessions(id) ON DELETE CASCADE,
    problem_index     INTEGER NOT NULL,
    timestamp_seconds INTEGER NOT NULL,
    status            TEXT NOT NULL,
    source            TEXT NOT NULL,
    external_run_id   TEXT
);
CREATE INDEX IF NOT EXISTS idx_vp_runs_session ON vp_runs(session_id, timestamp_seconds);
"#;

const MIGRATION_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS info_sources (
    id                   TEXT PRIMARY KEY,
    kind                 TEXT NOT NULL,
    name                 TEXT NOT NULL,
    url                  TEXT,
    plugin_id            TEXT,
    enabled              INTEGER NOT NULL DEFAULT 1,
    ttl_seconds          INTEGER NOT NULL DEFAULT 1800,
    etag                 TEXT,
    last_modified        TEXT,
    body_hash            TEXT,
    last_synced_at       INTEGER,
    last_error           TEXT,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    next_retry_at        INTEGER,
    config_json          TEXT,
    created_at           INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS info_items (
    id              TEXT PRIMARY KEY,
    source_id       TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
    external_id     TEXT NOT NULL,
    title           TEXT NOT NULL,
    url             TEXT NOT NULL,
    author          TEXT,
    published_at    INTEGER,
    fetched_at      INTEGER NOT NULL,
    summary_md      TEXT NOT NULL DEFAULT '',
    content_md      TEXT NOT NULL DEFAULT '',
    tags_json       TEXT NOT NULL DEFAULT '[]',
    is_read         INTEGER NOT NULL DEFAULT 0,
    is_starred      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_info_items_feed ON info_items(source_id, published_at DESC);
CREATE INDEX IF NOT EXISTS idx_info_items_state ON info_items(is_read, is_starred, published_at DESC);

CREATE VIRTUAL TABLE IF NOT EXISTS info_items_fts USING fts5(
    title, summary_md, content_md, tags_json,
    content='info_items', content_rowid='rowid'
);

CREATE TRIGGER IF NOT EXISTS info_items_ai AFTER INSERT ON info_items BEGIN
    INSERT INTO info_items_fts(rowid, title, summary_md, content_md, tags_json)
    VALUES (new.rowid, new.title, new.summary_md, new.content_md, new.tags_json);
END;

CREATE TRIGGER IF NOT EXISTS info_items_ad AFTER DELETE ON info_items BEGIN
    INSERT INTO info_items_fts(info_items_fts, rowid, title, summary_md, content_md, tags_json)
    VALUES ('delete', old.rowid, old.title, old.summary_md, old.content_md, old.tags_json);
END;

CREATE TRIGGER IF NOT EXISTS info_items_au AFTER UPDATE ON info_items BEGIN
    INSERT INTO info_items_fts(info_items_fts, rowid, title, summary_md, content_md, tags_json)
    VALUES ('delete', old.rowid, old.title, old.summary_md, old.content_md, old.tags_json);
    INSERT INTO info_items_fts(rowid, title, summary_md, content_md, tags_json)
    VALUES (new.rowid, new.title, new.summary_md, new.content_md, new.tags_json);
END;

CREATE TABLE IF NOT EXISTS info_nav_entries (
    id              TEXT PRIMARY KEY,
    source_id       TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
    category        TEXT NOT NULL,
    category_label  TEXT NOT NULL,
    title           TEXT NOT NULL,
    url             TEXT NOT NULL,
    description     TEXT NOT NULL DEFAULT '',
    tags_json       TEXT NOT NULL DEFAULT '[]',
    sort_order      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_info_nav_cat ON info_nav_entries(category, sort_order);

CREATE TABLE IF NOT EXISTS info_nav_pins (
    entry_id        TEXT PRIMARY KEY,
    pinned_at       INTEGER NOT NULL,
    sort_order      INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS info_custom_nav (
    id              TEXT PRIMARY KEY,
    category        TEXT NOT NULL DEFAULT 'custom',
    title           TEXT NOT NULL,
    url             TEXT NOT NULL,
    description     TEXT NOT NULL DEFAULT '',
    tags_json       TEXT NOT NULL DEFAULT '[]',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
"#;

const MIGRATION_V3_SQL: &str = "ALTER TABLE info_nav_entries ADD COLUMN icon TEXT;";

/// Trigram full-text index: the default `unicode61` tokenizer keeps a run of Chinese characters
/// as one token, so searching a word inside a title never matched. The `info_items` triggers keep
/// pointing at the table by name and survive the rebuild.
const MIGRATION_V4_SQL: &str = r#"
DROP TABLE IF EXISTS info_items_fts;
CREATE VIRTUAL TABLE info_items_fts USING fts5(
    title, summary_md, content_md, tags_json,
    content='info_items', content_rowid='rowid', tokenize='trigram'
);
INSERT INTO info_items_fts(info_items_fts) VALUES ('rebuild');
"#;

const MIGRATION_V2_SQL: &str = r#"
CREATE TABLE info_nav_entries_v2 (
    id                           TEXT PRIMARY KEY,
    source_id                    TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
    category                     TEXT NOT NULL,
    category_label               TEXT NOT NULL,
    category_layout              TEXT NOT NULL DEFAULT 'grid',
    category_column_labels_json  TEXT,
    title                        TEXT NOT NULL,
    url                          TEXT,
    description                  TEXT NOT NULL DEFAULT '',
    tags_json                    TEXT NOT NULL DEFAULT '[]',
    sort_order                   INTEGER NOT NULL DEFAULT 0,
    copy_value                   TEXT,
    copy_label                   TEXT,
    meta                         TEXT,
    note                         TEXT,
    detail                       TEXT
);

INSERT INTO info_nav_entries_v2 (
    id, source_id, category, category_label, title, url, description, tags_json, sort_order
)
SELECT id, source_id, category, category_label, title, url, description, tags_json, sort_order
FROM info_nav_entries;

DROP TABLE info_nav_entries;
ALTER TABLE info_nav_entries_v2 RENAME TO info_nav_entries;
CREATE INDEX IF NOT EXISTS idx_info_nav_cat ON info_nav_entries(category, sort_order);

CREATE TABLE info_custom_nav_v2 (
    id              TEXT PRIMARY KEY,
    category        TEXT NOT NULL DEFAULT 'custom',
    title           TEXT NOT NULL,
    url             TEXT,
    description     TEXT NOT NULL DEFAULT '',
    tags_json       TEXT NOT NULL DEFAULT '[]',
    copy_value      TEXT,
    copy_label      TEXT,
    meta            TEXT,
    note            TEXT,
    detail          TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

INSERT INTO info_custom_nav_v2 (
    id, category, title, url, description, tags_json, created_at, updated_at
)
SELECT id, category, title, url, description, tags_json, created_at, updated_at
FROM info_custom_nav;

DROP TABLE info_custom_nav;
ALTER TABLE info_custom_nav_v2 RENAME TO info_custom_nav;
"#;

/// SQLite persistence layer for `<dataDir>/info.db`.
pub struct InfoDb {
    conn: Connection,
}

impl InfoDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let mut db = Self { conn };
        db.init()?;
        Ok(db)
    }

    /// Opens an existing `info.db` in SQLite read-only mode without creating directories or files.
    /// Returns `Ok(None)` when `path` does not exist.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Option<Self>> {
        let path = path.as_ref();
        if !path.is_file() {
            return Ok(None);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        Ok(Some(Self { conn }))
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let mut db = Self { conn };
        db.init()?;
        Ok(db)
    }

    fn run_migration_step<F>(
        &mut self,
        version: &mut i32,
        target_version: i32,
        migrate: F,
    ) -> Result<()>
    where
        F: FnOnce(&Transaction<'_>) -> Result<()>,
    {
        if *version >= target_version {
            return Ok(());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if current < target_version {
            migrate(&tx)?;
            tx.pragma_update(None, "user_version", target_version)?;
            tx.commit()?;
            *version = target_version;
        } else {
            drop(tx);
            *version = current;
        }
        Ok(())
    }

    fn init(&mut self) -> Result<()> {
        self.conn.busy_timeout(Duration::from_millis(5000))?;
        crate::wiki_db::enable_wal_mode(&self.conn, Duration::from_millis(5000))?;
        self.conn.execute_batch("PRAGMA foreign_keys = ON;")?;

        let mut version: i32 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;

        self.run_migration_step(&mut version, 1, |tx| {
            tx.execute_batch(MIGRATION_V1_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 2, |tx| {
            tx.execute_batch(MIGRATION_V2_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 3, |tx| {
            tx.execute_batch(MIGRATION_V3_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 4, |tx| {
            tx.execute_batch(MIGRATION_V4_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 5, |tx| {
            tx.execute_batch(MIGRATION_V5_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 6, |tx| {
            tx.execute_batch(MIGRATION_V6_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 7, |tx| {
            tx.execute_batch(MIGRATION_V7_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 8, |tx| {
            tx.execute_batch(MIGRATION_V8_SQL)?;
            Ok(())
        })?;
        self.run_migration_step(&mut version, 9, |tx| {
            let has_info_items: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'info_items')",
                [],
                |row| row.get(0),
            )?;
            if has_info_items {
                tx.execute_batch(MIGRATION_V9_SQL)?;
            }
            Ok(())
        })?;
        self.run_migration_step(&mut version, 10, |tx| {
            let existing: Vec<String> = tx
                .prepare("SELECT name FROM pragma_table_info('vp_sessions')")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for column in MIGRATION_V10_DROPPED_VP_COLUMNS {
                if existing.iter().any(|c| c == column) {
                    tx.execute_batch(&format!("ALTER TABLE vp_sessions DROP COLUMN {column};"))?;
                }
            }
            Ok(())
        })?;
        self.run_migration_step(&mut version, 11, |tx| {
            tx.execute_batch(MIGRATION_V11_SQL)?;
            let existing: Vec<String> = tx
                .prepare("SELECT name FROM pragma_table_info('vp_sessions')")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for column in MIGRATION_V11_DROPPED_VP_COLUMNS {
                if existing.iter().any(|c| c == column) {
                    tx.execute_batch(&format!("ALTER TABLE vp_sessions DROP COLUMN {column};"))?;
                }
            }
            Ok(())
        })?;
        self.run_migration_step(&mut version, 12, |tx| {
            let existing: Vec<String> = tx
                .prepare("SELECT name FROM pragma_table_info('board_contests')")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            if !existing.iter().any(|c| c == "solved_counts_json") {
                tx.execute_batch(MIGRATION_V12_SQL)?;
            }
            Ok(())
        })?;

        Ok(())
    }

    pub fn schema_version(&self) -> Result<i32> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    // -----------------------------------------------------------------------
    // Sources CRUD & sync metadata
    // -----------------------------------------------------------------------

    pub fn upsert_source(&self, source: &InfoSource) -> Result<()> {
        let normalized_filter = source.filter.normalized();
        let filter_json = if normalized_filter.is_empty() {
            None
        } else {
            Some(serde_json::to_string(&normalized_filter)?)
        };
        self.conn.execute(
            r#"
            INSERT INTO info_sources (
                id, kind, name, url, plugin_id, enabled, ttl_seconds,
                etag, last_modified, body_hash, last_synced_at, last_error,
                consecutive_failures, next_retry_at, config_json, filter_json, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
            ON CONFLICT(id) DO UPDATE SET
                kind = excluded.kind,
                name = excluded.name,
                url = excluded.url,
                plugin_id = excluded.plugin_id,
                enabled = excluded.enabled,
                ttl_seconds = excluded.ttl_seconds,
                config_json = excluded.config_json
            "#,
            params![
                source.id,
                source.kind.as_str(),
                source.name.to_storage_string(),
                source.url,
                source.plugin_id,
                i32::from(source.enabled),
                source.ttl_seconds,
                source.etag,
                source.last_modified,
                source.body_hash,
                source.last_synced_at,
                source.last_error,
                source.consecutive_failures,
                source.next_retry_at,
                source.config_json,
                filter_json,
                source.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_source(&self, id: &str) -> Result<Option<InfoSource>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT id, kind, name, url, plugin_id, enabled, ttl_seconds,
                       etag, last_modified, body_hash, last_synced_at, last_error,
                       consecutive_failures, next_retry_at, config_json, filter_json, created_at
                FROM info_sources WHERE id = ?1
                "#,
                params![id],
                row_to_source,
            )
            .optional()?;
        row.transpose()
    }

    pub fn list_sources(
        &self,
        kind: Option<SourceKind>,
        enabled_only: bool,
    ) -> Result<Vec<InfoSource>> {
        let mut sql = String::from(
            r#"
            SELECT id, kind, name, url, plugin_id, enabled, ttl_seconds,
                   etag, last_modified, body_hash, last_synced_at, last_error,
                   consecutive_failures, next_retry_at, config_json, filter_json, created_at
            FROM info_sources WHERE 1=1
            "#,
        );
        let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(k) = kind {
            sql.push_str(" AND kind = ?");
            params_vec.push(rusqlite::types::Value::Text(k.as_str().to_string()));
        }
        if enabled_only {
            sql.push_str(" AND enabled = 1");
        }
        sql.push_str(" ORDER BY created_at ASC, id ASC");

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params_vec), row_to_source)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r??);
        }
        Ok(out)
    }

    /// Replace a source's display name (plain or bilingual storage string).
    pub fn rename_source(&self, id: &str, name: &LocalizedText) -> Result<()> {
        self.conn.execute(
            "UPDATE info_sources SET name = ?1 WHERE id = ?2",
            params![name.to_storage_string(), id],
        )?;
        Ok(())
    }

    pub fn update_source(
        &self,
        id: &str,
        name: Option<&str>,
        ttl_seconds: Option<i64>,
        enabled: Option<bool>,
    ) -> Result<InfoSource> {
        let mut src = self
            .get_source(id)?
            .ok_or_else(|| InfoError::NotFound(format!("source not found: {id}")))?;
        if let Some(n) = name {
            src.name = LocalizedText::Plain(n.trim().to_string());
        }
        if let Some(ttl) = ttl_seconds {
            src.ttl_seconds = ttl.max(60);
        }
        if let Some(en) = enabled {
            src.enabled = en;
        }
        self.conn.execute(
            "UPDATE info_sources SET name = ?1, ttl_seconds = ?2, enabled = ?3 WHERE id = ?4",
            params![
                src.name.to_storage_string(),
                src.ttl_seconds,
                i32::from(src.enabled),
                id
            ],
        )?;
        Ok(src)
    }

    pub fn set_source_filter(&self, id: &str, filter: &SourceFilter) -> Result<InfoSource> {
        let mut src = self
            .get_source(id)?
            .ok_or_else(|| InfoError::NotFound(format!("source not found: {id}")))?;
        let normalized = filter.normalized();
        let filter_json = if normalized.is_empty() {
            None
        } else {
            Some(serde_json::to_string(&normalized)?)
        };
        self.conn.execute(
            "UPDATE info_sources SET filter_json = ?1 WHERE id = ?2",
            params![filter_json, id],
        )?;
        src.filter = normalized;
        Ok(src)
    }

    pub fn remove_source(&self, id: &str) -> Result<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM info_sources WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn record_sync_success(
        &self,
        source_id: &str,
        now: i64,
        etag: Option<&str>,
        last_modified: Option<&str>,
        body_hash: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            r#"
            UPDATE info_sources
            SET last_synced_at = ?1,
                etag = COALESCE(?2, etag),
                last_modified = COALESCE(?3, last_modified),
                body_hash = COALESCE(?4, body_hash),
                last_error = NULL,
                consecutive_failures = 0,
                next_retry_at = NULL
            WHERE id = ?5
            "#,
            params![now, etag, last_modified, body_hash, source_id],
        )?;
        Ok(())
    }

    pub fn record_sync_failure(
        &self,
        source_id: &str,
        now: i64,
        error: &str,
    ) -> Result<(i64, i64)> {
        let prev_failures: i64 = self
            .conn
            .query_row(
                "SELECT consecutive_failures FROM info_sources WHERE id = ?1",
                params![source_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let failures = prev_failures.saturating_add(1);
        let backoff_secs = compute_backoff_seconds(failures);
        let next_retry_at = now.saturating_add(backoff_secs);

        self.conn.execute(
            r#"
            UPDATE info_sources
            SET last_error = ?1,
                consecutive_failures = ?2,
                next_retry_at = ?3
            WHERE id = ?4
            "#,
            params![error, failures, next_retry_at, source_id],
        )?;
        Ok((failures, next_retry_at))
    }

    // -----------------------------------------------------------------------
    // Dynamic Feed Items (Upsert, Retention, Query, Read/Star)
    // -----------------------------------------------------------------------

    /// Upsert sanitized feed items for `source_id`, preserving existing `is_read` and `is_starred`
    /// flags, and prune unstarred items beyond `retention_limit` (starred items are never pruned).
    pub fn upsert_feed_items(
        &mut self,
        source_id: &str,
        items: &[FeedItemInput],
        fetched_at: i64,
        retention_limit: usize,
        channel_base_url: Option<&Url>,
    ) -> Result<(usize, usize)> {
        let tx = self.conn.transaction()?;
        let mut upserted = 0usize;

        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO info_items (
                    id, source_id, external_id, title, url, author,
                    published_at, fetched_at, summary_md, content_md, tags_json,
                    is_read, is_starred
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, 0)
                ON CONFLICT(id) DO UPDATE SET
                    external_id = excluded.external_id,
                    title = excluded.title,
                    url = excluded.url,
                    author = excluded.author,
                    published_at = COALESCE(excluded.published_at, info_items.published_at),
                    summary_md = excluded.summary_md,
                    content_md = excluded.content_md,
                    tags_json = excluded.tags_json
                "#,
            )?;

            for item in items {
                let valid_url = match validate_external_url(&item.url) {
                    Ok(u) => u,
                    Err(_) => continue,
                };
                let item_base = Some(&valid_url).or(channel_base_url);

                let content_md = item
                    .content
                    .as_deref()
                    .map(|c| sanitize_content(c, item.content_format, item_base))
                    .unwrap_or_default();
                let summary_md = build_summary(item.summary.as_deref(), &content_md, item_base);

                let stable_key = compute_stable_item_key(
                    item.id.as_deref(),
                    valid_url.as_str(),
                    &item.title,
                    item.published_at,
                    &summary_md,
                );
                let id = format!("{source_id}::{stable_key}");
                let published_at = item.published_at;
                let tags_json = serde_json::to_string(&item.tags)?;

                stmt.execute(params![
                    id,
                    source_id,
                    stable_key,
                    item.title.trim(),
                    valid_url.as_str(),
                    item.author
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                    published_at,
                    fetched_at,
                    summary_md,
                    content_md,
                    tags_json,
                ])?;
                upserted += 1;
            }
        }

        // Prune unstarred items beyond retention_limit; starred items are NEVER pruned (§4.3).
        let pruned = tx.execute(
            r#"
            DELETE FROM info_items
            WHERE id IN (
                SELECT id FROM info_items
                WHERE source_id = ?1 AND is_starred = 0
                ORDER BY COALESCE(published_at, fetched_at) DESC, rowid DESC
                LIMIT -1 OFFSET ?2
            )
            "#,
            params![source_id, retention_limit as i64],
        )?;

        tx.commit()?;
        Ok((upserted, pruned))
    }

    pub fn list_items(&self, query: &FeedQuery) -> Result<Vec<InfoItemSummary>> {
        let limit = query.limit.unwrap_or(50).clamp(1, 200);
        let offset = query.offset.unwrap_or(0);

        let raw_query = query.query.as_deref().unwrap_or("");
        let fts_query = Some(build_fts5_query(raw_query)).filter(|q| !q.is_empty());
        // Trigram matching needs at least three characters; shorter terms (most Chinese words)
        // fall back to substring matching.
        let short_terms: Vec<String> = raw_query
            .split_whitespace()
            .filter(|t| t.chars().count() < 3)
            .map(|t| {
                format!(
                    "%{}%",
                    t.replace('\\', "\\\\")
                        .replace('%', "\\%")
                        .replace('_', "\\_")
                )
            })
            .collect();

        let mut sql = String::from(
            r#"
            SELECT i.id, i.source_id, s.name, i.external_id, i.title, i.url,
                   i.author, i.published_at, i.fetched_at, i.summary_md,
                   i.tags_json, i.is_read, i.is_starred, s.filter_json
            FROM info_items i
            LEFT JOIN info_sources s ON s.id = i.source_id
            "#,
        );
        let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(ref fts) = fts_query {
            sql.push_str(
                " INNER JOIN info_items_fts f ON f.rowid = i.rowid WHERE info_items_fts MATCH ?",
            );
            params_vec.push(rusqlite::types::Value::Text(fts.clone()));
        } else {
            sql.push_str(" WHERE 1=1");
        }
        for term in &short_terms {
            sql.push_str(
                " AND (i.title LIKE ? ESCAPE '\\' OR i.summary_md LIKE ? ESCAPE '\\' OR i.content_md LIKE ? ESCAPE '\\')",
            );
            for _ in 0..3 {
                params_vec.push(rusqlite::types::Value::Text(term.clone()));
            }
        }

        if let Some(ref src_id) = query.source_id {
            sql.push_str(" AND i.source_id = ?");
            params_vec.push(rusqlite::types::Value::Text(src_id.clone()));
        }
        if query.unread_only {
            sql.push_str(" AND i.is_read = 0");
        }
        if query.starred_only {
            sql.push_str(" AND i.is_starred = 1");
        }

        sql.push_str(" ORDER BY COALESCE(i.published_at, i.fetched_at) DESC, i.rowid DESC");

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params_vec), |row| {
            let tags_raw: String = row.get(10)?;
            let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
            let filter_raw: Option<String> = row.get(13)?;
            let filter: SourceFilter = filter_raw
                .as_deref()
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or_default();
            Ok((
                InfoItemSummary {
                    id: row.get(0)?,
                    source_id: row.get(1)?,
                    source_name: row
                        .get::<_, Option<String>>(2)?
                        .map(|n| LocalizedText::from_storage_string(&n)),
                    external_id: row.get(3)?,
                    title: row.get(4)?,
                    url: row.get(5)?,
                    author: row.get(6)?,
                    published_at: row.get(7)?,
                    fetched_at: row.get(8)?,
                    summary_md: row.get(9)?,
                    tags,
                    is_read: row.get::<_, i64>(11)? != 0,
                    is_starred: row.get::<_, i64>(12)? != 0,
                },
                filter,
            ))
        })?;

        let mut out = Vec::with_capacity(limit);
        let mut skipped = 0usize;
        for r in rows {
            let (item, filter) = r?;
            if !filter.matches_item(&item.title, &item.summary_md, &item.tags, item.is_starred) {
                continue;
            }
            if skipped < offset {
                skipped += 1;
                continue;
            }
            out.push(item);
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    pub fn get_item(&self, id: &str) -> Result<Option<InfoItem>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT i.id, i.source_id, s.name, i.external_id, i.title, i.url,
                       i.author, i.published_at, i.fetched_at, i.summary_md,
                       i.content_md, i.tags_json, i.is_read, i.is_starred
                FROM info_items i
                LEFT JOIN info_sources s ON s.id = i.source_id
                WHERE i.id = ?1
                "#,
                params![id],
                |row| {
                    let tags_raw: String = row.get(11)?;
                    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
                    Ok(InfoItem {
                        id: row.get(0)?,
                        source_id: row.get(1)?,
                        source_name: row
                            .get::<_, Option<String>>(2)?
                            .map(|n| LocalizedText::from_storage_string(&n)),
                        external_id: row.get(3)?,
                        title: row.get(4)?,
                        url: row.get(5)?,
                        author: row.get(6)?,
                        published_at: row.get(7)?,
                        fetched_at: row.get(8)?,
                        summary_md: row.get(9)?,
                        content_md: row.get(10)?,
                        tags,
                        is_read: row.get::<_, i64>(12)? != 0,
                        is_starred: row.get::<_, i64>(13)? != 0,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn set_item_read(&self, id: &str, is_read: bool) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE info_items SET is_read = ?1 WHERE id = ?2",
            params![i32::from(is_read), id],
        )?;
        Ok(changed > 0)
    }

    pub fn mark_all_read(&self, source_id: Option<&str>) -> Result<usize> {
        let changed = match source_id {
            Some(sid) => self.conn.execute(
                "UPDATE info_items SET is_read = 1 WHERE source_id = ?1 AND is_read = 0",
                params![sid],
            )?,
            None => self
                .conn
                .execute("UPDATE info_items SET is_read = 1 WHERE is_read = 0", [])?,
        };
        Ok(changed)
    }

    pub fn set_item_starred(&self, id: &str, is_starred: bool) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE info_items SET is_starred = ?1 WHERE id = ?2",
            params![i32::from(is_starred), id],
        )?;
        Ok(changed > 0)
    }

    pub fn toggle_item_starred(&self, id: &str) -> Result<bool> {
        let current: i64 = self
            .conn
            .query_row(
                "SELECT is_starred FROM info_items WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| InfoError::NotFound(format!("item not found: {id}")))?;
        let next = current == 0;
        self.set_item_starred(id, next)?;
        Ok(next)
    }

    // -----------------------------------------------------------------------
    // Navigation Entries, Pins & Custom Nav
    // -----------------------------------------------------------------------

    pub fn replace_source_nav(
        &mut self,
        source_id: &str,
        payload: &NavPayloadInput,
    ) -> Result<usize> {
        let cat_map: HashMap<&str, &crate::model::NavCategoryInput> = payload
            .categories
            .iter()
            .map(|c| (c.id.as_str(), c))
            .collect();

        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM info_nav_entries WHERE source_id = ?1",
            params![source_id],
        )?;

        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO info_nav_entries (
                    id, source_id, category, category_label, category_layout,
                    category_column_labels_json, title, url, description, tags_json,
                    sort_order, copy_value, copy_label, meta, note, detail, icon
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
                "#,
            )?;

            for (idx, entry) in payload.entries.iter().enumerate() {
                let valid_url = match entry
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(u) => match validate_external_url(u) {
                        Ok(parsed) => Some(parsed.to_string()),
                        Err(_) => continue,
                    },
                    None => None,
                };

                let copy_value = entry
                    .copy_value
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);

                if valid_url.is_none() && copy_value.is_none() {
                    continue;
                }
                if let Some(ref cv) = copy_value
                    && cv.chars().count() > MAX_NAV_COPY_VALUE_CHARS
                {
                    continue;
                }
                if let Some(ref detail) = entry.detail
                    && detail.max_char_len() > MAX_NAV_DETAIL_CHARS
                {
                    continue;
                }

                let id = format!("{source_id}::{}", entry.id.trim());
                let cat = cat_map.get(entry.category.as_str()).copied();
                let cat_label = cat
                    .map(|c| c.name.to_storage_string())
                    .unwrap_or_else(|| entry.category.clone());
                let cat_layout = cat.map(|c| c.layout).unwrap_or_default().as_str();
                let cat_col_labels_json = cat
                    .and_then(|c| c.column_labels.as_ref())
                    .filter(|cl| !cl.is_empty())
                    .map(serde_json::to_string)
                    .transpose()?;
                let sort_order = entry.sort_order.unwrap_or_else(|| {
                    let base = cat.map(|c| c.order).unwrap_or(0);
                    base * 1000 + idx as i64
                });
                let desc = entry.description.to_storage_string();
                let tags_json = serde_json::to_string(&entry.tags)?;
                let copy_label = entry
                    .copy_label
                    .as_ref()
                    .filter(|v| !v.is_empty())
                    .map(LocalizedText::to_storage_string);
                let meta = entry
                    .meta
                    .as_ref()
                    .filter(|v| !v.is_empty())
                    .map(LocalizedText::to_storage_string);
                let note = entry
                    .note
                    .as_ref()
                    .filter(|v| !v.is_empty())
                    .map(LocalizedText::to_storage_string);
                let detail = entry
                    .detail
                    .as_ref()
                    .filter(|v| !v.is_empty())
                    .map(LocalizedText::to_storage_string);

                stmt.execute(params![
                    id,
                    source_id,
                    entry.category.trim(),
                    cat_label,
                    cat_layout,
                    cat_col_labels_json,
                    entry.title.trim(),
                    valid_url,
                    desc,
                    tags_json,
                    sort_order,
                    copy_value,
                    copy_label,
                    meta,
                    note,
                    detail,
                    entry
                        .icon
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                ])?;
                inserted += 1;
            }
        }

        tx.commit()?;
        Ok(inserted)
    }

    pub fn list_nav(&self, query: &NavQuery) -> Result<NavListResult> {
        let mut pin_order: HashMap<String, (i64, i64)> = HashMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT entry_id, sort_order, pinned_at FROM info_nav_pins")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?;
            for r in rows {
                let (eid, so, pa) = r?;
                pin_order.insert(eid, (so, pa));
            }
        }

        let mut all_entries: Vec<(NavEntry, NavLayout, Option<NavColumnLabels>)> = Vec::new();

        // 1. Entries from enabled nav sources
        {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT e.id, e.source_id, s.name, e.category, e.category_label,
                       e.category_layout, e.category_column_labels_json,
                       e.title, e.url, e.description, e.tags_json, e.sort_order,
                       e.copy_value, e.copy_label, e.meta, e.note, e.detail, e.icon
                FROM info_nav_entries e
                INNER JOIN info_sources s ON s.id = e.source_id
                WHERE s.enabled = 1
                ORDER BY e.sort_order ASC, e.title ASC
                "#,
            )?;
            let rows = stmt.query_map([], |row| {
                let id: String = row.get(0)?;
                let cat_label_raw: String = row.get(4)?;
                let cat_layout_raw: String = row.get(5)?;
                let cat_col_raw: Option<String> = row.get(6)?;
                let url_raw: Option<String> = row.get(8)?;
                let desc_raw: String = row.get(9)?;
                let tags_raw: String = row.get(10)?;
                let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
                let copy_value: Option<String> = row.get(12)?;
                let copy_label_raw: Option<String> = row.get(13)?;
                let meta_raw: Option<String> = row.get(14)?;
                let note_raw: Option<String> = row.get(15)?;
                let detail_raw: Option<String> = row.get(16)?;

                let layout = NavLayout::from_str(&cat_layout_raw).unwrap_or_default();
                let col_labels: Option<NavColumnLabels> = cat_col_raw
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok());

                let entry = NavEntry {
                    is_pinned: pin_order.contains_key(&id),
                    id,
                    source_id: Some(row.get(1)?),
                    source_name: Some(LocalizedText::from_storage_string(
                        &row.get::<_, String>(2)?,
                    )),
                    category: row.get(3)?,
                    category_label: LocalizedText::from_storage_string(&cat_label_raw),
                    title: row.get(7)?,
                    url: normalize_opt_str(url_raw),
                    description: LocalizedText::from_storage_string(&desc_raw),
                    tags,
                    sort_order: row.get(11)?,
                    is_custom: false,
                    copy_value: normalize_opt_str(copy_value),
                    copy_label: copy_label_raw
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(LocalizedText::from_storage_string),
                    meta: meta_raw
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(LocalizedText::from_storage_string),
                    note: note_raw
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(LocalizedText::from_storage_string),
                    detail: detail_raw
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(LocalizedText::from_storage_string),
                    icon: normalize_opt_str(row.get(17)?),
                };
                Ok((entry, layout, col_labels))
            })?;
            for r in rows {
                all_entries.push(r?);
            }
        }

        // 2. Custom user nav links
        {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT id, category, title, url, description, tags_json,
                       copy_value, copy_label, meta, note, detail, created_at
                FROM info_custom_nav
                ORDER BY created_at ASC
                "#,
            )?;
            let rows = stmt.query_map([], |row| {
                let id: String = row.get(0)?;
                let category: String = row.get(1)?;
                let url_raw: Option<String> = row.get(3)?;
                let desc_raw: String = row.get(4)?;
                let tags_raw: String = row.get(5)?;
                let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
                let copy_value: Option<String> = row.get(6)?;
                let copy_label: Option<String> = row.get(7)?;
                let meta: Option<String> = row.get(8)?;
                let note: Option<String> = row.get(9)?;
                let detail: Option<String> = row.get(10)?;
                let created_at: i64 = row.get(11)?;

                let entry = NavEntry {
                    is_pinned: pin_order.contains_key(&id),
                    id,
                    source_id: None,
                    source_name: None,
                    category_label: if category == "custom" {
                        LocalizedText::Map {
                            zh: Some("个人链接".to_string()),
                            en: Some("Personal Links".to_string()),
                        }
                    } else {
                        LocalizedText::Plain(category.clone())
                    },
                    category,
                    title: row.get(2)?,
                    url: normalize_opt_str(url_raw),
                    description: LocalizedText::Plain(desc_raw),
                    tags,
                    sort_order: created_at,
                    is_custom: true,
                    copy_value: normalize_opt_str(copy_value),
                    copy_label: normalize_opt_str(copy_label).map(LocalizedText::Plain),
                    meta: normalize_opt_str(meta).map(LocalizedText::Plain),
                    note: normalize_opt_str(note).map(LocalizedText::Plain),
                    detail: normalize_opt_str(detail).map(LocalizedText::Plain),
                    icon: None,
                };
                Ok((entry, NavLayout::Grid, None))
            })?;
            for r in rows {
                all_entries.push(r?);
            }
        }

        // Filter
        let needle = query
            .query
            .as_deref()
            .map(|q| q.trim().to_ascii_lowercase())
            .filter(|q| !q.is_empty());

        let filtered: Vec<(NavEntry, NavLayout, Option<NavColumnLabels>)> =
            all_entries
                .into_iter()
                .filter(|(e, _, _)| {
                    if query.pinned_only && !e.is_pinned {
                        return false;
                    }
                    if let Some(ref cat) = query.category
                        && !e.category.eq_ignore_ascii_case(cat)
                    {
                        return false;
                    }
                    if let Some(ref q) = needle {
                        let in_title = e.title.to_ascii_lowercase().contains(q);
                        let in_url = e
                            .url
                            .as_deref()
                            .is_some_and(|u| u.to_ascii_lowercase().contains(q));
                        let in_desc = e
                            .description
                            .to_storage_string()
                            .to_ascii_lowercase()
                            .contains(q);
                        let in_tags = e.tags.iter().any(|t| t.to_ascii_lowercase().contains(q));
                        let in_copy = e
                            .copy_value
                            .as_deref()
                            .is_some_and(|v| v.to_ascii_lowercase().contains(q));
                        let in_meta = e.meta.as_ref().is_some_and(|v| {
                            v.to_storage_string().to_ascii_lowercase().contains(q)
                        });
                        let in_note = e.note.as_ref().is_some_and(|v| {
                            v.to_storage_string().to_ascii_lowercase().contains(q)
                        });
                        let in_detail = e.detail.as_ref().is_some_and(|v| {
                            v.to_storage_string().to_ascii_lowercase().contains(q)
                        });
                        if !(in_title
                            || in_url
                            || in_desc
                            || in_tags
                            || in_copy
                            || in_meta
                            || in_note
                            || in_detail)
                        {
                            return false;
                        }
                    }
                    true
                })
                .collect();

        // Pinned section
        let mut pinned: Vec<NavEntry> = filtered
            .iter()
            .filter(|(e, _, _)| e.is_pinned)
            .map(|(e, _, _)| e.clone())
            .collect();
        pinned.sort_by_key(|e| {
            pin_order
                .get(&e.id)
                .copied()
                .unwrap_or((i64::MAX, i64::MAX))
        });

        // Category grouping
        let mut grouped: BTreeMap<String, NavCategoryGroup> = BTreeMap::new();
        for (entry, layout, col_labels) in filtered {
            let group = grouped
                .entry(entry.category.clone())
                .or_insert_with(|| NavCategoryGroup {
                    id: entry.category.clone(),
                    label: entry.category_label.clone(),
                    order: if entry.is_custom && entry.category == "custom" {
                        i64::MAX / 2
                    } else {
                        entry.sort_order / 1000
                    },
                    layout,
                    column_labels: col_labels.clone(),
                    entries: Vec::new(),
                });
            if group.layout == NavLayout::Grid && layout == NavLayout::Table {
                group.layout = NavLayout::Table;
            }
            if group.column_labels.is_none() && col_labels.is_some() {
                group.column_labels = col_labels;
            }
            group.entries.push(entry);
        }

        // Categories stay together per source (in the order sources were added), then follow each
        // source's own `order`: two packs that both number from 10 never interleave.
        let source_rank: HashMap<String, (i64, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, created_at FROM info_sources")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            let mut map = HashMap::new();
            for r in rows {
                let (id, created) = r?;
                map.insert(id.clone(), (created, id));
            }
            map
        };
        let rank_of = |g: &NavCategoryGroup| -> (i64, String) {
            g.entries
                .first()
                .and_then(|e| {
                    if e.is_custom {
                        None
                    } else {
                        e.source_id
                            .as_ref()
                            .and_then(|sid| source_rank.get(sid).cloned())
                    }
                })
                .unwrap_or((i64::MAX, String::new()))
        };
        let mut categories: Vec<NavCategoryGroup> = grouped.into_values().collect();
        categories.sort_by(|a, b| {
            rank_of(a)
                .cmp(&rank_of(b))
                .then_with(|| a.order.cmp(&b.order))
                .then_with(|| a.id.cmp(&b.id))
        });

        Ok(NavListResult { pinned, categories })
    }

    pub fn add_custom_nav(&self, input: &CustomNavInput) -> Result<CustomNavEntry> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(InfoError::Validation(
                "custom nav title must not be empty".to_string(),
            ));
        }
        let valid_url = match input
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(u) => Some(validate_external_url(u)?.to_string()),
            None => None,
        };
        let copy_value = normalize_opt_str(input.copy_value.clone());
        if let Some(ref cv) = copy_value
            && cv.chars().count() > MAX_NAV_COPY_VALUE_CHARS
        {
            return Err(InfoError::Validation(format!(
                "custom nav copy_value exceeds {MAX_NAV_COPY_VALUE_CHARS} chars"
            )));
        }
        if valid_url.is_none() && copy_value.is_none() {
            return Err(InfoError::Validation(
                "custom nav entry must specify at least one of 'url' or 'copy_value'".to_string(),
            ));
        }

        let copy_label = normalize_opt_str(input.copy_label.clone());
        let meta = normalize_opt_str(input.meta.clone());
        let note = normalize_opt_str(input.note.clone());
        let detail = normalize_opt_str(input.detail.clone());
        if let Some(ref d) = detail
            && d.chars().count() > MAX_NAV_DETAIL_CHARS
        {
            return Err(InfoError::Validation(format!(
                "custom nav detail exceeds {MAX_NAV_DETAIL_CHARS} chars"
            )));
        }

        let category = input
            .category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("custom")
            .to_string();
        let description = input
            .description
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        let now = now_unix_secs();
        let seed_key = valid_url
            .as_deref()
            .or(copy_value.as_deref())
            .unwrap_or(title);
        let id = format!(
            "custom::{}",
            short_hash(&format!("{seed_key}:{title}:{now}"))
        );
        let tags_vec: Vec<String> = input
            .tags
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let tags_json = serde_json::to_string(&tags_vec)?;

        self.conn.execute(
            r#"
            INSERT INTO info_custom_nav (
                id, category, title, url, description, tags_json,
                copy_value, copy_label, meta, note, detail, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            "#,
            params![
                id,
                category,
                title,
                valid_url,
                description,
                tags_json,
                copy_value,
                copy_label,
                meta,
                note,
                detail,
                now,
                now
            ],
        )?;

        Ok(CustomNavEntry {
            id,
            category,
            title: title.to_string(),
            url: valid_url,
            description,
            tags: tags_vec,
            copy_value,
            copy_label,
            meta,
            note,
            detail,
            created_at: now,
            updated_at: now,
        })
    }

    pub fn list_custom_nav(&self) -> Result<Vec<CustomNavEntry>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, category, title, url, description, tags_json,
                   copy_value, copy_label, meta, note, detail, created_at, updated_at
            FROM info_custom_nav
            ORDER BY created_at ASC, id ASC
            "#,
        )?;
        let rows = stmt.query_map([], |row| {
            let tags_json: String = row.get(5)?;
            let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
            Ok(CustomNavEntry {
                id: row.get(0)?,
                category: row.get(1)?,
                title: row.get(2)?,
                url: row.get(3)?,
                description: row.get(4)?,
                tags,
                copy_value: row.get(6)?,
                copy_label: row.get(7)?,
                meta: row.get(8)?,
                note: row.get(9)?,
                detail: row.get(10)?,
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert_custom_nav_with_id(
        &self,
        id: &str,
        input: &CustomNavInput,
    ) -> Result<CustomNavEntry> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return self.add_custom_nav(input);
        }
        let title = input.title.trim();
        if title.is_empty() {
            return Err(InfoError::Validation(
                "custom nav title must not be empty".to_string(),
            ));
        }
        let valid_url = match input
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(u) => Some(validate_external_url(u)?.to_string()),
            None => None,
        };
        let copy_value = normalize_opt_str(input.copy_value.clone());
        if valid_url.is_none() && copy_value.is_none() {
            return Err(InfoError::Validation(
                "custom nav entry must specify at least one of 'url' or 'copy_value'".to_string(),
            ));
        }
        let copy_label = normalize_opt_str(input.copy_label.clone());
        let meta = normalize_opt_str(input.meta.clone());
        let note = normalize_opt_str(input.note.clone());
        let detail = normalize_opt_str(input.detail.clone());
        let category = input
            .category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("custom")
            .to_string();
        let description = input
            .description
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        let tags_vec: Vec<String> = input
            .tags
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let tags_json = serde_json::to_string(&tags_vec)?;
        let now = now_unix_secs();

        self.conn.execute(
            r#"
            INSERT INTO info_custom_nav (
                id, category, title, url, description, tags_json,
                copy_value, copy_label, meta, note, detail, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(id) DO UPDATE SET
                category    = excluded.category,
                title       = excluded.title,
                url         = excluded.url,
                description = excluded.description,
                tags_json   = excluded.tags_json,
                copy_value  = excluded.copy_value,
                copy_label  = excluded.copy_label,
                meta        = excluded.meta,
                note        = excluded.note,
                detail      = excluded.detail,
                updated_at  = excluded.updated_at
            "#,
            params![
                trimmed_id,
                category,
                title,
                valid_url,
                description,
                tags_json,
                copy_value,
                copy_label,
                meta,
                note,
                detail,
                now,
                now
            ],
        )?;

        Ok(CustomNavEntry {
            id: trimmed_id.to_owned(),
            category,
            title: title.to_owned(),
            url: valid_url,
            description,
            tags: tags_vec,
            copy_value,
            copy_label,
            meta,
            note,
            detail,
            created_at: now,
            updated_at: now,
        })
    }

    pub fn update_custom_nav(&self, id: &str, patch: &CustomNavPatch) -> Result<CustomNavEntry> {
        let existing: Option<CustomNavEntry> = self
            .conn
            .query_row(
                r#"
                SELECT id, category, title, url, description, tags_json,
                       copy_value, copy_label, meta, note, detail, created_at, updated_at
                FROM info_custom_nav WHERE id = ?1
                "#,
                params![id],
                |r| {
                    let tags_raw: String = r.get(5)?;
                    Ok(CustomNavEntry {
                        id: r.get(0)?,
                        category: r.get(1)?,
                        title: r.get(2)?,
                        url: normalize_opt_str(r.get(3)?),
                        description: r.get(4)?,
                        tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                        copy_value: normalize_opt_str(r.get(6)?),
                        copy_label: normalize_opt_str(r.get(7)?),
                        meta: normalize_opt_str(r.get(8)?),
                        note: normalize_opt_str(r.get(9)?),
                        detail: normalize_opt_str(r.get(10)?),
                        created_at: r.get(11)?,
                        updated_at: r.get(12)?,
                    })
                },
            )
            .optional()?;

        let mut entry =
            existing.ok_or_else(|| InfoError::NotFound(format!("custom nav not found: {id}")))?;

        if let Some(ref t) = patch.title {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return Err(InfoError::Validation(
                    "custom nav title must not be empty".to_string(),
                ));
            }
            entry.title = trimmed.to_string();
        }
        if let Some(ref u_opt) = patch.url {
            entry.url = match u_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(u) => Some(validate_external_url(u)?.to_string()),
                None => None,
            };
        }
        if let Some(ref c) = patch.category {
            let trimmed = c.trim();
            if !trimmed.is_empty() {
                entry.category = trimmed.to_string();
            }
        }
        if let Some(ref d) = patch.description {
            entry.description = d.trim().to_string();
        }
        if let Some(ref ts) = patch.tags {
            entry.tags = ts
                .iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
        }
        if let Some(ref cv) = patch.copy_value {
            entry.copy_value = normalize_opt_str(cv.clone());
        }
        if let Some(ref cl) = patch.copy_label {
            entry.copy_label = normalize_opt_str(cl.clone());
        }
        if let Some(ref m) = patch.meta {
            entry.meta = normalize_opt_str(m.clone());
        }
        if let Some(ref n) = patch.note {
            entry.note = normalize_opt_str(n.clone());
        }
        if let Some(ref d) = patch.detail {
            entry.detail = normalize_opt_str(d.clone());
        }

        if let Some(ref cv) = entry.copy_value
            && cv.chars().count() > MAX_NAV_COPY_VALUE_CHARS
        {
            return Err(InfoError::Validation(format!(
                "custom nav copy_value exceeds {MAX_NAV_COPY_VALUE_CHARS} chars"
            )));
        }
        if let Some(ref d) = entry.detail
            && d.chars().count() > MAX_NAV_DETAIL_CHARS
        {
            return Err(InfoError::Validation(format!(
                "custom nav detail exceeds {MAX_NAV_DETAIL_CHARS} chars"
            )));
        }
        if entry.url.is_none() && entry.copy_value.is_none() {
            return Err(InfoError::Validation(
                "custom nav entry must specify at least one of 'url' or 'copy_value'".to_string(),
            ));
        }

        entry.updated_at = now_unix_secs();
        let tags_json = serde_json::to_string(&entry.tags)?;

        self.conn.execute(
            r#"
            UPDATE info_custom_nav
            SET category = ?1, title = ?2, url = ?3, description = ?4, tags_json = ?5,
                copy_value = ?6, copy_label = ?7, meta = ?8, note = ?9, detail = ?10,
                updated_at = ?11
            WHERE id = ?12
            "#,
            params![
                entry.category,
                entry.title,
                entry.url,
                entry.description,
                tags_json,
                entry.copy_value,
                entry.copy_label,
                entry.meta,
                entry.note,
                entry.detail,
                entry.updated_at,
                id
            ],
        )?;
        Ok(entry)
    }

    pub fn remove_custom_nav(&self, id: &str) -> Result<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM info_custom_nav WHERE id = ?1", params![id])?;
        if changed > 0 {
            let _ = self
                .conn
                .execute("DELETE FROM info_nav_pins WHERE entry_id = ?1", params![id]);
        }
        Ok(changed > 0)
    }

    pub fn pin_nav(&self, entry_id: &str) -> Result<()> {
        let now = now_unix_secs();
        let next_order: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM info_nav_pins",
            [],
            |r| r.get(0),
        )?;
        self.conn.execute(
            r#"
            INSERT INTO info_nav_pins (entry_id, pinned_at, sort_order)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(entry_id) DO NOTHING
            "#,
            params![entry_id, now, next_order],
        )?;
        Ok(())
    }

    pub fn unpin_nav(&self, entry_id: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM info_nav_pins WHERE entry_id = ?1",
            params![entry_id],
        )?;
        Ok(changed > 0)
    }

    // -----------------------------------------------------------------------
    // Plugin lifecycle (§4.3)
    // -----------------------------------------------------------------------

    /// Enable or disable all sources belonging to a plugin without deleting cached/starred items.
    pub fn set_plugin_enabled(&self, plugin_id: &str, enabled: bool) -> Result<usize> {
        let changed = self.conn.execute(
            "UPDATE info_sources SET enabled = ?1 WHERE plugin_id = ?2",
            params![i32::from(enabled), plugin_id],
        )?;
        Ok(changed)
    }

    /// Uninstall a plugin: remove `plugin_nav` sources and their cached entries; for `plugin_feed`
    /// and plugin-owned `declarative_feed` sources, delete unstarred items and remove sources that
    /// have no starred items remaining (sources with starred items are disabled to preserve stars).
    pub fn uninstall_plugin_sources(&mut self, plugin_id: &str) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut affected = 0usize;

        // 1. Delete plugin_nav sources (CASCADE deletes info_nav_entries)
        affected += tx.execute(
            "DELETE FROM info_sources WHERE plugin_id = ?1 AND kind = 'plugin_nav'",
            params![plugin_id],
        )?;

        // 2. For feed sources owned by this plugin, delete unstarred items first
        let feed_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM info_sources WHERE plugin_id = ?1 AND kind != 'plugin_nav'",
            )?;
            let rows = stmt.query_map(params![plugin_id], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };

        let mut orphaned_pins: HashSet<String> = HashSet::new();
        for sid in feed_ids {
            tx.execute(
                "DELETE FROM info_items WHERE source_id = ?1 AND is_starred = 0",
                params![sid],
            )?;
            let starred_left: i64 = tx.query_row(
                "SELECT COUNT(*) FROM info_items WHERE source_id = ?1 AND is_starred = 1",
                params![sid],
                |r| r.get(0),
            )?;
            if starred_left == 0 {
                affected += tx.execute("DELETE FROM info_sources WHERE id = ?1", params![sid])?;
            } else {
                affected += tx.execute(
                    "UPDATE info_sources SET enabled = 0 WHERE id = ?1",
                    params![sid],
                )?;
            }
            orphaned_pins.insert(sid);
        }

        // Clean up pins pointing to deleted nav entries
        tx.execute(
            r#"
            DELETE FROM info_nav_pins
            WHERE entry_id NOT LIKE 'custom::%'
              AND entry_id NOT IN (SELECT id FROM info_nav_entries)
            "#,
            [],
        )?;

        tx.commit()?;
        Ok(affected)
    }

    // -----------------------------------------------------------------------
    // Board Contests Index & Cache Metadata (Phase 9B)
    // -----------------------------------------------------------------------

    pub fn upsert_board_contest(&self, meta: &BoardContestMeta) -> Result<()> {
        let meta_json = serde_json::to_string(meta)?;
        self.conn.execute(
            r#"
            INSERT INTO board_contests (
                id, source_id, title, year, start_time,
                duration_seconds, frozen_seconds, problem_count, meta_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(id) DO UPDATE SET
                source_id = excluded.source_id,
                title = excluded.title,
                year = excluded.year,
                start_time = excluded.start_time,
                duration_seconds = excluded.duration_seconds,
                frozen_seconds = excluded.frozen_seconds,
                problem_count = CASE
                    WHEN excluded.problem_count > 0 THEN excluded.problem_count
                    ELSE board_contests.problem_count
                END,
                meta_json = excluded.meta_json
            "#,
            params![
                meta.id,
                meta.source_id,
                meta.title,
                meta.year,
                meta.start_time,
                meta.duration_seconds as i64,
                meta.frozen_seconds as i64,
                meta.problem_count as i64,
                meta_json,
            ],
        )?;
        Ok(())
    }

    pub fn upsert_board_contests_batch(&mut self, metas: &[BoardContestMeta]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO board_contests (
                    id, source_id, title, year, start_time,
                    duration_seconds, frozen_seconds, problem_count, meta_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ON CONFLICT(id) DO UPDATE SET
                    source_id = excluded.source_id,
                    title = excluded.title,
                    year = excluded.year,
                    start_time = excluded.start_time,
                    duration_seconds = excluded.duration_seconds,
                    frozen_seconds = excluded.frozen_seconds,
                    problem_count = CASE
                        WHEN excluded.problem_count > 0 THEN excluded.problem_count
                        ELSE board_contests.problem_count
                    END,
                    meta_json = excluded.meta_json
                "#,
            )?;
            for meta in metas {
                let meta_json = serde_json::to_string(meta)?;
                stmt.execute(params![
                    meta.id,
                    meta.source_id,
                    meta.title,
                    meta.year,
                    meta.start_time,
                    meta.duration_seconds as i64,
                    meta.frozen_seconds as i64,
                    meta.problem_count as i64,
                    meta_json,
                ])?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    /// Deletes this source's indexed contests that are not in `keep_ids`, except contests a VP
    /// session still refers to. Returns the cache blob paths of the deleted rows.
    pub fn prune_board_contests_for_source(
        &mut self,
        source_id: &str,
        keep_ids: &[String],
    ) -> Result<(usize, Vec<String>)> {
        let keep: std::collections::HashSet<&str> = keep_ids.iter().map(String::as_str).collect();
        let tx = self.conn.transaction()?;
        let stale: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(
                r#"
                SELECT id, data_blob_path FROM board_contests
                WHERE source_id = ?1
                  AND id NOT IN (SELECT contest_id FROM vp_sessions)
                "#,
            )?;
            stmt.query_map(params![source_id], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|(id, _): &(String, Option<String>)| !keep.contains(id.as_str()))
                .collect()
        };
        let mut blobs = Vec::new();
        for (id, blob) in &stale {
            tx.execute("DELETE FROM board_contests WHERE id = ?1", params![id])?;
            if let Some(b) = blob {
                blobs.push(b.clone());
            }
        }
        tx.commit()?;
        Ok((stale.len(), blobs))
    }

    pub fn set_board_contest_cache(
        &self,
        contest_id: &str,
        cached_at: i64,
        blob_path: &str,
    ) -> Result<bool> {
        let rows = self.conn.execute(
            "UPDATE board_contests SET data_cached_at = ?2, data_blob_path = ?3 WHERE id = ?1",
            params![contest_id, cached_at, blob_path],
        )?;
        Ok(rows > 0)
    }

    pub fn set_board_contest_solved_counts(
        &self,
        contest_id: &str,
        solved_counts: &[usize],
    ) -> Result<bool> {
        let json = serde_json::to_string(solved_counts)?;
        let rows = self.conn.execute(
            "UPDATE board_contests SET solved_counts_json = ?2 WHERE id = ?1",
            params![contest_id, json],
        )?;
        Ok(rows > 0)
    }

    /// Clear `data_cached_at`, `data_blob_path`, and `solved_counts_json` on all `board_contests`
    /// and return the previous blob paths for disk cleanup. Never touches `vp_sessions` or `vp_runs`.
    pub fn clear_board_contest_cache_refs(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT data_blob_path FROM board_contests WHERE data_blob_path IS NOT NULL",
        )?;
        let paths: Vec<String> = stmt
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        self.conn.execute(
            "UPDATE board_contests SET data_cached_at = NULL, data_blob_path = NULL, solved_counts_json = NULL",
            [],
        )?;
        Ok(paths)
    }

    pub fn get_board_contest(
        &self,
        contest_id: &str,
    ) -> Result<Option<(BoardContestSummary, Option<String>)>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT id, source_id, title, year, start_time,
                       duration_seconds, frozen_seconds, problem_count,
                       meta_json, data_cached_at, data_blob_path, solved_counts_json
                FROM board_contests
                WHERE id = ?1
                "#,
                params![contest_id],
                row_to_board_contest,
            )
            .optional()?;
        match row {
            Some(Ok(pair)) => Ok(Some(pair)),
            Some(Err(e)) => Err(e),
            None => Ok(None),
        }
    }

    pub fn list_board_contests(
        &self,
        query: &BoardContestQuery,
    ) -> Result<Vec<BoardContestSummary>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, source_id, title, year, start_time,
                   duration_seconds, frozen_seconds, problem_count,
                   meta_json, data_cached_at, data_blob_path, solved_counts_json
            FROM board_contests
            ORDER BY COALESCE(year, 0) DESC, COALESCE(start_time, 0) DESC, title ASC
            "#,
        )?;
        let needle = query
            .query
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let group_filter = query
            .group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let mut all = Vec::new();
        for res in stmt.query_map([], row_to_board_contest)? {
            let (summary, _blob) = res??;
            if let Some(ref sid) = query.source_id
                && summary.source_id != *sid
            {
                continue;
            }
            if let Some(y) = query.year
                && summary.year != Some(y)
            {
                continue;
            }
            if let Some(gf) = group_filter
                && !summary
                    .meta
                    .group
                    .first()
                    .is_some_and(|g| g.eq_ignore_ascii_case(gf))
            {
                continue;
            }
            if query.cached_only && !summary.is_cached {
                continue;
            }
            if let Some(ref q) = needle {
                let hay = format!(
                    "{} {} {} {}",
                    summary.title.to_lowercase(),
                    summary.id.to_lowercase(),
                    summary.meta.group.join(" ").to_lowercase(),
                    summary
                        .meta
                        .short_title
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                );
                if !hay.contains(q) {
                    continue;
                }
            }
            all.push(summary);
        }

        let offset = query.offset.unwrap_or(0);
        let iter = all.into_iter().skip(offset);
        let result = match query.limit {
            Some(limit) => iter.take(limit).collect(),
            None => iter.collect(),
        };
        Ok(result)
    }

    pub fn delete_board_contest(&self, contest_id: &str) -> Result<bool> {
        let rows = self.conn.execute(
            "DELETE FROM board_contests WHERE id = ?1",
            params![contest_id],
        )?;
        Ok(rows > 0)
    }

    // -----------------------------------------------------------------------
    // VP Sessions & Runs Persistence (Phase 9B)
    // -----------------------------------------------------------------------

    pub fn insert_vp_session(&self, session: &VpSession) -> Result<()> {
        self.conn.execute(
            r#"
            INSERT INTO vp_sessions (
                id, contest_id, contest_title, team_name, started_at, ended_at,
                elapsed_seconds, apply_freeze, rule_set,
                final_rank, final_medal, solved_count, penalty_minutes
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            "#,
            params![
                session.id,
                session.contest_id,
                session.contest_title,
                session.team_name,
                session.started_at,
                session.ended_at,
                session.elapsed_seconds as i64,
                i32::from(session.apply_freeze),
                session.rule_set.as_str(),
                session.final_rank.map(|r| r as i64),
                session.final_medal.map(BoardMedal::as_str),
                i64::from(session.solved_count),
                session.penalty_minutes as i64,
            ],
        )?;
        Ok(())
    }

    pub fn get_vp_session(&self, session_id: &str) -> Result<Option<VpSession>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT id, contest_id, contest_title, team_name, started_at, ended_at,
                       elapsed_seconds, apply_freeze, rule_set,
                       final_rank, final_medal, solved_count, penalty_minutes
                FROM vp_sessions
                WHERE id = ?1
                "#,
                params![session_id],
                row_to_vp_session,
            )
            .optional()?;
        match row {
            Some(Ok(s)) => Ok(Some(s)),
            Some(Err(e)) => Err(e),
            None => Ok(None),
        }
    }

    pub fn list_vp_sessions(
        &self,
        contest_id: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Vec<VpSession>> {
        let mut out = Vec::new();
        if let Some(cid) = contest_id {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT id, contest_id, contest_title, team_name, started_at, ended_at,
                       elapsed_seconds, apply_freeze, rule_set,
                       final_rank, final_medal, solved_count, penalty_minutes
                FROM vp_sessions
                WHERE contest_id = ?1
                ORDER BY started_at DESC, id DESC
                "#,
            )?;
            for res in stmt.query_map(params![cid], row_to_vp_session)? {
                out.push(res??);
            }
        } else {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT id, contest_id, contest_title, team_name, started_at, ended_at,
                       elapsed_seconds, apply_freeze, rule_set,
                       final_rank, final_medal, solved_count, penalty_minutes
                FROM vp_sessions
                ORDER BY started_at DESC, id DESC
                "#,
            )?;
            for res in stmt.query_map([], row_to_vp_session)? {
                out.push(res??);
            }
        }
        if let Some(l) = limit {
            out.truncate(l);
        }
        Ok(out)
    }

    pub fn update_vp_elapsed(&self, session_id: &str, elapsed_seconds: u64) -> Result<VpSession> {
        let rows = self.conn.execute(
            "UPDATE vp_sessions SET elapsed_seconds = ?2 WHERE id = ?1",
            params![session_id, elapsed_seconds as i64],
        )?;
        if rows == 0 {
            return Err(InfoError::NotFound(format!(
                "VP session not found: {session_id}"
            )));
        }
        self.get_vp_session(session_id)?
            .ok_or_else(|| InfoError::NotFound(format!("VP session not found: {session_id}")))
    }

    pub fn update_vp_settings(
        &self,
        session_id: &str,
        apply_freeze: Option<bool>,
        rule_set: Option<BoardRuleSet>,
        team_name: Option<&str>,
    ) -> Result<VpSession> {
        let mut session = self
            .get_vp_session(session_id)?
            .ok_or_else(|| InfoError::NotFound(format!("VP session not found: {session_id}")))?;
        if let Some(af) = apply_freeze {
            session.apply_freeze = af;
        }
        if let Some(rs) = rule_set {
            session.rule_set = rs;
        }
        if let Some(name) = team_name {
            let name = name.trim();
            if name.is_empty() {
                return Err(InfoError::Validation(
                    "VP team name must not be empty".to_string(),
                ));
            }
            session.team_name = name.to_string();
        }
        self.conn.execute(
            "UPDATE vp_sessions SET apply_freeze = ?2, rule_set = ?3, team_name = ?4 WHERE id = ?1",
            params![
                session_id,
                i32::from(session.apply_freeze),
                session.rule_set.as_str(),
                session.team_name,
            ],
        )?;
        Ok(session)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_vp_session(
        &self,
        session_id: &str,
        ended_at: i64,
        elapsed_seconds: u64,
        final_rank: Option<usize>,
        final_medal: Option<BoardMedal>,
        solved_count: u32,
        penalty_minutes: u64,
    ) -> Result<VpSession> {
        let rows = self.conn.execute(
            r#"
            UPDATE vp_sessions
            SET ended_at = ?2,
                elapsed_seconds = ?3,
                apply_freeze = 0,
                final_rank = ?4,
                final_medal = ?5,
                solved_count = ?6,
                penalty_minutes = ?7
            WHERE id = ?1
            "#,
            params![
                session_id,
                ended_at,
                elapsed_seconds as i64,
                final_rank.map(|r| r as i64),
                final_medal.map(BoardMedal::as_str),
                i64::from(solved_count),
                penalty_minutes as i64,
            ],
        )?;
        if rows == 0 {
            return Err(InfoError::NotFound(format!(
                "VP session not found: {session_id}"
            )));
        }
        self.get_vp_session(session_id)?
            .ok_or_else(|| InfoError::NotFound(format!("VP session not found: {session_id}")))
    }

    pub fn delete_vp_session(&self, session_id: &str) -> Result<bool> {
        let rows = self
            .conn
            .execute("DELETE FROM vp_sessions WHERE id = ?1", params![session_id])?;
        Ok(rows > 0)
    }

    pub fn add_vp_run(&self, run: &VpRun) -> Result<VpRun> {
        self.conn.execute(
            r#"
            INSERT INTO vp_runs (
                id, session_id, problem_index, timestamp_seconds, status, source, external_run_id
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
            params![
                run.id,
                run.session_id,
                run.problem_index as i64,
                run.timestamp_seconds as i64,
                run.status.as_str(),
                run.source,
                run.external_run_id,
            ],
        )?;
        Ok(run.clone())
    }

    pub fn list_vp_runs(&self, session_id: &str) -> Result<Vec<VpRun>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, session_id, problem_index, timestamp_seconds, status, source, external_run_id
            FROM vp_runs
            WHERE session_id = ?1
            ORDER BY timestamp_seconds ASC, rowid ASC
            "#,
        )?;
        let mut out = Vec::new();
        for res in stmt.query_map(params![session_id], row_to_vp_run)? {
            out.push(res??);
        }
        Ok(out)
    }

    pub fn update_vp_run(
        &self,
        run_id: &str,
        problem_index: Option<usize>,
        timestamp_seconds: Option<u64>,
        status: Option<BoardRunStatus>,
    ) -> Result<VpRun> {
        let existing = self
            .conn
            .query_row(
                r#"
                SELECT id, session_id, problem_index, timestamp_seconds, status, source, external_run_id
                FROM vp_runs WHERE id = ?1
                "#,
                params![run_id],
                row_to_vp_run,
            )
            .optional()?
            .transpose()?
            .ok_or_else(|| InfoError::NotFound(format!("VP run not found: {run_id}")))?;

        let updated = VpRun {
            problem_index: problem_index.unwrap_or(existing.problem_index),
            timestamp_seconds: timestamp_seconds.unwrap_or(existing.timestamp_seconds),
            status: status.unwrap_or(existing.status),
            ..existing
        };

        self.conn.execute(
            "UPDATE vp_runs SET problem_index = ?2, timestamp_seconds = ?3, status = ?4 WHERE id = ?1",
            params![
                updated.id,
                updated.problem_index as i64,
                updated.timestamp_seconds as i64,
                updated.status.as_str(),
            ],
        )?;
        Ok(updated)
    }

    pub fn delete_vp_run(&self, run_id: &str) -> Result<bool> {
        let rows = self
            .conn
            .execute("DELETE FROM vp_runs WHERE id = ?1", params![run_id])?;
        Ok(rows > 0)
    }

    // -----------------------------------------------------------------------
    // Wiki Private Data (doc_registry, pack_redirects, skill_wiki_links)
    // -----------------------------------------------------------------------

    pub fn upsert_wiki_doc_registry(&self, entry: &WikiDocRegistryEntry) -> Result<()> {
        self.conn.execute(
            UPSERT_WIKI_DOC_REGISTRY_SQL,
            params![
                entry.doc_uid,
                entry.pack_id,
                entry.current_rel_path,
                entry.title_norm,
                entry.first_h1,
                entry.content_fingerprint,
                entry.status.as_str(),
            ],
        )?;
        Ok(())
    }

    pub fn upsert_wiki_doc_registry_batch(
        &mut self,
        entries: &[WikiDocRegistryEntry],
    ) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(UPSERT_WIKI_DOC_REGISTRY_SQL)?;
            for entry in entries {
                stmt.execute(params![
                    entry.doc_uid,
                    entry.pack_id,
                    entry.current_rel_path,
                    entry.title_norm,
                    entry.first_h1,
                    entry.content_fingerprint,
                    entry.status.as_str(),
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_wiki_doc_registry(&self, doc_uid: &str) -> Result<Option<WikiDocRegistryEntry>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT doc_uid, pack_id, current_rel_path, title_norm, first_h1, content_fingerprint, status
                FROM wiki_doc_registry
                WHERE doc_uid = ?1
                "#,
                params![doc_uid],
                row_to_wiki_doc_registry,
            )
            .optional()?;
        row.transpose()
    }

    pub fn get_wiki_doc_registry_by_path(
        &self,
        pack_id: &str,
        rel_path: &str,
    ) -> Result<Option<WikiDocRegistryEntry>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT doc_uid, pack_id, current_rel_path, title_norm, first_h1, content_fingerprint, status
                FROM wiki_doc_registry
                WHERE pack_id = ?1 AND current_rel_path = ?2
                ORDER BY CASE WHEN status = 'active' THEN 0 ELSE 1 END
                LIMIT 1
                "#,
                params![pack_id, rel_path],
                row_to_wiki_doc_registry,
            )
            .optional()?;
        row.transpose()
    }

    pub fn list_wiki_doc_registry_for_pack(
        &self,
        pack_id: &str,
    ) -> Result<Vec<WikiDocRegistryEntry>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT doc_uid, pack_id, current_rel_path, title_norm, first_h1, content_fingerprint, status
            FROM wiki_doc_registry
            WHERE pack_id = ?1
            "#,
        )?;
        let rows = stmt.query_map(params![pack_id], row_to_wiki_doc_registry)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r??);
        }
        Ok(out)
    }

    pub fn mark_wiki_doc_orphaned(&self, doc_uid: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE wiki_doc_registry SET status = 'orphaned' WHERE doc_uid = ?1",
            params![doc_uid],
        )?;
        Ok(())
    }

    pub fn mark_wiki_docs_orphaned_batch(&mut self, doc_uids: &[String]) -> Result<()> {
        if doc_uids.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("UPDATE wiki_doc_registry SET status = 'orphaned' WHERE doc_uid = ?1")?;
            for doc_uid in doc_uids {
                stmt.execute(params![doc_uid])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn mark_pack_docs_orphaned(&self, pack_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE wiki_doc_registry SET status = 'orphaned' WHERE pack_id = ?1",
            params![pack_id],
        )?;
        Ok(())
    }

    pub fn replace_pack_redirects(
        &mut self,
        pack_id: &str,
        redirects: &[(String, String, WikiRedirectSource)],
    ) -> Result<usize> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM pack_redirects WHERE pack_id = ?1",
            params![pack_id],
        )?;
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT OR REPLACE INTO pack_redirects (pack_id, old_rel_path, new_rel_path, source)
                VALUES (?1, ?2, ?3, ?4)
                "#,
            )?;
            for (old_p, new_p, src) in redirects {
                if old_p != new_p && !old_p.is_empty() && !new_p.is_empty() {
                    stmt.execute(params![pack_id, old_p, new_p, src.as_str()])?;
                    count += 1;
                }
            }
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn list_pack_redirects(&self, pack_id: &str) -> Result<Vec<WikiRedirect>> {
        let mut stmt = self.conn.prepare(
            "SELECT pack_id, old_rel_path, new_rel_path, source FROM pack_redirects WHERE pack_id = ?1",
        )?;
        let rows = stmt.query_map(params![pack_id], |r| {
            let src_s: String = r.get(3)?;
            let pack_id: String = r.get(0)?;
            let old_rel_path: String = r.get(1)?;
            let new_rel_path: String = r.get(2)?;
            Ok((|| -> Result<WikiRedirect> {
                let source: WikiRedirectSource = src_s.parse()?;
                Ok(WikiRedirect {
                    pack_id,
                    old_rel_path,
                    new_rel_path,
                    source,
                })
            })())
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r??);
        }
        Ok(out)
    }

    pub fn get_pack_redirect_map(&self, pack_id: &str) -> Result<HashMap<String, String>> {
        let list = self.list_pack_redirects(pack_id)?;
        let mut raw: HashMap<String, String> = HashMap::new();
        for item in list {
            raw.insert(item.old_rel_path, item.new_rel_path);
        }
        // Compute transitive closure (bounded to 8 hops to prevent cycles)
        let keys: Vec<String> = raw.keys().cloned().collect();
        let mut resolved = HashMap::with_capacity(keys.len());
        for k in keys {
            let mut cur = raw.get(&k).cloned().unwrap_or_default();
            let mut hops = 0usize;
            while let Some(next) = raw.get(&cur) {
                if next == &cur || next == &k || hops >= 8 {
                    break;
                }
                cur = next.clone();
                hops += 1;
            }
            resolved.insert(k, cur);
        }
        Ok(resolved)
    }

    pub fn upsert_skill_wiki_link(&self, link: &SkillWikiLink) -> Result<()> {
        self.conn.execute(
            UPSERT_SKILL_WIKI_LINK_SQL,
            params![
                link.skill_node_id,
                link.pack_id,
                link.target_doc_uid,
                link.fallback_path,
                link.anchor_hint,
                link.link_kind,
                link.origin,
            ],
        )?;
        Ok(())
    }

    pub fn upsert_skill_wiki_links_batch(&mut self, links: &[SkillWikiLink]) -> Result<()> {
        if links.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(UPSERT_SKILL_WIKI_LINK_SQL)?;
            for link in links {
                stmt.execute(params![
                    link.skill_node_id,
                    link.pack_id,
                    link.target_doc_uid,
                    link.fallback_path,
                    link.anchor_hint,
                    link.link_kind,
                    link.origin,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn replace_pack_skill_wiki_links(
        &mut self,
        pack_id: &str,
        links: &[SkillWikiLink],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM skill_wiki_links WHERE pack_id = ?1 AND origin = 'pack'",
            params![pack_id],
        )?;
        if !links.is_empty() {
            let mut stmt = tx.prepare(UPSERT_SKILL_WIKI_LINK_SQL)?;
            for link in links {
                stmt.execute(params![
                    link.skill_node_id,
                    link.pack_id,
                    link.target_doc_uid,
                    link.fallback_path,
                    link.anchor_hint,
                    link.link_kind,
                    link.origin,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_skill_wiki_links_by_origin(&self, pack_id: &str, origin: &str) -> Result<usize> {
        let changed = self.conn.execute(
            "DELETE FROM skill_wiki_links WHERE pack_id = ?1 AND origin = ?2",
            params![pack_id, origin],
        )?;
        Ok(changed)
    }

    pub fn delete_user_skill_wiki_link(
        &self,
        skill_node_id: &str,
        target_doc_uid: &str,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM skill_wiki_links WHERE skill_node_id = ?1 AND target_doc_uid = ?2 AND origin = 'user'",
            params![skill_node_id, target_doc_uid],
        )?;
        Ok(changed > 0)
    }

    pub fn list_skill_wiki_links_for_skill(
        &self,
        skill_node_id: &str,
    ) -> Result<Vec<SkillWikiLink>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT skill_node_id, pack_id, target_doc_uid, fallback_path, anchor_hint, link_kind, origin
            FROM skill_wiki_links
            WHERE skill_node_id = ?1
            ORDER BY CASE WHEN link_kind = 'primary' THEN 0 ELSE 1 END, target_doc_uid ASC
            "#,
        )?;
        let rows = stmt.query_map(params![skill_node_id], row_to_skill_wiki_link)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_skill_wiki_links_for_doc(&self, doc_uid: &str) -> Result<Vec<SkillWikiLink>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT skill_node_id, pack_id, target_doc_uid, fallback_path, anchor_hint, link_kind, origin
            FROM skill_wiki_links
            WHERE target_doc_uid = ?1
            ORDER BY skill_node_id ASC
            "#,
        )?;
        let rows = stmt.query_map(params![doc_uid], row_to_skill_wiki_link)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }
}

fn row_to_wiki_doc_registry(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<Result<WikiDocRegistryEntry>> {
    let status_s: String = row.get(6)?;
    let doc_uid: String = row.get(0)?;
    let pack_id: String = row.get(1)?;
    let current_rel_path: String = row.get(2)?;
    let title_norm: String = row.get(3)?;
    let first_h1: String = row.get(4)?;
    let content_fingerprint: String = row.get(5)?;
    Ok((|| {
        let status: WikiDocStatus = status_s.parse()?;
        Ok(WikiDocRegistryEntry {
            doc_uid,
            pack_id,
            current_rel_path,
            title_norm,
            first_h1,
            content_fingerprint,
            status,
        })
    })())
}

fn row_to_skill_wiki_link(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillWikiLink> {
    Ok(SkillWikiLink {
        skill_node_id: row.get(0)?,
        pack_id: row.get(1)?,
        target_doc_uid: row.get(2)?,
        fallback_path: row.get(3)?,
        anchor_hint: row.get(4)?,
        link_kind: row.get(5)?,
        origin: row.get(6)?,
    })
}

fn row_to_board_contest(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<Result<(BoardContestSummary, Option<String>)>> {
    let id: String = row.get(0)?;
    let source_id: String = row.get(1)?;
    let title: String = row.get(2)?;
    let year: Option<i32> = row.get(3)?;
    let start_time: Option<i64> = row.get(4)?;
    let duration_seconds: i64 = row.get(5)?;
    let frozen_seconds: i64 = row.get(6)?;
    let problem_count: i64 = row.get(7)?;
    let meta_json: String = row.get(8)?;
    let data_cached_at: Option<i64> = row.get(9)?;
    let data_blob_path: Option<String> = row.get(10)?;
    let solved_counts_json: Option<String> = row.get(11)?;

    let meta: BoardContestMeta = match serde_json::from_str(&meta_json) {
        Ok(m) => m,
        Err(e) => return Ok(Err(InfoError::Json(e))),
    };
    let solved_counts = solved_counts_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Vec<usize>>(s).ok());

    let summary = BoardContestSummary {
        id,
        source_id,
        title,
        year,
        start_time,
        duration_seconds: duration_seconds.max(0) as u64,
        frozen_seconds: frozen_seconds.max(0) as u64,
        problem_count: problem_count.max(0) as usize,
        meta,
        data_cached_at,
        is_cached: data_cached_at.is_some() && data_blob_path.is_some(),
        solved_counts,
    };
    Ok(Ok((summary, data_blob_path)))
}

fn row_to_vp_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<VpSession>> {
    let rule_raw: String = row.get(8)?;
    let rule_set = BoardRuleSet::from_str(&rule_raw).unwrap_or_default();
    let final_rank: Option<i64> = row.get(9)?;
    let final_medal_raw: Option<String> = row.get(10)?;
    let final_medal = final_medal_raw
        .as_deref()
        .and_then(|s| BoardMedal::from_str(s).ok());

    Ok(Ok(VpSession {
        id: row.get(0)?,
        contest_id: row.get(1)?,
        contest_title: row.get(2)?,
        team_name: row.get(3)?,
        started_at: row.get(4)?,
        ended_at: row.get(5)?,
        elapsed_seconds: row.get::<_, i64>(6)?.max(0) as u64,
        apply_freeze: row.get::<_, i64>(7)? != 0,
        rule_set,
        final_rank: final_rank.map(|r| r.max(0) as usize),
        final_medal,
        solved_count: row.get::<_, i64>(11)?.max(0) as u32,
        penalty_minutes: row.get::<_, i64>(12)?.max(0) as u64,
    }))
}

fn row_to_vp_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<VpRun>> {
    let status_raw: String = row.get(4)?;
    let status = BoardRunStatus::parse_lenient(&status_raw);
    Ok(Ok(VpRun {
        id: row.get(0)?,
        session_id: row.get(1)?,
        problem_index: row.get::<_, i64>(2)?.max(0) as usize,
        timestamp_seconds: row.get::<_, i64>(3)?.max(0) as u64,
        status,
        source: row.get(5)?,
        external_run_id: row.get(6)?,
    }))
}

fn normalize_opt_str(v: Option<String>) -> Option<String> {
    v.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    })
}

fn row_to_source(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<InfoSource>> {
    let kind_str: String = row.get(1)?;
    let kind = match SourceKind::from_str(&kind_str) {
        Ok(k) => k,
        Err(e) => return Ok(Err(e)),
    };
    let filter_raw: Option<String> = row.get(15)?;
    let filter: SourceFilter = filter_raw
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    Ok(Ok(InfoSource {
        id: row.get(0)?,
        kind,
        name: LocalizedText::from_storage_string(&row.get::<_, String>(2)?),
        url: row.get(3)?,
        plugin_id: row.get(4)?,
        enabled: row.get::<_, i64>(5)? != 0,
        ttl_seconds: row.get(6)?,
        etag: row.get(7)?,
        last_modified: row.get(8)?,
        body_hash: row.get(9)?,
        last_synced_at: row.get(10)?,
        last_error: row.get(11)?,
        consecutive_failures: row.get(12)?,
        next_retry_at: row.get(13)?,
        config_json: row.get(14)?,
        filter,
        created_at: row.get(16)?,
    }))
}

/// Exponential backoff schedule in seconds: 5m, 10m, 20m, 40m, 80m, capped at 6 hours.
pub fn compute_backoff_seconds(consecutive_failures: i64) -> i64 {
    let exp = (consecutive_failures.saturating_sub(1)).clamp(0, 10) as u32;
    let secs = 300i64.saturating_mul(1i64 << exp);
    secs.min(6 * 3600)
}

/// Sanitize user search text into a safe FTS5 MATCH query (phrase-quoted terms joined by AND).
pub fn build_fts5_query(raw: &str) -> String {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .filter(|tok| tok.chars().count() >= 3)
        .map(|tok| tok.replace('"', "\"\""))
        .filter(|tok| !tok.is_empty())
        .map(|tok| format!("\"{tok}\""))
        .collect();
    tokens.join(" AND ")
}

const UPSERT_WIKI_DOC_REGISTRY_SQL: &str = r#"
INSERT INTO wiki_doc_registry (
    doc_uid, pack_id, current_rel_path, title_norm, first_h1, content_fingerprint, status
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
ON CONFLICT(doc_uid) DO UPDATE SET
    pack_id = excluded.pack_id,
    current_rel_path = excluded.current_rel_path,
    title_norm = excluded.title_norm,
    first_h1 = excluded.first_h1,
    content_fingerprint = excluded.content_fingerprint,
    status = excluded.status
"#;

const UPSERT_SKILL_WIKI_LINK_SQL: &str = r#"
INSERT INTO skill_wiki_links (
    skill_node_id, pack_id, target_doc_uid, fallback_path, anchor_hint, link_kind, origin
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
ON CONFLICT(skill_node_id, target_doc_uid) DO UPDATE SET
    pack_id = excluded.pack_id,
    fallback_path = COALESCE(excluded.fallback_path, skill_wiki_links.fallback_path),
    anchor_hint = CASE
        WHEN excluded.origin = 'user' THEN excluded.anchor_hint
        ELSE COALESCE(excluded.anchor_hint, skill_wiki_links.anchor_hint)
    END,
    link_kind = excluded.link_kind,
    origin = excluded.origin
WHERE (
    CASE excluded.origin WHEN 'user' THEN 3 WHEN 'pack' THEN 2 ELSE 1 END
) >= (
    CASE skill_wiki_links.origin WHEN 'user' THEN 3 WHEN 'pack' THEN 2 ELSE 1 END
)
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_info_db_open_on_fresh_db_reaches_latest_schema() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DB_FILENAME);

        let threads = 6usize;
        let barrier = std::sync::Barrier::new(threads);

        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                let b = &barrier;
                let path = &db_path;
                handles.push(s.spawn(move || {
                    b.wait();
                    let db = InfoDb::open(path).expect("concurrent InfoDb::open should succeed");
                    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
                }));
            }
            for h in handles {
                h.join().unwrap();
            }
        });

        let db = InfoDb::open(&db_path).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
    }
}
