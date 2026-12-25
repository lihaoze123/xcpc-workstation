use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior, params,
    params_from_iter, types::Value,
};
use serde::{Deserialize, Serialize};
use xcpc_domain::{ProblemSource, SyncedProblemStatus};
use xcpc_plugin::{OjAccountSync, OjContest, OjSubmission, OjSummarySync};

use crate::error::Result;

pub const DB_FILENAME: &str = "oj_sync.db";
pub const SYNC_SCHEMA_VERSION: i32 = 1;

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS oj_accounts (
    platform TEXT PRIMARY KEY,
    handle TEXT NOT NULL,
    rating INTEGER,
    max_rating INTEGER,
    rank TEXT,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS oj_rating_history (
    platform TEXT NOT NULL,
    contest_id TEXT NOT NULL,
    contest_name TEXT NOT NULL,
    rating_before INTEGER,
    rating_after INTEGER NOT NULL,
    rank INTEGER,
    at INTEGER NOT NULL,
    PRIMARY KEY (platform, contest_id)
);

CREATE TABLE IF NOT EXISTS oj_submissions (
    platform TEXT NOT NULL,
    submission_id TEXT NOT NULL,
    handle TEXT NOT NULL,
    contest_id TEXT,
    problem_index TEXT,
    problem_key TEXT NOT NULL,
    problem_title TEXT,
    problem_url TEXT,
    raw_rating INTEGER,
    normalized_rating INTEGER,
    tags_json TEXT NOT NULL,
    verdict TEXT NOT NULL,
    language TEXT,
    submitted_at INTEGER NOT NULL,
    PRIMARY KEY (platform, submission_id)
);

CREATE INDEX IF NOT EXISTS idx_oj_submissions_problem
    ON oj_submissions (platform, problem_key);

CREATE INDEX IF NOT EXISTS idx_oj_submissions_lower_pk
    ON oj_submissions (LOWER(platform), LOWER(problem_key));

CREATE INDEX IF NOT EXISTS idx_oj_submissions_platform_time
    ON oj_submissions (LOWER(platform), submitted_at DESC);

CREATE INDEX IF NOT EXISTS idx_oj_submissions_submitted_at
    ON oj_submissions (submitted_at);

CREATE TABLE IF NOT EXISTS oj_contests (
    platform TEXT NOT NULL,
    contest_id TEXT NOT NULL,
    name TEXT NOT NULL,
    start_time INTEGER NOT NULL,
    duration_sec INTEGER NOT NULL,
    url TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (platform, contest_id)
);

CREATE TABLE IF NOT EXISTS oj_problem_meta (
    platform TEXT NOT NULL,
    problem_key TEXT NOT NULL,
    title TEXT,
    url TEXT,
    raw_rating INTEGER,
    normalized_rating INTEGER,
    tags_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (platform, problem_key)
);

CREATE INDEX IF NOT EXISTS idx_oj_problem_meta_lower_pk
    ON oj_problem_meta (LOWER(platform), LOWER(problem_key));

CREATE TABLE IF NOT EXISTS oj_summaries (
    platform TEXT PRIMARY KEY,
    handle TEXT NOT NULL,
    solved_count INTEGER NOT NULL,
    submission_count INTEGER,
    solved_keys_json TEXT NOT NULL,
    rating INTEGER,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS training_achievement_seen (
    workspace_key TEXT NOT NULL,
    achievement_id TEXT NOT NULL,
    seen_tier INTEGER NOT NULL,
    notified_at INTEGER NOT NULL,
    PRIMARY KEY (workspace_key, achievement_id)
);

DROP TABLE IF EXISTS problem_priority_overrides;
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedAccount {
    pub platform: String,
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedRatingChange {
    pub platform: String,
    pub contest_id: String,
    pub contest_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_before: Option<i64>,
    pub rating_after: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<i64>,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedSubmission {
    pub platform: String,
    pub submission_id: String,
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_index: Option<String>,
    pub problem_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_rating: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub verdict: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub submitted_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedContest {
    pub platform: String,
    pub contest_id: String,
    pub name: String,
    pub start_time: i64,
    pub duration_sec: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedProblemMeta {
    pub platform: String,
    pub problem_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_rating: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedSummary {
    pub platform: String,
    pub handle: String,
    pub solved_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submission_count: Option<u64>,
    #[serde(default)]
    pub solved_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenAchievementRow {
    pub workspace_key: String,
    pub achievement_id: String,
    pub seen_tier: u8,
    pub notified_at: i64,
}

/// Rebuildable SQLite cache at `<dataDir>/oj_sync.db`.
pub struct SyncDb {
    conn: Connection,
    read_only: bool,
    query_count: std::sync::atomic::AtomicU64,
}

/// Lightweight batch snapshot of OJ submission AC/attempt status + latest AC timestamp
/// across `oj_submissions` and `oj_summaries`, loaded in 2 SQLite queries.
#[derive(Debug, Default, Clone)]
pub struct SyncStatusSnapshot {
    by_problem: HashMap<(String, String), (SyncedProblemStatus, Option<i64>)>,
}

impl SyncStatusSnapshot {
    /// Loads per-problem AC/attempted status and latest AC timestamp from `oj_submissions`
    /// and `oj_summaries` in 2 SQLite queries.
    pub fn load(db: &SyncDb) -> Result<Self> {
        let mut by_problem: HashMap<(String, String), (SyncedProblemStatus, Option<i64>)> =
            HashMap::new();
        {
            db.record_query();
            let mut stmt = db.conn.prepare(
                "SELECT
                    LOWER(platform),
                    LOWER(problem_key),
                    MAX(CASE WHEN UPPER(verdict) IN ('AC', 'OK') THEN 1 ELSE 0 END),
                    MAX(CASE WHEN UPPER(verdict) IN ('AC', 'OK') AND submitted_at > 0 THEN submitted_at ELSE NULL END)
                 FROM oj_submissions
                 GROUP BY LOWER(platform), LOWER(problem_key)",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let platform: String = row.get(0)?;
                let key: String = row.get(1)?;
                let ac: i64 = row.get(2)?;
                let max_ac_at: Option<i64> = row.get(3)?;
                let p = platform.trim().to_owned();
                let k = key.trim().to_owned();
                if p.is_empty() || k.is_empty() {
                    continue;
                }
                by_problem.insert(
                    (p, k),
                    (
                        SyncedProblemStatus {
                            ac: ac > 0,
                            attempted: true,
                        },
                        max_ac_at,
                    ),
                );
            }
        }
        {
            db.record_query();
            let mut stmt = db
                .conn
                .prepare("SELECT LOWER(platform), solved_keys_json FROM oj_summaries")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let platform: String = row.get(0)?;
                let json_str: String = row.get(1)?;
                let p = platform.trim().to_owned();
                if p.is_empty() {
                    continue;
                }
                if let Ok(keys) = serde_json::from_str::<Vec<String>>(&json_str) {
                    for k in keys {
                        let norm = k.trim().to_ascii_lowercase();
                        if !norm.is_empty() {
                            by_problem
                                .entry((p.clone(), norm))
                                .and_modify(|(st, _)| {
                                    st.ac = true;
                                    st.attempted = true;
                                })
                                .or_insert((
                                    SyncedProblemStatus {
                                        ac: true,
                                        attempted: true,
                                    },
                                    None,
                                ));
                        }
                    }
                }
            }
        }
        Ok(Self { by_problem })
    }

    /// Constant-time equivalent of [`SyncDb::get_problem_sync_status_with_ac_at`].
    pub fn status_with_ac_at(
        &self,
        sources: &[ProblemSource],
    ) -> (SyncedProblemStatus, Option<i64>) {
        let mut status = SyncedProblemStatus::default();
        let mut latest_ac_at: Option<i64> = None;
        for src in sources {
            let platform = src.platform.trim().to_ascii_lowercase();
            let key = src.id.trim().to_ascii_lowercase();
            if platform.is_empty() || key.is_empty() {
                continue;
            }
            if let Some((st, ac_at)) = self.by_problem.get(&(platform, key)) {
                status.ac |= st.ac;
                status.attempted |= st.attempted;
                if let Some(ts) = *ac_at {
                    latest_ac_at = Some(latest_ac_at.map_or(ts, |prev| prev.max(ts)));
                }
            }
        }
        (status, latest_ac_at)
    }
}

impl SyncDb {
    /// Returns `<data_dir>/oj_sync.db`.
    pub fn db_path(data_dir: &Path) -> PathBuf {
        data_dir.join(DB_FILENAME)
    }

    /// Opens (creating if needed) `<data_dir>/oj_sync.db` with WAL mode and schema initialized.
    pub fn open(data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        Self::open_at(&Self::db_path(data_dir))
    }

    /// Opens (creating if needed) a SQLite cache at an explicit file path.
    pub fn open_at(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let mut db = Self {
            conn,
            read_only: false,
            query_count: std::sync::atomic::AtomicU64::new(0),
        };
        db.init()?;
        Ok(db)
    }

    /// Opens `<data_dir>/oj_sync.db` in read-only mode if it already exists on disk.
    /// Returns `Ok(None)` without creating any directories or files when absent.
    pub fn open_read_only(data_dir: &Path) -> Result<Option<Self>> {
        Self::open_read_only_at(&Self::db_path(data_dir))
    }

    /// Opens an explicit SQLite cache file in read-only mode if it already exists on disk.
    /// Returns `Ok(None)` without creating any directories or files when absent.
    pub fn open_read_only_at(path: &Path) -> Result<Option<Self>> {
        if !path.is_file() {
            return Ok(None);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        Ok(Some(Self {
            conn,
            read_only: true,
            query_count: std::sync::atomic::AtomicU64::new(0),
        }))
    }

    /// Opens `<data_dir>/oj_sync.db` in read-only mode if it exists, or returns an empty
    /// in-memory `SyncDb` without creating any directories or files on disk.
    pub fn open_read_only_or_empty(data_dir: &Path) -> Result<Self> {
        match Self::open_read_only(data_dir)? {
            Some(db) => Ok(db),
            None => {
                let mut db = Self::open_in_memory()?;
                db.read_only = true;
                Ok(db)
            }
        }
    }

    /// Opens an in-memory SQLite cache (useful for tests).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let mut db = Self {
            conn,
            read_only: false,
            query_count: std::sync::atomic::AtomicU64::new(0),
        };
        db.init()?;
        Ok(db)
    }

    /// Number of SQLite read queries executed on this [`SyncDb`] handle since open.
    pub fn query_count(&self) -> u64 {
        self.query_count.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn record_query(&self) {
        self.query_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn init(&mut self) -> Result<()> {
        self.conn.busy_timeout(Duration::from_millis(5000))?;
        enable_wal_mode(&self.conn, Duration::from_millis(5000))?;
        self.conn.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = OFF;",
        )?;

        let version: i32 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;

        if version < SYNC_SCHEMA_VERSION {
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            if current < SYNC_SCHEMA_VERSION {
                tx.execute_batch(SCHEMA_SQL)?;
                tx.pragma_update(None, "user_version", SYNC_SCHEMA_VERSION)?;
                tx.commit()?;
            }
        }

        Ok(())
    }

    /// Upserts an account row and its rating history in a single transaction.
    /// Returns the number of rating history rows upserted.
    pub fn upsert_account(
        &mut self,
        platform: &str,
        account: &OjAccountSync,
        updated_at: &str,
    ) -> Result<usize> {
        let platform = platform.trim().to_ascii_lowercase();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO oj_accounts (platform, handle, rating, max_rating, rank, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(platform) DO UPDATE SET
                 handle = excluded.handle,
                 rating = excluded.rating,
                 max_rating = excluded.max_rating,
                 rank = excluded.rank,
                 updated_at = excluded.updated_at",
            params![
                platform,
                account.handle,
                account.rating,
                account.max_rating,
                account.rank,
                updated_at,
            ],
        )?;

        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO oj_rating_history
                    (platform, contest_id, contest_name, rating_before, rating_after, rank, at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(platform, contest_id) DO UPDATE SET
                    contest_name = excluded.contest_name,
                    rating_before = excluded.rating_before,
                    rating_after = excluded.rating_after,
                    rank = excluded.rank,
                    at = excluded.at",
            )?;
            for item in &account.rating_history {
                stmt.execute(params![
                    platform,
                    item.contest_id,
                    item.contest_name,
                    Some(item.rating_before),
                    item.rating_after,
                    item.rank,
                    item.at,
                ])?;
            }
        }

        tx.commit()?;
        Ok(account.rating_history.len())
    }

    /// Deletes all user-specific cached rows for `platform` (`oj_accounts`, `oj_rating_history`,
    /// `oj_submissions`, and `oj_summaries`) while preserving shared `oj_contests` and
    /// `oj_problem_meta`.
    pub fn purge_platform_user_data(&self, platform: &str) -> Result<()> {
        let p = platform.trim().to_ascii_lowercase();
        if p.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM oj_accounts WHERE LOWER(platform) = ?1",
            params![&p],
        )?;
        tx.execute(
            "DELETE FROM oj_rating_history WHERE LOWER(platform) = ?1",
            params![&p],
        )?;
        tx.execute(
            "DELETE FROM oj_submissions WHERE LOWER(platform) = ?1",
            params![&p],
        )?;
        tx.execute(
            "DELETE FROM oj_summaries WHERE LOWER(platform) = ?1",
            params![&p],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Upserts a lightweight summary row (from `syncSummary`).
    pub fn upsert_summary(
        &mut self,
        platform: &str,
        summary: &OjSummarySync,
        updated_at: &str,
    ) -> Result<()> {
        let platform = platform.trim().to_ascii_lowercase();
        let solved_keys_json = serde_json::to_string(&summary.solved_problem_keys)?;
        self.conn.execute(
            "INSERT INTO oj_summaries
                (platform, handle, solved_count, submission_count, solved_keys_json, rating, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(platform) DO UPDATE SET
                handle = excluded.handle,
                solved_count = excluded.solved_count,
                submission_count = excluded.submission_count,
                solved_keys_json = excluded.solved_keys_json,
                rating = excluded.rating,
                updated_at = excluded.updated_at",
            params![
                platform,
                summary.handle,
                summary.solved_count as i64,
                summary.submission_count.map(|v| v as i64),
                solved_keys_json,
                summary.rating,
                updated_at,
            ],
        )?;
        Ok(())
    }

    /// Upserts submissions and enriches `oj_problem_meta` in a single transaction.
    /// Returns the number of submissions processed.
    pub fn upsert_submissions(
        &mut self,
        platform: &str,
        submissions: &[OjSubmission],
        updated_at: &str,
    ) -> Result<usize> {
        if submissions.is_empty() {
            return Ok(0);
        }
        let platform = platform.trim().to_ascii_lowercase();
        let tx = self.conn.transaction()?;
        {
            let mut sub_stmt = tx.prepare_cached(
                "INSERT INTO oj_submissions
                    (platform, submission_id, handle, contest_id, problem_index, problem_key,
                     problem_title, problem_url, raw_rating, normalized_rating, tags_json,
                     verdict, language, submitted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT(platform, submission_id) DO UPDATE SET
                    handle = excluded.handle,
                    contest_id = excluded.contest_id,
                    problem_index = excluded.problem_index,
                    problem_key = excluded.problem_key,
                    problem_title = excluded.problem_title,
                    problem_url = excluded.problem_url,
                    raw_rating = excluded.raw_rating,
                    normalized_rating = excluded.normalized_rating,
                    tags_json = excluded.tags_json,
                    verdict = excluded.verdict,
                    language = excluded.language,
                    submitted_at = excluded.submitted_at",
            )?;

            let mut meta_stmt = tx.prepare_cached(
                "INSERT INTO oj_problem_meta
                    (platform, problem_key, title, url, raw_rating, normalized_rating, tags_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(platform, problem_key) DO UPDATE SET
                    title = COALESCE(NULLIF(excluded.title, ''), oj_problem_meta.title),
                    url = COALESCE(NULLIF(excluded.url, ''), oj_problem_meta.url),
                    raw_rating = COALESCE(excluded.raw_rating, oj_problem_meta.raw_rating),
                    normalized_rating = COALESCE(excluded.normalized_rating, oj_problem_meta.normalized_rating),
                    tags_json = CASE
                        WHEN excluded.tags_json != '[]' THEN excluded.tags_json
                        ELSE oj_problem_meta.tags_json
                    END,
                    updated_at = excluded.updated_at",
            )?;

            for sub in submissions {
                let raw_rating = sub
                    .raw_rating
                    .filter(|v| v.is_finite())
                    .map(|v| v.round() as i64);
                let tags_json = serde_json::to_string(&sub.tags)?;
                let title_opt =
                    (!sub.problem_title.trim().is_empty()).then(|| sub.problem_title.clone());

                sub_stmt.execute(params![
                    platform,
                    sub.submission_id,
                    sub.handle,
                    sub.contest_id,
                    sub.problem_index,
                    sub.problem_key,
                    title_opt,
                    sub.problem_url,
                    raw_rating,
                    sub.normalized_rating,
                    tags_json,
                    sub.verdict,
                    sub.language,
                    sub.submitted_at,
                ])?;

                if !sub.problem_key.trim().is_empty() {
                    meta_stmt.execute(params![
                        platform,
                        sub.problem_key,
                        title_opt,
                        sub.problem_url,
                        raw_rating,
                        sub.normalized_rating,
                        tags_json,
                        updated_at,
                    ])?;
                }
            }
        }
        tx.commit()?;
        Ok(submissions.len())
    }

    /// Upserts upcoming/recent contests for a platform in a single transaction.
    pub fn upsert_contests(
        &mut self,
        platform: &str,
        contests: &[OjContest],
        updated_at: &str,
    ) -> Result<usize> {
        let platform = platform.trim().to_ascii_lowercase();
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO oj_contests
                    (platform, contest_id, name, start_time, duration_sec, url, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(platform, contest_id) DO UPDATE SET
                    name = excluded.name,
                    start_time = excluded.start_time,
                    duration_sec = excluded.duration_sec,
                    url = excluded.url,
                    updated_at = excluded.updated_at",
            )?;
            for c in contests {
                stmt.execute(params![
                    platform,
                    c.contest_id,
                    c.name,
                    c.start_time,
                    c.duration_sec,
                    c.url,
                    updated_at,
                ])?;
            }
        }
        tx.commit()?;
        Ok(contests.len())
    }

    /// Upserts a single `oj_problem_meta` row.
    pub fn upsert_problem_meta(&mut self, meta: &CachedProblemMeta) -> Result<()> {
        let platform = meta.platform.trim().to_ascii_lowercase();
        let tags_json = serde_json::to_string(&meta.tags)?;
        self.conn.execute(
            "INSERT INTO oj_problem_meta
                (platform, problem_key, title, url, raw_rating, normalized_rating, tags_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(platform, problem_key) DO UPDATE SET
                title = COALESCE(NULLIF(excluded.title, ''), oj_problem_meta.title),
                url = COALESCE(NULLIF(excluded.url, ''), oj_problem_meta.url),
                raw_rating = COALESCE(excluded.raw_rating, oj_problem_meta.raw_rating),
                normalized_rating = COALESCE(excluded.normalized_rating, oj_problem_meta.normalized_rating),
                tags_json = CASE
                    WHEN excluded.tags_json != '[]' THEN excluded.tags_json
                    ELSE oj_problem_meta.tags_json
                END,
                updated_at = excluded.updated_at",
            params![
                platform,
                meta.problem_key,
                meta.title,
                meta.url,
                meta.raw_rating,
                meta.normalized_rating,
                tags_json,
                meta.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Checks both `oj_submissions` and `oj_summaries.solved_keys_json` (case-insensitive
    /// matching on platform and problem_key) for a single problem's external sources.
    pub fn get_problem_sync_status(
        &self,
        sources: &[ProblemSource],
    ) -> Result<SyncedProblemStatus> {
        Ok(self.get_problem_sync_status_with_ac_at(sources)?.0)
    }

    /// Like [`SyncDb::get_problem_sync_status`], also returning the latest AC submission
    /// timestamp (`submitted_at > 0`) found in `oj_submissions` for `sources`.
    pub fn get_problem_sync_status_with_ac_at(
        &self,
        sources: &[ProblemSource],
    ) -> Result<(SyncedProblemStatus, Option<i64>)> {
        if sources.is_empty() {
            return Ok((SyncedProblemStatus::default(), None));
        }

        let mut status = SyncedProblemStatus::default();
        let mut latest_ac_at: Option<i64> = None;
        let mut summary_cache: HashMap<String, HashSet<String>> = HashMap::new();

        let mut sub_stmt = self.conn.prepare_cached(
            "SELECT
                MAX(CASE WHEN UPPER(verdict) IN ('AC', 'OK') THEN 1 ELSE 0 END),
                COUNT(1),
                MAX(CASE WHEN UPPER(verdict) IN ('AC', 'OK') AND submitted_at > 0 THEN submitted_at ELSE NULL END)
             FROM oj_submissions
             WHERE LOWER(platform) = ?1 AND LOWER(problem_key) = ?2",
        )?;

        let mut sum_stmt = self.conn.prepare_cached(
            "SELECT solved_keys_json FROM oj_summaries WHERE LOWER(platform) = ?1",
        )?;

        for src in sources {
            let platform = src.platform.trim().to_ascii_lowercase();
            let key = src.id.trim().to_ascii_lowercase();
            if platform.is_empty() || key.is_empty() {
                continue;
            }

            self.record_query();
            let (has_ac, count, max_ac_at): (Option<i64>, i64, Option<i64>) = sub_stmt
                .query_row(params![&platform, &key], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?;
            if has_ac.unwrap_or(0) > 0 {
                status.ac = true;
                status.attempted = true;
                if let Some(ts) = max_ac_at {
                    latest_ac_at = Some(latest_ac_at.map_or(ts, |prev| prev.max(ts)));
                }
            } else if count > 0 {
                status.attempted = true;
            }

            if !status.ac {
                if !summary_cache.contains_key(&platform) {
                    self.record_query();
                    let mut set = HashSet::new();
                    let mut rows = sum_stmt.query(params![&platform])?;
                    while let Some(row) = rows.next()? {
                        let json_str: String = row.get(0)?;
                        if let Ok(keys) = serde_json::from_str::<Vec<String>>(&json_str) {
                            for k in keys {
                                let norm = k.trim().to_ascii_lowercase();
                                if !norm.is_empty() {
                                    set.insert(norm);
                                }
                            }
                        }
                    }
                    summary_cache.insert(platform.clone(), set);
                }

                if summary_cache
                    .get(&platform)
                    .is_some_and(|keys| keys.contains(&key))
                {
                    status.ac = true;
                    status.attempted = true;
                }
            }
        }

        Ok((status, latest_ac_at))
    }

    /// Fast batch lookup of synced status for many problems (for the library view).
    pub fn get_problems_sync_statuses(
        &self,
        items: &[(&str, &[ProblemSource])],
    ) -> Result<BTreeMap<String, SyncedProblemStatus>> {
        let mut out = BTreeMap::new();
        if items.is_empty() {
            return Ok(out);
        }

        let any_sources = items.iter().any(|(_, srcs)| !srcs.is_empty());
        if !any_sources {
            for (id, _) in items {
                out.insert((*id).to_string(), SyncedProblemStatus::default());
            }
            return Ok(out);
        }

        // Single pass over oj_submissions grouped by (lower(platform), lower(problem_key)).
        let mut sub_index: HashMap<(String, String), SyncedProblemStatus> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT
                    LOWER(platform),
                    LOWER(problem_key),
                    MAX(CASE WHEN UPPER(verdict) IN ('AC', 'OK') THEN 1 ELSE 0 END)
                 FROM oj_submissions
                 GROUP BY LOWER(platform), LOWER(problem_key)",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let platform: String = row.get(0)?;
                let key: String = row.get(1)?;
                let ac: i64 = row.get(2)?;
                sub_index.insert(
                    (platform, key),
                    SyncedProblemStatus {
                        ac: ac > 0,
                        attempted: true,
                    },
                );
            }
        }

        // Merge oj_summaries.solved_keys_json.
        {
            let mut stmt = self
                .conn
                .prepare("SELECT LOWER(platform), solved_keys_json FROM oj_summaries")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let platform: String = row.get(0)?;
                let json_str: String = row.get(1)?;
                if let Ok(keys) = serde_json::from_str::<Vec<String>>(&json_str) {
                    for k in keys {
                        let norm = k.trim().to_ascii_lowercase();
                        if !norm.is_empty() {
                            sub_index.insert(
                                (platform.clone(), norm),
                                SyncedProblemStatus {
                                    ac: true,
                                    attempted: true,
                                },
                            );
                        }
                    }
                }
            }
        }

        for (problem_id, sources) in items {
            let mut combined = SyncedProblemStatus::default();
            for src in *sources {
                let platform = src.platform.trim().to_ascii_lowercase();
                let key = src.id.trim().to_ascii_lowercase();
                if platform.is_empty() || key.is_empty() {
                    continue;
                }
                if let Some(st) = sub_index.get(&(platform, key)) {
                    combined.ac |= st.ac;
                    combined.attempted |= st.attempted;
                    if combined.ac {
                        break;
                    }
                }
            }
            out.insert((*problem_id).to_string(), combined);
        }

        Ok(out)
    }

    /// Looks up cached metadata for `(platform, problem_key)` in `oj_problem_meta`,
    /// falling back to the latest `oj_submissions` row if not present.
    pub fn lookup_problem_meta(
        &self,
        platform: &str,
        problem_key: &str,
    ) -> Result<Option<CachedProblemMeta>> {
        let p = platform.trim().to_ascii_lowercase();
        let k = problem_key.trim().to_ascii_lowercase();
        if p.is_empty() || k.is_empty() {
            return Ok(None);
        }

        self.record_query();
        let meta_row: Option<CachedProblemMeta> = self
            .conn
            .query_row(
                "SELECT platform, problem_key, title, url, raw_rating, normalized_rating, tags_json, updated_at
                 FROM oj_problem_meta
                 WHERE LOWER(platform) = ?1 AND LOWER(problem_key) = ?2
                 LIMIT 1",
                params![&p, &k],
                |row| {
                    let tags_json: String = row.get(6)?;
                    let tags = serde_json::from_str(&tags_json).unwrap_or_default();
                    Ok(CachedProblemMeta {
                        platform: row.get(0)?,
                        problem_key: row.get(1)?,
                        title: row.get(2)?,
                        url: row.get(3)?,
                        raw_rating: row.get(4)?,
                        normalized_rating: row.get(5)?,
                        tags,
                        updated_at: row.get(7)?,
                    })
                },
            )
            .optional()?;

        if meta_row.is_some() {
            return Ok(meta_row);
        }

        self.record_query();
        let sub_row: Option<CachedProblemMeta> = self
            .conn
            .query_row(
                "SELECT platform, problem_key, problem_title, problem_url, raw_rating, normalized_rating, tags_json, submitted_at
                 FROM oj_submissions
                 WHERE LOWER(platform) = ?1 AND LOWER(problem_key) = ?2
                 ORDER BY submitted_at DESC
                 LIMIT 1",
                params![&p, &k],
                |row| {
                    let tags_json: String = row.get(6)?;
                    let tags = serde_json::from_str(&tags_json).unwrap_or_default();
                    let submitted_at: i64 = row.get(7)?;
                    Ok(CachedProblemMeta {
                        platform: row.get(0)?,
                        problem_key: row.get(1)?,
                        title: row.get(2)?,
                        url: row.get(3)?,
                        raw_rating: row.get(4)?,
                        normalized_rating: row.get(5)?,
                        tags,
                        updated_at: crate::unix_secs_to_rfc3339_utc(submitted_at),
                    })
                },
            )
            .optional()?;

        Ok(sub_row)
    }

    /// Loads all rows from `oj_problem_meta` in a single query, keyed by
    /// `(platform.trim().to_ascii_lowercase(), problem_key.trim().to_ascii_lowercase())`.
    pub fn list_all_problem_meta(&self) -> Result<HashMap<(String, String), CachedProblemMeta>> {
        self.record_query();
        let mut stmt = self.conn.prepare(
            "SELECT platform, problem_key, title, url, raw_rating, normalized_rating, tags_json, updated_at
             FROM oj_problem_meta",
        )?;
        let rows = stmt.query_map([], |row| {
            let tags_json: String = row.get(6)?;
            let tags = serde_json::from_str(&tags_json).unwrap_or_default();
            Ok(CachedProblemMeta {
                platform: row.get(0)?,
                problem_key: row.get(1)?,
                title: row.get(2)?,
                url: row.get(3)?,
                raw_rating: row.get(4)?,
                normalized_rating: row.get(5)?,
                tags,
                updated_at: row.get(7)?,
            })
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let meta = row?;
            let p = meta.platform.trim().to_ascii_lowercase();
            let k = meta.problem_key.trim().to_ascii_lowercase();
            if !p.is_empty() && !k.is_empty() {
                out.entry((p, k)).or_insert(meta);
            }
        }
        Ok(out)
    }

    pub fn list_accounts(&self) -> Result<Vec<CachedAccount>> {
        let mut stmt = self.conn.prepare(
            "SELECT platform, handle, rating, max_rating, rank, updated_at
             FROM oj_accounts
             ORDER BY platform ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(CachedAccount {
                platform: row.get(0)?,
                handle: row.get(1)?,
                rating: row.get(2)?,
                max_rating: row.get(3)?,
                rank: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_rating_history(&self, platform: Option<&str>) -> Result<Vec<CachedRatingChange>> {
        let mut out = Vec::new();
        if let Some(p) = platform {
            let p_lower = p.trim().to_ascii_lowercase();
            let mut stmt = self.conn.prepare(
                "SELECT platform, contest_id, contest_name, rating_before, rating_after, rank, at
                 FROM oj_rating_history
                 WHERE LOWER(platform) = ?1
                 ORDER BY at ASC, contest_id ASC",
            )?;
            let rows = stmt.query_map(params![p_lower], map_rating_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT platform, contest_id, contest_name, rating_before, rating_after, rank, at
                 FROM oj_rating_history
                 ORDER BY at ASC, platform ASC, contest_id ASC",
            )?;
            let rows = stmt.query_map([], map_rating_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn list_summaries(&self) -> Result<Vec<CachedSummary>> {
        self.record_query();
        let mut stmt = self.conn.prepare(
            "SELECT platform, handle, solved_count, submission_count, solved_keys_json, rating, updated_at
             FROM oj_summaries
             ORDER BY platform ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let solved_count: i64 = row.get(2)?;
            let submission_count: Option<i64> = row.get(3)?;
            let solved_keys_json: String = row.get(4)?;
            let solved_keys = serde_json::from_str(&solved_keys_json).unwrap_or_default();
            Ok(CachedSummary {
                platform: row.get(0)?,
                handle: row.get(1)?,
                solved_count: solved_count.max(0) as u64,
                submission_count: submission_count.map(|v| v.max(0) as u64),
                solved_keys,
                rating: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_contests(&self) -> Result<Vec<CachedContest>> {
        self.record_query();
        let mut stmt = self.conn.prepare(
            "SELECT platform, contest_id, name, start_time, duration_sec, url, updated_at
             FROM oj_contests
             ORDER BY start_time ASC, platform ASC, contest_id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(CachedContest {
                platform: row.get(0)?,
                contest_id: row.get(1)?,
                name: row.get(2)?,
                start_time: row.get(3)?,
                duration_sec: row.get(4)?,
                url: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_submissions(&self, platform: Option<&str>) -> Result<Vec<CachedSubmission>> {
        self.record_query();
        let mut out = Vec::new();
        if let Some(p) = platform {
            let p_lower = p.trim().to_ascii_lowercase();
            let mut stmt = self.conn.prepare(
                "SELECT platform, submission_id, handle, contest_id, problem_index, problem_key,
                        problem_title, problem_url, raw_rating, normalized_rating, tags_json,
                        verdict, language, submitted_at
                 FROM oj_submissions
                 WHERE LOWER(platform) = ?1
                 ORDER BY submitted_at DESC, submission_id DESC",
            )?;
            let rows = stmt.query_map(params![p_lower], map_submission_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT platform, submission_id, handle, contest_id, problem_index, problem_key,
                        problem_title, problem_url, raw_rating, normalized_rating, tags_json,
                        verdict, language, submitted_at
                 FROM oj_submissions
                 ORDER BY submitted_at DESC, platform ASC, submission_id DESC",
            )?;
            let rows = stmt.query_map([], map_submission_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Queries `oj_submissions` with optional SQLite-side filtering (`platform`, `problem_key`,
    /// `verdict`) and optional pagination (`limit`, `offset`), returning `(page_rows, total_count)`.
    ///
    /// Rows are ordered by `submitted_at DESC, platform ASC, problem_key ASC, submission_id DESC`.
    pub fn query_submissions_page(
        &self,
        platform: Option<&str>,
        problem_key: Option<&str>,
        verdict: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<(Vec<CachedSubmission>, usize)> {
        let (where_clause, filter_params) =
            build_submissions_where_clause(platform, problem_key, verdict);
        let has_problem_key = problem_key.map(str::trim).is_some_and(|s| !s.is_empty());

        let paginated = limit.is_some() || offset.is_some();
        if paginated {
            let count_sql = format!("SELECT COUNT(*) FROM oj_submissions{where_clause}");
            let total_i64: i64 =
                self.conn
                    .query_row(&count_sql, params_from_iter(filter_params.iter()), |row| {
                        row.get(0)
                    })?;
            let total = total_i64.max(0) as usize;
            let eff_offset = offset.unwrap_or(0);
            if total == 0 || limit == Some(0) || eff_offset >= total {
                return Ok((Vec::new(), total));
            }

            let (select_sql, select_params) = build_submissions_select_sql(
                &where_clause,
                &filter_params,
                has_problem_key,
                limit,
                offset,
            );
            let mut stmt = self.conn.prepare(&select_sql)?;
            let rows =
                stmt.query_map(params_from_iter(select_params.iter()), map_submission_row)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok((out, total))
        } else {
            let (select_sql, select_params) = build_submissions_select_sql(
                &where_clause,
                &filter_params,
                has_problem_key,
                None,
                None,
            );
            let mut stmt = self.conn.prepare(&select_sql)?;
            let rows =
                stmt.query_map(params_from_iter(select_params.iter()), map_submission_row)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            let total = out.len();
            Ok((out, total))
        }
    }

    /// Checks which `(platform, problem_key)` pairs have at least one AC/OK submission in
    /// `oj_submissions`, using `idx_oj_submissions_lower_pk` without reading `tags_json`.
    ///
    /// Returned keys are normalized to trimmed ASCII lowercase `(platform, problem_key)`.
    pub fn find_ac_problems(&self, keys: &[(String, String)]) -> Result<HashSet<(String, String)>> {
        let mut solved = HashSet::new();
        if keys.is_empty() {
            return Ok(solved);
        }

        let mut seen = HashSet::with_capacity(keys.len());
        let mut stmt = self.conn.prepare_cached(
            "SELECT 1
             FROM oj_submissions
             WHERE LOWER(platform) = ?1
               AND LOWER(problem_key) = ?2
               AND UPPER(TRIM(verdict)) IN ('AC', 'OK')
             LIMIT 1",
        )?;

        for (platform, problem_key) in keys {
            let p = platform.trim().to_ascii_lowercase();
            let k = problem_key.trim().to_ascii_lowercase();
            if p.is_empty() || k.is_empty() {
                continue;
            }
            let pair = (p, k);
            if !seen.insert(pair.clone()) {
                continue;
            }
            let found: Option<i64> = stmt
                .query_row(params![&pair.0, &pair.1], |row| row.get(0))
                .optional()?;
            if found.is_some() {
                solved.insert(pair);
            }
        }

        Ok(solved)
    }

    #[cfg(test)]
    pub(crate) fn explain_submissions_page_plan(
        &self,
        platform: Option<&str>,
        problem_key: Option<&str>,
        verdict: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<Vec<String>> {
        let (where_clause, filter_params) =
            build_submissions_where_clause(platform, problem_key, verdict);
        let has_problem_key = problem_key.map(str::trim).is_some_and(|s| !s.is_empty());
        let (select_sql, select_params) = build_submissions_select_sql(
            &where_clause,
            &filter_params,
            has_problem_key,
            limit,
            offset,
        );
        let explain_sql = format!("EXPLAIN QUERY PLAN {select_sql}");
        let mut stmt = self.conn.prepare(&explain_sql)?;
        let rows = stmt.query_map(params_from_iter(select_params.iter()), |row| {
            row.get::<_, String>(3)
        })?;
        let mut plan = Vec::new();
        for row in rows {
            plan.push(row?);
        }
        Ok(plan)
    }

    // ---- Training Achievement Seen Cursor (Phase 8, Spec §2.2 & §4.4) ------------------

    /// Returns `true` if `training_achievement_seen` already has at least one row for `workspace_key`.
    pub fn has_achievement_seen_records(&self, workspace_key: &str) -> Result<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(1) FROM training_achievement_seen WHERE workspace_key = ?1",
            params![workspace_key],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// Lists all seen achievement tiers for `workspace_key` as `achievement_id -> seen_tier`.
    pub fn list_achievement_seen(&self, workspace_key: &str) -> Result<HashMap<String, u8>> {
        let mut stmt = self.conn.prepare(
            "SELECT achievement_id, seen_tier
             FROM training_achievement_seen
             WHERE workspace_key = ?1",
        )?;
        let rows = stmt.query_map(params![workspace_key], |row| {
            let id: String = row.get(0)?;
            let tier: i64 = row.get(1)?;
            Ok((id, tier.clamp(0, u8::MAX as i64) as u8))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, tier) = row?;
            out.insert(id, tier);
        }
        Ok(out)
    }

    /// Evaluates unread/newly-unlocked achievements against `training_achievement_seen`.
    ///
    /// - **First-init zero-bombardment** (Spec §4.4): if `workspace_key` has zero rows in
    ///   `training_achievement_seen`, silently seeds all `(achievement_id, current_tier)` rows
    ///   at their current tier and returns an empty list.
    /// - **Subsequent checks**: returns all `(achievement_id, current_tier)` where
    ///   `current_tier > seen_tier`, without advancing the cursor (call
    ///   [`Self::mark_achievements_seen`] when the user views or dismisses the notification).
    pub fn check_or_seed_achievement_seen(
        &self,
        workspace_key: &str,
        current_tiers: &[(String, u8)],
        now_unix: i64,
    ) -> Result<Vec<(String, u8)>> {
        if !self.has_achievement_seen_records(workspace_key)? {
            if self.read_only {
                return Ok(Vec::new());
            }
            self.mark_achievements_seen(workspace_key, current_tiers, now_unix)?;
            return Ok(Vec::new());
        }
        let seen = self.list_achievement_seen(workspace_key)?;
        let mut newly_unlocked = Vec::new();
        for (id, current_tier) in current_tiers {
            let seen_tier = seen.get(id).copied().unwrap_or(0);
            if *current_tier > seen_tier {
                newly_unlocked.push((id.clone(), *current_tier));
            }
        }
        Ok(newly_unlocked)
    }

    /// Marks `(achievement_id, tier)` entries as seen for `workspace_key` (monotonic: never lowers `seen_tier`).
    pub fn mark_achievements_seen(
        &self,
        workspace_key: &str,
        achievements: &[(String, u8)],
        now_unix: i64,
    ) -> Result<usize> {
        if achievements.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO training_achievement_seen
                    (workspace_key, achievement_id, seen_tier, notified_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(workspace_key, achievement_id) DO UPDATE SET
                    seen_tier = MAX(training_achievement_seen.seen_tier, excluded.seen_tier),
                    notified_at = excluded.notified_at",
            )?;
            for (id, tier) in achievements {
                stmt.execute(params![workspace_key, id, i64::from(*tier), now_unix])?;
            }
        }
        tx.commit()?;
        Ok(achievements.len())
    }
}

fn map_rating_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CachedRatingChange> {
    Ok(CachedRatingChange {
        platform: row.get(0)?,
        contest_id: row.get(1)?,
        contest_name: row.get(2)?,
        rating_before: row.get(3)?,
        rating_after: row.get(4)?,
        rank: row.get(5)?,
        at: row.get(6)?,
    })
}

fn map_submission_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CachedSubmission> {
    let tags_json: String = row.get(10)?;
    let tags = serde_json::from_str(&tags_json).unwrap_or_default();
    Ok(CachedSubmission {
        platform: row.get(0)?,
        submission_id: row.get(1)?,
        handle: row.get(2)?,
        contest_id: row.get(3)?,
        problem_index: row.get(4)?,
        problem_key: row.get(5)?,
        problem_title: row.get(6)?,
        problem_url: row.get(7)?,
        raw_rating: row.get(8)?,
        normalized_rating: row.get(9)?,
        tags,
        verdict: row.get(11)?,
        language: row.get(12)?,
        submitted_at: row.get(13)?,
    })
}

fn build_submissions_where_clause(
    platform: Option<&str>,
    problem_key: Option<&str>,
    verdict: Option<&str>,
) -> (String, Vec<Value>) {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<Value> = Vec::new();

    if let Some(p) = platform.map(str::trim).filter(|s| !s.is_empty()) {
        params.push(Value::Text(p.to_ascii_lowercase()));
        clauses.push(format!("LOWER(platform) = ?{}", params.len()));
    }
    if let Some(k) = problem_key.map(str::trim).filter(|s| !s.is_empty()) {
        params.push(Value::Text(k.to_ascii_lowercase()));
        clauses.push(format!("LOWER(problem_key) = ?{}", params.len()));
    }
    if let Some(v) = verdict.map(str::trim).filter(|s| !s.is_empty()) {
        if v.eq_ignore_ascii_case("AC") || v.eq_ignore_ascii_case("OK") {
            clauses.push("UPPER(TRIM(verdict)) IN ('AC', 'OK')".to_string());
        } else {
            params.push(Value::Text(v.to_ascii_uppercase()));
            clauses.push(format!("UPPER(TRIM(verdict)) = ?{}", params.len()));
        }
    }

    let where_clause = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    (where_clause, params)
}

fn build_submissions_select_sql(
    where_clause: &str,
    filter_params: &[Value],
    has_problem_key: bool,
    limit: Option<usize>,
    offset: Option<usize>,
) -> (String, Vec<Value>) {
    let mut params = filter_params.to_vec();
    // When filtering by `problem_key`, disqualify `idx_oj_submissions_platform_time` from
    // satisfying `ORDER BY submitted_at DESC` so SQLite seeks `idx_oj_submissions_lower_pk`
    // directly instead of scanning all submissions for the platform.
    let order_time = if has_problem_key {
        "+submitted_at DESC"
    } else {
        "submitted_at DESC"
    };
    let mut sql = format!(
        "SELECT platform, submission_id, handle, contest_id, problem_index, problem_key,
                problem_title, problem_url, raw_rating, normalized_rating, tags_json,
                verdict, language, submitted_at
         FROM oj_submissions{where_clause}
         ORDER BY {order_time}, platform ASC, problem_key ASC, submission_id DESC"
    );

    match (limit, offset) {
        (Some(lim), Some(off)) => {
            params.push(Value::Integer(lim.min(i64::MAX as usize) as i64));
            let lim_idx = params.len();
            params.push(Value::Integer(off.min(i64::MAX as usize) as i64));
            let off_idx = params.len();
            sql.push_str(&format!(" LIMIT ?{lim_idx} OFFSET ?{off_idx}"));
        }
        (Some(lim), None) => {
            params.push(Value::Integer(lim.min(i64::MAX as usize) as i64));
            let lim_idx = params.len();
            sql.push_str(&format!(" LIMIT ?{lim_idx}"));
        }
        (None, Some(off)) => {
            params.push(Value::Integer(off.min(i64::MAX as usize) as i64));
            let off_idx = params.len();
            sql.push_str(&format!(" LIMIT -1 OFFSET ?{off_idx}"));
        }
        (None, None) => {}
    }

    (sql, params)
}

/// Switches `conn` to WAL mode, retrying on immediate `SQLITE_BUSY`/`SQLITE_LOCKED` errors.
///
/// On a fresh database (rollback journal mode), concurrent `PRAGMA journal_mode = WAL` calls can
/// collide on the SHARED->EXCLUSIVE upgrade; SQLite breaks that deadlock by returning `SQLITE_BUSY`
/// immediately without invoking `busy_timeout`.
fn enable_wal_mode(conn: &Connection, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    let mut backoff = Duration::from_millis(5);
    loop {
        match conn.execute_batch("PRAGMA journal_mode = WAL;") {
            Ok(()) => return Ok(()),
            Err(rusqlite::Error::SqliteFailure(err, _))
                if matches!(
                    err.code,
                    ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked
                ) && Instant::now() < deadline =>
            {
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_millis(50));
            }
            Err(err) => return Err(err.into()),
        }
    }
}

#[cfg(test)]
mod read_only_tests {
    use super::*;

    #[test]
    fn open_read_only_does_not_create_missing_db_and_reads_existing_db() {
        let dir = tempfile::tempdir().unwrap();
        let clean_data = dir.path().join("clean_data");
        assert!(!clean_data.exists());

        // Missing DB returns Ok(None) and creates neither directory nor oj_sync.db.
        assert!(SyncDb::open_read_only(&clean_data).unwrap().is_none());
        assert!(!clean_data.exists());
        assert!(!SyncDb::db_path(&clean_data).exists());

        // open_read_only_or_empty returns a usable empty DB without touching disk.
        let empty = SyncDb::open_read_only_or_empty(&clean_data).unwrap();
        assert!(empty.list_accounts().unwrap().is_empty());
        assert!(!clean_data.exists());
        assert!(!SyncDb::db_path(&clean_data).exists());

        // Once created via writable open, open_read_only opens it in read-only mode.
        let writable = SyncDb::open(&clean_data).unwrap();
        drop(writable);
        assert!(SyncDb::db_path(&clean_data).is_file());
        let ro = SyncDb::open_read_only(&clean_data)
            .unwrap()
            .expect("existing db should open read-only");
        assert!(ro.list_accounts().unwrap().is_empty());
    }

    #[test]
    fn concurrent_sync_db_open_at_on_fresh_db_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DB_FILENAME);

        let threads = 12usize;
        let barrier = std::sync::Barrier::new(threads);

        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                let b = &barrier;
                let path = &db_path;
                handles.push(s.spawn(move || {
                    b.wait();
                    let db =
                        SyncDb::open_at(path).expect("concurrent SyncDb::open_at should succeed");
                    let version: i32 = db
                        .conn
                        .query_row("PRAGMA user_version", [], |row| row.get(0))
                        .unwrap();
                    assert_eq!(version, SYNC_SCHEMA_VERSION);
                    assert!(db.list_accounts().unwrap().is_empty());
                }));
            }
            for h in handles {
                h.join().unwrap();
            }
        });

        let db = SyncDb::open_at(&db_path).unwrap();
        let version: i32 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SYNC_SCHEMA_VERSION);
    }
}
