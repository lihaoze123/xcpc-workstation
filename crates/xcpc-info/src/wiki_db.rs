use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior, params};

use crate::error::Result;
use crate::wiki_model::{
    TaslAttribution, WIKI_EXCERPT_MAX_CHARS, WikiCodeBlock, WikiLayoutFlavor, WikiMathDiagnostic,
    WikiMathFormula, WikiNavNode, WikiPack, WikiPackKind, WikiSearchHit, WikiSectionMeta,
};
use crate::wiki_parser::ParsedWikiChunk;

pub const WIKI_INDEX_DB_FILENAME: &str = "wiki_index.db";
/// Bumped whenever the parser's stored output (`rendered_md`, chunks) changes shape: an upgrade
/// clears stored stat/hash fingerprints so the next sync parses every page again. The index is
/// rebuildable; mounted packs are kept.
pub const WIKI_INDEX_SCHEMA_VERSION: i32 = 2;

const WIKI_INDEX_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS wiki_packs (
    pack_id                  TEXT PRIMARY KEY,
    name                     TEXT NOT NULL,
    kind                     TEXT NOT NULL,
    layout_flavor            TEXT NOT NULL,
    root_path                TEXT NOT NULL,
    docs_dir                 TEXT NOT NULL DEFAULT 'docs',
    snippets_base_paths_json TEXT NOT NULL DEFAULT '[]',
    plugin_id                TEXT,
    version                  TEXT,
    upstream_repo            TEXT,
    license                  TEXT,
    attribution_json         TEXT,
    copyright                TEXT,
    nav_json                 TEXT NOT NULL DEFAULT '[]',
    last_synced_at           INTEGER,
    created_at               INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS pack_files (
    pack_id               TEXT NOT NULL REFERENCES wiki_packs(pack_id) ON DELETE CASCADE,
    rel_path              TEXT NOT NULL,
    mtime_ns              INTEGER NOT NULL,
    byte_size             INTEGER NOT NULL,
    content_sha256        TEXT NOT NULL,
    doc_uid               TEXT NOT NULL,
    title                 TEXT NOT NULL,
    tags_json             TEXT NOT NULL DEFAULT '[]',
    prerequisites_json    TEXT NOT NULL DEFAULT '[]',
    rendered_md           TEXT NOT NULL DEFAULT '',
    code_blocks_json      TEXT NOT NULL DEFAULT '[]',
    math_formulas_json    TEXT NOT NULL DEFAULT '[]',
    math_diagnostics_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (pack_id, rel_path)
);
CREATE INDEX IF NOT EXISTS idx_pack_files_uid ON pack_files(doc_uid);
CREATE INDEX IF NOT EXISTS idx_pack_files_title ON pack_files(pack_id, title);

CREATE TABLE IF NOT EXISTS wiki_chunks (
    id                    INTEGER PRIMARY KEY,
    pack_id               TEXT NOT NULL REFERENCES wiki_packs(pack_id) ON DELETE CASCADE,
    doc_uid               TEXT NOT NULL,
    rel_path              TEXT NOT NULL,
    section_id            TEXT NOT NULL,
    heading               TEXT NOT NULL,
    level                 INTEGER NOT NULL DEFAULT 2,
    heading_path          TEXT NOT NULL,
    anchor                TEXT NOT NULL,
    parent_intro_chunk_id INTEGER,
    body                  TEXT NOT NULL DEFAULT '',
    body_md               TEXT NOT NULL DEFAULT '',
    code                  TEXT NOT NULL DEFAULT '',
    code_languages_json   TEXT NOT NULL DEFAULT '[]',
    est_tokens            INTEGER NOT NULL DEFAULT 0,
    short_tokens          TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_wiki_chunks_doc ON wiki_chunks(doc_uid, id);
CREATE INDEX IF NOT EXISTS idx_wiki_chunks_pack_path ON wiki_chunks(pack_id, rel_path);
CREATE INDEX IF NOT EXISTS idx_wiki_chunks_heading ON wiki_chunks(heading);

CREATE TABLE IF NOT EXISTS snippet_deps (
    pack_id           TEXT NOT NULL REFERENCES wiki_packs(pack_id) ON DELETE CASCADE,
    target_rel_path   TEXT NOT NULL,
    consumer_doc_path TEXT NOT NULL,
    target_sha256     TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (pack_id, target_rel_path, consumer_doc_path)
);
CREATE INDEX IF NOT EXISTS idx_snippet_deps_target ON snippet_deps(pack_id, target_rel_path);

CREATE TABLE IF NOT EXISTS algo_aliases (
    alias     TEXT PRIMARY KEY,
    canonical TEXT NOT NULL,
    builtin   INTEGER NOT NULL DEFAULT 1
);

CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts_trigram USING fts5(
    heading,
    body,
    code,
    content='wiki_chunks',
    content_rowid='id',
    tokenize='trigram'
);

CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts_short USING fts5(
    tokens,
    content='',
    tokenize='unicode61'
);
"#;

/// Built-in competitive programming alias dictionary (`alias -> canonical`).
pub const BUILTIN_ALGO_ALIASES: &[(&str, &str)] = &[
    ("dp", "动态规划"),
    ("ac", "AC自动机"),
    ("acam", "AC自动机"),
    ("bit", "树状数组"),
    ("fenwick", "树状数组"),
    ("sam", "后缀自动机"),
    ("sa", "后缀数组"),
    ("pam", "回文自动机"),
    ("主席树", "可持久化线段树"),
    ("hjt", "可持久化线段树"),
    ("莫队", "莫队算法"),
    ("mo", "莫队算法"),
    ("kmp", "KMP"),
    ("fft", "快速傅里叶变换"),
    ("ntt", "快速数论变换"),
    ("cdq", "CDQ分治"),
    ("lct", "Link Cut Tree"),
    ("dinic", "最大流"),
    ("tarjan", "强连通分量"),
    ("scc", "强连通分量"),
    ("lca", "最近公共祖先"),
    ("dsu", "并查集"),
    ("mst", "最小生成树"),
    ("st", "ST表"),
    ("spfa", "最短路"),
    ("dijkstra", "最短路"),
    ("floyd", "最短路"),
    ("segtree", "线段树"),
    ("treap", "平衡树"),
    ("splay", "平衡树"),
    ("hld", "树链剖分"),
    ("odt", "珂朵莉树"),
    ("2sat", "2-SAT"),
    ("crt", "中国剩余定理"),
    ("bsgs", "大步小步"),
    ("exgcd", "扩展欧几里得"),
    ("manacher", "马拉车"),
    ("trie", "字典树"),
    ("mcmf", "费用流"),
    ("cht", "斜率优化"),
    ("dlx", "舞蹈链"),
];

/// Cached file stat + hash metadata stored in `pack_files`.
#[derive(Debug, Clone)]
pub struct StoredPackFileMeta {
    pub rel_path: String,
    pub mtime_ns: i64,
    pub byte_size: i64,
    pub content_sha256: String,
    pub doc_uid: String,
    pub title: String,
}

/// Full cached file record retrieved from `pack_files`.
#[derive(Debug, Clone)]
pub struct StoredPackFileFull {
    pub pack_id: String,
    pub rel_path: String,
    pub doc_uid: String,
    pub title: String,
    pub tags: Vec<String>,
    pub prerequisites: Vec<String>,
    pub rendered_md: String,
    pub code_blocks: Vec<WikiCodeBlock>,
    pub math_formulas: Vec<WikiMathFormula>,
    pub math_diagnostics: Vec<WikiMathDiagnostic>,
}

/// Stored chunk record retrieved from `wiki_chunks`.
#[derive(Debug, Clone)]
pub struct StoredWikiChunk {
    pub id: i64,
    pub pack_id: String,
    pub doc_uid: String,
    pub rel_path: String,
    pub section_id: String,
    pub heading: String,
    pub level: u8,
    pub heading_path: String,
    pub anchor: String,
    pub parent_intro_chunk_id: Option<i64>,
    pub body: String,
    pub body_md: String,
    pub code_languages: Vec<String>,
    pub est_tokens: usize,
}

/// Owned payload for replacing a single document inside `replace_documents_batch`.
#[derive(Debug, Clone)]
pub struct WikiDocumentUpsert {
    pub rel_path: String,
    pub mtime_ns: i64,
    pub byte_size: i64,
    pub content_sha256: String,
    pub doc_uid: String,
    pub title: String,
    pub tags: Vec<String>,
    pub prerequisites: Vec<String>,
    pub rendered_md: String,
    pub code_blocks: Vec<WikiCodeBlock>,
    pub math_formulas: Vec<WikiMathFormula>,
    pub math_diagnostics: Vec<WikiMathDiagnostic>,
    pub chunks: Vec<ParsedWikiChunk>,
    pub snippet_deps: Vec<(String, String)>,
}

/// Rebuildable read-only index database (`<dataDir>/wiki_index.db`).
pub struct WikiIndexDb {
    conn: Connection,
}

impl WikiIndexDb {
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

    /// Opens an existing `wiki_index.db` in SQLite read-only mode without creating directories or files.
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

    fn init(&mut self) -> Result<()> {
        self.conn.busy_timeout(Duration::from_millis(5000))?;
        enable_wal_mode(&self.conn, Duration::from_millis(5000))?;
        self.conn.execute_batch("PRAGMA foreign_keys = ON;")?;

        let version: i32 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;

        if version < WIKI_INDEX_SCHEMA_VERSION {
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            if current < WIKI_INDEX_SCHEMA_VERSION {
                tx.execute_batch(WIKI_INDEX_V1_SQL)?;
                if (1..2).contains(&current) {
                    // v2: admonitions/tabs as structural markers, blocked images as placeholders.
                    tx.execute(
                        "UPDATE pack_files SET mtime_ns = 0, content_sha256 = ''",
                        [],
                    )?;
                }
                for &(alias, canonical) in BUILTIN_ALGO_ALIASES {
                    tx.execute(
                        "INSERT OR IGNORE INTO algo_aliases (alias, canonical, builtin) VALUES (?1, ?2, 1)",
                        params![alias.to_lowercase(), canonical],
                    )?;
                }
                tx.pragma_update(None, "user_version", WIKI_INDEX_SCHEMA_VERSION)?;
                tx.commit()?;
            }
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Packs CRUD
    // -----------------------------------------------------------------------

    pub fn upsert_pack(&self, pack: &WikiPack, nav: &[WikiNavNode]) -> Result<()> {
        let snippets_json = serde_json::to_string(&pack.snippets_base_paths)?;
        let attr_json = pack
            .attribution
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let nav_json = serde_json::to_string(nav)?;
        self.conn.execute(
            r#"
            INSERT INTO wiki_packs (
                pack_id, name, kind, layout_flavor, root_path, docs_dir,
                snippets_base_paths_json, plugin_id, version, upstream_repo,
                license, attribution_json, copyright, nav_json, last_synced_at, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
            ON CONFLICT(pack_id) DO UPDATE SET
                name = excluded.name,
                kind = excluded.kind,
                layout_flavor = excluded.layout_flavor,
                root_path = excluded.root_path,
                docs_dir = excluded.docs_dir,
                snippets_base_paths_json = excluded.snippets_base_paths_json,
                plugin_id = excluded.plugin_id,
                version = excluded.version,
                upstream_repo = excluded.upstream_repo,
                license = excluded.license,
                attribution_json = excluded.attribution_json,
                copyright = excluded.copyright,
                nav_json = excluded.nav_json,
                last_synced_at = COALESCE(excluded.last_synced_at, wiki_packs.last_synced_at)
            "#,
            params![
                pack.pack_id,
                pack.name,
                pack.kind.as_str(),
                pack.layout_flavor.as_str(),
                pack.root_path,
                pack.docs_dir,
                snippets_json,
                pack.plugin_id,
                pack.version,
                pack.upstream_repo,
                pack.license,
                attr_json,
                pack.copyright,
                nav_json,
                pack.last_synced_at,
                pack.created_at,
            ],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_pack_sync_meta(
        &self,
        pack_id: &str,
        layout_flavor: WikiLayoutFlavor,
        docs_dir: &str,
        snippets_base_paths: &[String],
        nav: &[WikiNavNode],
        copyright: Option<&str>,
        repo_url: Option<&str>,
        synced_at: i64,
    ) -> Result<()> {
        let snippets_json = serde_json::to_string(snippets_base_paths)?;
        let nav_json = serde_json::to_string(nav)?;
        self.conn.execute(
            r#"
            UPDATE wiki_packs
            SET layout_flavor = ?1,
                docs_dir = ?2,
                snippets_base_paths_json = ?3,
                nav_json = ?4,
                copyright = COALESCE(?5, copyright),
                upstream_repo = COALESCE(?6, upstream_repo),
                last_synced_at = ?7
            WHERE pack_id = ?8
            "#,
            params![
                layout_flavor.as_str(),
                docs_dir,
                snippets_json,
                nav_json,
                copyright,
                repo_url,
                synced_at,
                pack_id,
            ],
        )?;
        Ok(())
    }

    pub fn get_pack(&self, pack_id: &str) -> Result<Option<WikiPack>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT p.pack_id, p.name, p.kind, p.layout_flavor, p.root_path, p.docs_dir,
                       p.snippets_base_paths_json, p.plugin_id, p.version, p.upstream_repo,
                       p.license, p.attribution_json, p.copyright, p.last_synced_at, p.created_at,
                       (SELECT COUNT(*) FROM pack_files f WHERE f.pack_id = p.pack_id) AS doc_count
                FROM wiki_packs p
                WHERE p.pack_id = ?1
                "#,
                params![pack_id],
                row_to_pack,
            )
            .optional()?;
        row.transpose()
    }

    pub fn list_packs(&self) -> Result<Vec<WikiPack>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT p.pack_id, p.name, p.kind, p.layout_flavor, p.root_path, p.docs_dir,
                   p.snippets_base_paths_json, p.plugin_id, p.version, p.upstream_repo,
                   p.license, p.attribution_json, p.copyright, p.last_synced_at, p.created_at,
                   (SELECT COUNT(*) FROM pack_files f WHERE f.pack_id = p.pack_id) AS doc_count
            FROM wiki_packs p
            ORDER BY p.created_at ASC, p.pack_id ASC
            "#,
        )?;
        let rows = stmt.query_map([], row_to_pack)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r??);
        }
        Ok(out)
    }

    pub fn get_pack_nav(&self, pack_id: &str) -> Result<Vec<WikiNavNode>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT nav_json FROM wiki_packs WHERE pack_id = ?1",
                params![pack_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default())
    }

    /// Remove a pack and explicitly clean all FTS5 index entries in a single WAL transaction.
    pub fn remove_pack(&mut self, pack_id: &str) -> Result<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        delete_fts_for_pack(&tx, pack_id)?;
        let changed = tx.execute(
            "DELETE FROM wiki_packs WHERE pack_id = ?1",
            params![pack_id],
        )?;
        tx.commit()?;
        Ok(changed > 0)
    }

    // -----------------------------------------------------------------------
    // Files & Chunks (Explicit WAL FTS5 Maintenance — NO SQL Triggers)
    // -----------------------------------------------------------------------

    pub fn list_pack_files_meta(
        &self,
        pack_id: &str,
    ) -> Result<HashMap<String, StoredPackFileMeta>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT rel_path, mtime_ns, byte_size, content_sha256, doc_uid, title
            FROM pack_files
            WHERE pack_id = ?1
            "#,
        )?;
        let rows = stmt.query_map(params![pack_id], |r| {
            Ok(StoredPackFileMeta {
                rel_path: r.get(0)?,
                mtime_ns: r.get(1)?,
                byte_size: r.get(2)?,
                content_sha256: r.get(3)?,
                doc_uid: r.get(4)?,
                title: r.get(5)?,
            })
        })?;
        let mut map = HashMap::new();
        for r in rows {
            let item = r?;
            map.insert(item.rel_path.clone(), item);
        }
        Ok(map)
    }

    pub fn get_file_by_uid(&self, doc_uid: &str) -> Result<Option<StoredPackFileFull>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT pack_id, rel_path, doc_uid, title, tags_json, prerequisites_json,
                       rendered_md, code_blocks_json, math_formulas_json, math_diagnostics_json
                FROM pack_files
                WHERE doc_uid = ?1
                "#,
                params![doc_uid],
                row_to_file_full,
            )
            .optional()?;
        Ok(row)
    }

    pub fn get_file_by_pack_path(
        &self,
        pack_id: &str,
        rel_path: &str,
    ) -> Result<Option<StoredPackFileFull>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT pack_id, rel_path, doc_uid, title, tags_json, prerequisites_json,
                       rendered_md, code_blocks_json, math_formulas_json, math_diagnostics_json
                FROM pack_files
                WHERE pack_id = ?1 AND rel_path = ?2
                "#,
                params![pack_id, rel_path],
                row_to_file_full,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_chunks_for_doc(&self, doc_uid: &str) -> Result<Vec<StoredWikiChunk>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, pack_id, doc_uid, rel_path, section_id, heading, level,
                   heading_path, anchor, parent_intro_chunk_id, body, body_md,
                   code_languages_json, est_tokens
            FROM wiki_chunks
            WHERE doc_uid = ?1
            ORDER BY id ASC
            "#,
        )?;
        let rows = stmt.query_map(params![doc_uid], row_to_chunk)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_section_metas_for_doc(&self, doc_uid: &str) -> Result<Vec<WikiSectionMeta>> {
        let chunks = self.list_chunks_for_doc(doc_uid)?;
        Ok(chunks
            .into_iter()
            .map(|c| WikiSectionMeta {
                section_id: c.section_id,
                heading: c.heading,
                level: c.level,
                heading_path: c.heading_path,
                anchor: c.anchor,
                est_tokens: c.est_tokens,
                code_languages: c.code_languages,
            })
            .collect())
    }

    pub fn get_chunk_by_id(&self, id: i64) -> Result<Option<StoredWikiChunk>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT id, pack_id, doc_uid, rel_path, section_id, heading, level,
                       heading_path, anchor, parent_intro_chunk_id, body, body_md,
                       code_languages_json, est_tokens
                FROM wiki_chunks
                WHERE id = ?1
                "#,
                params![id],
                row_to_chunk,
            )
            .optional()?;
        Ok(row)
    }

    pub fn get_chunk_by_section(
        &self,
        doc_uid: &str,
        section_id: &str,
    ) -> Result<Option<StoredWikiChunk>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT id, pack_id, doc_uid, rel_path, section_id, heading, level,
                       heading_path, anchor, parent_intro_chunk_id, body, body_md,
                       code_languages_json, est_tokens
                FROM wiki_chunks
                WHERE doc_uid = ?1 AND (section_id = ?2 OR anchor = ?2)
                ORDER BY id ASC
                LIMIT 1
                "#,
                params![doc_uid, section_id],
                row_to_chunk,
            )
            .optional()?;
        Ok(row)
    }

    /// List all `(target_rel_path, consumer_doc_path, target_sha256)` rows for a pack.
    pub fn list_snippet_deps_for_pack(
        &self,
        pack_id: &str,
    ) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT target_rel_path, consumer_doc_path, target_sha256 FROM snippet_deps WHERE pack_id = ?1",
        )?;
        let rows = stmt.query_map(params![pack_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Find all consumer markdown docs referencing any of the changed snippet target paths.
    pub fn find_consumers_for_snippets(
        &self,
        pack_id: &str,
        changed_targets: &[String],
    ) -> Result<HashSet<String>> {
        let mut consumers = HashSet::new();
        let mut stmt = self.conn.prepare(
            "SELECT consumer_doc_path FROM snippet_deps WHERE pack_id = ?1 AND target_rel_path = ?2",
        )?;
        for target in changed_targets {
            let rows = stmt.query_map(params![pack_id, target], |r| r.get::<_, String>(0))?;
            for r in rows {
                consumers.insert(r?);
            }
        }
        Ok(consumers)
    }

    /// Atomically replace a single document's file record, chunks, snippet_deps, and both FTS5 tables
    /// in a single `BEGIN IMMEDIATE` WAL transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn replace_document_atomic(
        &mut self,
        pack_id: &str,
        rel_path: &str,
        mtime_ns: i64,
        byte_size: i64,
        content_sha256: &str,
        doc_uid: &str,
        title: &str,
        tags: &[String],
        prerequisites: &[String],
        rendered_md: &str,
        code_blocks: &[WikiCodeBlock],
        math_formulas: &[WikiMathFormula],
        math_diagnostics: &[WikiMathDiagnostic],
        chunks: &[ParsedWikiChunk],
        snippet_deps: &[(String, String)],
    ) -> Result<usize> {
        let prepared = PreparedDocReplace::new(
            rel_path,
            mtime_ns,
            byte_size,
            content_sha256,
            doc_uid,
            title,
            tags,
            prerequisites,
            rendered_md,
            code_blocks,
            math_formulas,
            math_diagnostics,
            chunks,
            snippet_deps,
        )?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let inserted = {
            let mut stmts = ReplaceDocStmts::prepare(&tx)?;
            replace_document_in_tx(&tx, &mut stmts, pack_id, &prepared)?
        };
        tx.commit()?;
        Ok(inserted)
    }

    /// Atomically replace a batch of documents' file records, chunks, snippet_deps, and both FTS5
    /// tables in a single `BEGIN IMMEDIATE` WAL transaction.
    pub fn replace_documents_batch(
        &mut self,
        pack_id: &str,
        docs: &[WikiDocumentUpsert],
    ) -> Result<usize> {
        if docs.is_empty() {
            return Ok(0);
        }

        // Pre-serialize JSON payloads outside the write transaction to minimize lock duration.
        let mut prepared = Vec::with_capacity(docs.len());
        for doc in docs {
            prepared.push(PreparedDocReplace::new(
                &doc.rel_path,
                doc.mtime_ns,
                doc.byte_size,
                &doc.content_sha256,
                &doc.doc_uid,
                &doc.title,
                &doc.tags,
                &doc.prerequisites,
                &doc.rendered_md,
                &doc.code_blocks,
                &doc.math_formulas,
                &doc.math_diagnostics,
                &doc.chunks,
                &doc.snippet_deps,
            )?);
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut inserted = 0usize;
        {
            let mut stmts = ReplaceDocStmts::prepare(&tx)?;
            for item in &prepared {
                inserted += replace_document_in_tx(&tx, &mut stmts, pack_id, item)?;
            }
        }
        tx.commit()?;
        Ok(inserted)
    }

    /// Update only `(mtime_ns, byte_size)` on `pack_files` when SHA-256 hash matches.
    pub fn touch_file_stat(
        &self,
        pack_id: &str,
        rel_path: &str,
        mtime_ns: i64,
        byte_size: i64,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE pack_files SET mtime_ns = ?1, byte_size = ?2 WHERE pack_id = ?3 AND rel_path = ?4",
            params![mtime_ns, byte_size, pack_id, rel_path],
        )?;
        Ok(())
    }

    /// Batch-update `(mtime_ns, byte_size)` on `pack_files` for hash-matched files in a single
    /// `BEGIN IMMEDIATE` WAL transaction.
    pub fn touch_file_stats_batch(
        &mut self,
        pack_id: &str,
        updates: &[(String, i64, i64)],
    ) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut stmt = tx.prepare(
                "UPDATE pack_files SET mtime_ns = ?1, byte_size = ?2 WHERE pack_id = ?3 AND rel_path = ?4",
            )?;
            for (rel_path, mtime_ns, byte_size) in updates {
                stmt.execute(params![mtime_ns, byte_size, pack_id, rel_path])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove a deleted markdown file from `pack_files`, `wiki_chunks`, `snippet_deps`, and FTS5.
    pub fn remove_document_atomic(&mut self, pack_id: &str, rel_path: &str) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut stmts = RemoveDocStmts::prepare(&tx)?;
            remove_document_in_tx(&mut stmts, pack_id, rel_path)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove a batch of deleted markdown files from `pack_files`, `wiki_chunks`, `snippet_deps`,
    /// and FTS5 in a single `BEGIN IMMEDIATE` WAL transaction.
    pub fn remove_documents_batch(&mut self, pack_id: &str, rel_paths: &[String]) -> Result<()> {
        if rel_paths.is_empty() {
            return Ok(());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut stmts = RemoveDocStmts::prepare(&tx)?;
            for rel_path in rel_paths {
                remove_document_in_tx(&mut stmts, pack_id, rel_path)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Perform gentle FTS5 segment merge (`VALUES('merge', 16)`).
    pub fn merge_fts_index(&self) -> Result<()> {
        let _ = self.conn.execute(
            "INSERT INTO chunks_fts_trigram(chunks_fts_trigram) VALUES('merge', 16)",
            [],
        );
        let _ = self.conn.execute(
            "INSERT INTO chunks_fts_short(chunks_fts_short) VALUES('merge', 16)",
            [],
        );
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Aliases
    // -----------------------------------------------------------------------

    pub fn upsert_alias(&self, alias: &str, canonical: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO algo_aliases (alias, canonical, builtin) VALUES (?1, ?2, 0)
             ON CONFLICT(alias) DO UPDATE SET canonical = excluded.canonical",
            params![alias.trim().to_lowercase(), canonical.trim()],
        )?;
        Ok(())
    }

    pub fn expand_aliases(&self, query: &str) -> Result<Vec<String>> {
        let mut expanded = Vec::new();
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(expanded);
        }
        let lower_full = trimmed.to_lowercase();
        if let Some(canon) = self.lookup_alias(&lower_full)? {
            expanded.push(canon);
        }
        for tok in trimmed.split_whitespace() {
            let lt = tok.to_lowercase();
            if let Some(canon) = self.lookup_alias(&lt)?
                && !expanded.contains(&canon)
            {
                expanded.push(canon);
            }
        }
        Ok(expanded)
    }

    fn lookup_alias(&self, alias_lower: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT canonical FROM algo_aliases WHERE alias = ?1",
                params![alias_lower],
                |r| r.get(0),
            )
            .optional()?)
    }

    // -----------------------------------------------------------------------
    // 3-Layer Hybrid Chinese FTS5 Search with Weighted RRF Fusion
    // -----------------------------------------------------------------------

    pub fn search_hybrid(
        &self,
        raw_query: &str,
        pack_id: Option<&str>,
        allowed_doc_uids: Option<&HashSet<String>>,
        limit: usize,
    ) -> Result<Vec<WikiSearchHit>> {
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 50);

        // Expand competitive programming aliases
        let alias_terms = self.expand_aliases(trimmed)?;
        let mut query_variants: Vec<String> = vec![trimmed.to_string()];
        for a in alias_terms {
            if !query_variants.iter().any(|v| v.eq_ignore_ascii_case(&a)) {
                query_variants.push(a);
            }
        }

        // Accumulate weighted RRF scores per chunk_id
        let mut scores: HashMap<i64, f64> = HashMap::new();
        const RRF_K: f64 = 60.0;

        // Layer 1: Direct Title / Heading / Alias fast path (weight 3.0)
        for (v_idx, variant) in query_variants.iter().enumerate() {
            let weight = if v_idx == 0 { 3.0 } else { 2.6 };
            let like_pat = format!(
                "%{}%",
                variant
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            let mut sql = String::from(
                "SELECT id FROM wiki_chunks WHERE (heading LIKE ?1 ESCAPE '\\' OR heading_path LIKE ?1 ESCAPE '\\')",
            );
            let mut p: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(like_pat)];
            if let Some(pid) = pack_id {
                sql.push_str(" AND pack_id = ?2");
                p.push(rusqlite::types::Value::Text(pid.to_string()));
            }
            sql.push_str(" ORDER BY level ASC, length(heading) ASC LIMIT 40");
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(p), |r| r.get::<_, i64>(0))?;
            for (rank, r) in rows.enumerate() {
                let cid = r?;
                *scores.entry(cid).or_insert(0.0) += weight / (RRF_K + (rank + 1) as f64);
            }
        }

        // Layer 2: External-content FTS5 `trigram` (BM25 weights 5.0, 1.0, 0.5) for >= 3 char terms
        for (v_idx, variant) in query_variants.iter().enumerate() {
            let weight = if v_idx == 0 { 2.0 } else { 1.7 };
            let trigram_terms: Vec<String> = variant
                .split_whitespace()
                .filter(|t| t.chars().count() >= 3)
                .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
                .collect();
            if trigram_terms.is_empty() {
                continue;
            }
            let fts_q = trigram_terms.join(" AND ");
            let mut sql = String::from(
                r#"
                SELECT c.id
                FROM chunks_fts_trigram f
                INNER JOIN wiki_chunks c ON c.id = f.rowid
                WHERE chunks_fts_trigram MATCH ?1
                "#,
            );
            let mut p: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(fts_q)];
            if let Some(pid) = pack_id {
                sql.push_str(" AND c.pack_id = ?2");
                p.push(rusqlite::types::Value::Text(pid.to_string()));
            }
            sql.push_str(" ORDER BY bm25(chunks_fts_trigram, 5.0, 1.0, 0.5) ASC LIMIT 50");
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(p), |r| r.get::<_, i64>(0))?;
            for (rank, r) in rows.enumerate() {
                let cid = r?;
                *scores.entry(cid).or_insert(0.0) += weight / (RRF_K + (rank + 1) as f64);
            }
        }

        // Layer 3: Pre-tokenized contentless FTS5 `chunks_fts_short` (1-2 char CJK + ASCII tokens)
        for (v_idx, variant) in query_variants.iter().enumerate() {
            let weight = if v_idx == 0 { 1.5 } else { 1.3 };
            let short_q_tokens = tokenize_query_for_short_fts(variant);
            if short_q_tokens.is_empty() {
                continue;
            }
            let fts_q = short_q_tokens
                .iter()
                .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(" AND ");
            let mut sql = String::from(
                r#"
                SELECT c.id
                FROM chunks_fts_short f
                INNER JOIN wiki_chunks c ON c.id = f.rowid
                WHERE chunks_fts_short MATCH ?1
                "#,
            );
            let mut p: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(fts_q)];
            if let Some(pid) = pack_id {
                sql.push_str(" AND c.pack_id = ?2");
                p.push(rusqlite::types::Value::Text(pid.to_string()));
            }
            sql.push_str(" ORDER BY bm25(chunks_fts_short) ASC LIMIT 50");
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(p), |r| r.get::<_, i64>(0))?;
            for (rank, r) in rows.enumerate() {
                let cid = r?;
                *scores.entry(cid).or_insert(0.0) += weight / (RRF_K + (rank + 1) as f64);
            }
        }

        // Layer 0: document titles (`pack_files.title`), so a page whose title matches is a
        // candidate even when none of its chunk headings carries the title text.
        for (v_idx, variant) in query_variants.iter().enumerate() {
            let weight = if v_idx == 0 { 3.0 } else { 2.6 };
            let like_pat = format!(
                "%{}%",
                variant
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            let mut sql = String::from(
                r#"
                SELECT (SELECT c.id FROM wiki_chunks c
                        WHERE c.pack_id = f.pack_id AND c.rel_path = f.rel_path
                        ORDER BY c.id LIMIT 1)
                FROM pack_files f
                WHERE f.title LIKE ?1 ESCAPE '\'
                "#,
            );
            let mut p: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(like_pat)];
            if let Some(pid) = pack_id {
                sql.push_str(" AND f.pack_id = ?2");
                p.push(rusqlite::types::Value::Text(pid.to_string()));
            }
            sql.push_str(" ORDER BY length(f.title) ASC LIMIT 40");
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(p), |r| {
                r.get::<_, Option<i64>>(0)
            })?;
            for (rank, r) in rows.enumerate() {
                if let Some(cid) = r? {
                    *scores.entry(cid).or_insert(0.0) += weight / (RRF_K + (rank + 1) as f64);
                }
            }
        }

        // Hydrate every candidate chunk, then fold them into one hit per document.
        let mut ranked: Vec<(i64, f64)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(400);

        let mut hydrate_stmt = self.conn.prepare(
            r#"
            SELECT c.doc_uid, c.pack_id, p.name, c.rel_path, f.title,
                   c.heading_path, c.section_id, c.body, c.est_tokens, c.heading
            FROM wiki_chunks c
            INNER JOIN wiki_packs p ON p.pack_id = c.pack_id
            INNER JOIN pack_files f ON f.pack_id = c.pack_id AND f.rel_path = c.rel_path
            WHERE c.id = ?1
            "#,
        )?;

        struct DocAgg {
            order: usize,
            best_score: f64,
            tier: u8,
            hit: WikiSearchHit,
            sections: usize,
        }
        let lower_variants: Vec<String> = query_variants.iter().map(|v| v.to_lowercase()).collect();
        let mut docs: HashMap<String, DocAgg> = HashMap::new();

        for (cid, score) in ranked {
            let row = hydrate_stmt
                .query_row(params![cid], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, i64>(8)? as usize,
                        r.get::<_, String>(9)?,
                    ))
                })
                .optional()?;

            let Some((
                doc_uid,
                pid,
                pack_name,
                rel_path,
                title,
                heading_path,
                section_id,
                body,
                est_tokens,
                heading,
            )) = row
            else {
                continue;
            };

            if let Some(allowed) = allowed_doc_uids
                && !allowed.contains(&doc_uid)
            {
                continue;
            }

            let title_tier = title_match_tier(&title, &lower_variants);
            let heading_lower = heading.to_lowercase();
            let heading_hit = lower_variants
                .iter()
                .any(|v| contains_term(&heading_lower, v));
            // The chunk's own tier: title tiers apply to the document's introduction.
            let chunk_tier = match title_tier {
                Some(t) if section_id == "intro" || !heading_hit => t,
                _ if heading_hit => 4,
                Some(t) => t,
                None => 5,
            };
            let match_kind = match chunk_tier {
                0..=3 => "title",
                4 => "heading",
                _ => "body",
            };

            let next_order = docs.len();
            let entry = docs.entry(doc_uid.clone());
            let make_hit = |body: &str| WikiSearchHit {
                doc_uid: doc_uid.clone(),
                pack_id: pid.clone(),
                pack_name: pack_name.clone(),
                rel_path: rel_path.clone(),
                title: title.clone(),
                heading_path: heading_path.clone(),
                section_id: section_id.clone(),
                excerpt: build_search_excerpt(body, &query_variants, WIKI_EXCERPT_MAX_CHARS),
                est_tokens,
                score,
                match_kind: match_kind.to_string(),
                more_matches: 0,
            };
            match entry {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(DocAgg {
                        order: next_order,
                        best_score: score,
                        tier: title_tier.unwrap_or(chunk_tier).min(chunk_tier),
                        hit: make_hit(&body),
                        sections: 1,
                    });
                }
                std::collections::hash_map::Entry::Occupied(mut o) => {
                    let agg = o.get_mut();
                    agg.sections += 1;
                    agg.best_score += score * 0.25;
                    let current_kind_rank = kind_rank(&agg.hit.match_kind);
                    // Prefer the section whose match kind is strongest (title > heading > body).
                    if kind_rank(match_kind) < current_kind_rank {
                        agg.hit = make_hit(&body);
                    }
                    agg.tier = agg.tier.min(chunk_tier);
                }
            }
        }

        let mut aggregated: Vec<DocAgg> = docs.into_values().collect();
        // Title tiers: the shorter (closer) title first; heading / body tiers by fused score.
        aggregated.sort_by(|a, b| {
            let by_len = || {
                a.hit
                    .title
                    .chars()
                    .count()
                    .cmp(&b.hit.title.chars().count())
            };
            let by_score = || b.best_score.total_cmp(&a.best_score);
            let within = if a.tier <= 3 && b.tier <= 3 {
                by_len().then_with(by_score)
            } else {
                by_score().then_with(by_len)
            };
            a.tier
                .cmp(&b.tier)
                .then(within)
                .then_with(|| a.order.cmp(&b.order))
        });

        let hits = aggregated
            .into_iter()
            .take(limit)
            .map(|agg| {
                let mut hit = agg.hit;
                hit.more_matches = agg.sections.saturating_sub(1);
                hit.score = agg.best_score;
                hit
            })
            .collect::<Vec<_>>();

        Ok(hits)
    }
}

/// How a document title matches the query variants (the original query first, then alias
/// expansions): 0 equal, 1 equal to an alias expansion, 2 prefix, 3 contains.
fn title_match_tier(title: &str, lower_variants: &[String]) -> Option<u8> {
    let t = title.trim().to_lowercase();
    let mut best: Option<u8> = None;
    for (i, v) in lower_variants.iter().enumerate() {
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        let tier = if t == v {
            if i == 0 { 0 } else { 1 }
        } else if t.starts_with(v) {
            2
        } else if contains_term(&t, v) {
            3
        } else {
            continue;
        };
        best = Some(best.map_or(tier, |b| b.min(tier)));
    }
    best
}

/// `haystack` contains `needle`; an ASCII needle must start a word (`bit` matches "Bit
/// manipulation" but not "Arbiter").
fn contains_term(haystack: &str, needle: &str) -> bool {
    if !needle.is_ascii() {
        return haystack.contains(needle);
    }
    haystack.match_indices(needle).any(|(i, _)| {
        haystack[..i]
            .chars()
            .last()
            .is_none_or(|c| !c.is_ascii_alphanumeric())
    })
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "title" => 0,
        "heading" => 1,
        _ => 2,
    }
}

// ============================================================================
// Pure Rust CJK / ASCII Tokenizer for `chunks_fts_short`
// ============================================================================

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF
    )
}

/// Produce space-separated tokens for `chunks_fts_short`:
/// - Lowercase ASCII alphanumeric tokens (preserving short terms like `dp`, `ac`, `sa`, `bit`)
/// - Continuous CJK 2-grams from both `heading` and `body`
/// - CJK 1-grams from `heading` (covering 1-char queries like `树`, `图`, `流`)
pub fn tokenize_for_short_fts(heading: &str, body: &str) -> String {
    let mut tokens: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_tok = |tok: String| {
        if !tok.is_empty() && seen.insert(tok.clone()) {
            tokens.push(tok);
        }
    };

    // Extract ASCII tokens and CJK 1-grams + 2-grams from heading
    extract_ascii_tokens(heading, &mut push_tok);
    extract_cjk_ngrams(heading, true, &mut push_tok);

    // Extract ASCII tokens and CJK 2-grams from body (bounded to keep index compact)
    extract_ascii_tokens(body, &mut push_tok);
    extract_cjk_ngrams(body, false, &mut push_tok);

    tokens.join(" ")
}

/// Tokenize a user query into `chunks_fts_short` lookup tokens.
pub fn tokenize_query_for_short_fts(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut seen = HashSet::new();
    let mut push_tok = |tok: String| {
        if !tok.is_empty() && seen.insert(tok.clone()) {
            tokens.push(tok);
        }
    };

    extract_ascii_tokens(query, &mut push_tok);

    // For CJK runs: 1-char run emits 1-gram; >= 2-char run emits 2-grams
    let mut cjk_run: Vec<char> = Vec::new();
    let flush_run = |run: &mut Vec<char>, push: &mut dyn FnMut(String)| {
        if run.len() == 1 {
            push(run[0].to_string());
        } else if run.len() >= 2 {
            for win in run.windows(2) {
                let mut s = String::with_capacity(6);
                s.push(win[0]);
                s.push(win[1]);
                push(s);
            }
        }
        run.clear();
    };

    for ch in query.chars() {
        if is_cjk(ch) {
            cjk_run.push(ch);
        } else {
            flush_run(&mut cjk_run, &mut push_tok);
        }
    }
    flush_run(&mut cjk_run, &mut push_tok);

    tokens
}

fn extract_ascii_tokens(text: &str, push: &mut impl FnMut(String)) {
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        push(cur);
    }
}

fn extract_cjk_ngrams(text: &str, include_unigrams: bool, push: &mut impl FnMut(String)) {
    let mut prev: Option<char> = None;
    for ch in text.chars() {
        if is_cjk(ch) {
            if include_unigrams {
                push(ch.to_string());
            }
            if let Some(p) = prev {
                let mut bg = String::with_capacity(6);
                bg.push(p);
                bg.push(ch);
                push(bg);
            }
            prev = Some(ch);
        } else {
            prev = None;
        }
    }
}

/// Build a compact excerpt (<= `max_chars` Unicode scalar values) centered around the first match.
fn build_search_excerpt(body: &str, queries: &[String], max_chars: usize) -> String {
    let clean: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= max_chars {
        return clean;
    }

    let lower_clean = clean.to_lowercase();
    let mut match_char_idx = 0usize;
    for q in queries {
        let lq = q.to_lowercase();
        if let Some(byte_pos) = lower_clean.find(&lq) {
            match_char_idx = lower_clean[..byte_pos].chars().count();
            break;
        }
    }

    let half = max_chars / 3;
    let start = match_char_idx.saturating_sub(half);
    let end = (start + max_chars).min(chars.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let budget = max_chars.saturating_sub(usize::from(start > 0) + usize::from(end < chars.len()));
    for &ch in &chars[start..(start + budget).min(chars.len())] {
        out.push(ch);
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

// ============================================================================
// Explicit FTS5 Delete & Shared Document Transaction Helpers (NO SQL Triggers)
// ============================================================================

struct PreparedDocReplace<'a> {
    rel_path: &'a str,
    mtime_ns: i64,
    byte_size: i64,
    content_sha256: &'a str,
    doc_uid: &'a str,
    title: &'a str,
    tags_json: String,
    prereq_json: String,
    rendered_md: &'a str,
    cb_json: String,
    mf_json: String,
    md_json: String,
    chunks: &'a [ParsedWikiChunk],
    snippet_deps: &'a [(String, String)],
}

impl<'a> PreparedDocReplace<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        rel_path: &'a str,
        mtime_ns: i64,
        byte_size: i64,
        content_sha256: &'a str,
        doc_uid: &'a str,
        title: &'a str,
        tags: &[String],
        prerequisites: &[String],
        rendered_md: &'a str,
        code_blocks: &[WikiCodeBlock],
        math_formulas: &[WikiMathFormula],
        math_diagnostics: &[WikiMathDiagnostic],
        chunks: &'a [ParsedWikiChunk],
        snippet_deps: &'a [(String, String)],
    ) -> Result<Self> {
        Ok(Self {
            rel_path,
            mtime_ns,
            byte_size,
            content_sha256,
            doc_uid,
            title,
            tags_json: serde_json::to_string(tags)?,
            prereq_json: serde_json::to_string(prerequisites)?,
            rendered_md,
            cb_json: serde_json::to_string(code_blocks)?,
            mf_json: serde_json::to_string(math_formulas)?,
            md_json: serde_json::to_string(math_diagnostics)?,
            chunks,
            snippet_deps,
        })
    }
}

struct FtsDocDeleteStmts<'tx> {
    select_chunks: rusqlite::Statement<'tx>,
    del_tri: rusqlite::Statement<'tx>,
    del_short: rusqlite::Statement<'tx>,
}

impl<'tx> FtsDocDeleteStmts<'tx> {
    fn prepare(tx: &'tx rusqlite::Transaction<'_>) -> Result<Self> {
        Ok(Self {
            select_chunks: tx.prepare(
                "SELECT id, heading, body, code, short_tokens FROM wiki_chunks WHERE pack_id = ?1 AND rel_path = ?2",
            )?,
            del_tri: tx.prepare(
                "INSERT INTO chunks_fts_trigram(chunks_fts_trigram, rowid, heading, body, code) VALUES ('delete', ?1, ?2, ?3, ?4)",
            )?,
            del_short: tx.prepare(
                "INSERT INTO chunks_fts_short(chunks_fts_short, rowid, tokens) VALUES ('delete', ?1, ?2)",
            )?,
        })
    }

    fn delete_for_doc(&mut self, pack_id: &str, rel_path: &str) -> Result<()> {
        let existing: Vec<(i64, String, String, String, String)> = self
            .select_chunks
            .query_map(params![pack_id, rel_path], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        for (id, heading, body, code, short_tokens) in existing {
            self.del_tri.execute(params![id, heading, body, code])?;
            self.del_short.execute(params![id, short_tokens])?;
        }
        Ok(())
    }
}

struct ReplaceDocStmts<'tx> {
    fts_del: FtsDocDeleteStmts<'tx>,
    del_chunks: rusqlite::Statement<'tx>,
    upsert_file: rusqlite::Statement<'tx>,
    del_deps: rusqlite::Statement<'tx>,
    ins_dep: rusqlite::Statement<'tx>,
    ins_chunk: rusqlite::Statement<'tx>,
    ins_trigram: rusqlite::Statement<'tx>,
    ins_short: rusqlite::Statement<'tx>,
}

impl<'tx> ReplaceDocStmts<'tx> {
    fn prepare(tx: &'tx rusqlite::Transaction<'_>) -> Result<Self> {
        Ok(Self {
            fts_del: FtsDocDeleteStmts::prepare(tx)?,
            del_chunks: tx.prepare(
                "DELETE FROM wiki_chunks WHERE pack_id = ?1 AND rel_path = ?2",
            )?,
            upsert_file: tx.prepare(
                r#"
                INSERT INTO pack_files (
                    pack_id, rel_path, mtime_ns, byte_size, content_sha256,
                    doc_uid, title, tags_json, prerequisites_json, rendered_md,
                    code_blocks_json, math_formulas_json, math_diagnostics_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                ON CONFLICT(pack_id, rel_path) DO UPDATE SET
                    mtime_ns = excluded.mtime_ns,
                    byte_size = excluded.byte_size,
                    content_sha256 = excluded.content_sha256,
                    doc_uid = excluded.doc_uid,
                    title = excluded.title,
                    tags_json = excluded.tags_json,
                    prerequisites_json = excluded.prerequisites_json,
                    rendered_md = excluded.rendered_md,
                    code_blocks_json = excluded.code_blocks_json,
                    math_formulas_json = excluded.math_formulas_json,
                    math_diagnostics_json = excluded.math_diagnostics_json
                "#,
            )?,
            del_deps: tx.prepare(
                "DELETE FROM snippet_deps WHERE pack_id = ?1 AND consumer_doc_path = ?2",
            )?,
            ins_dep: tx.prepare(
                "INSERT OR IGNORE INTO snippet_deps (pack_id, target_rel_path, consumer_doc_path, target_sha256) VALUES (?1, ?2, ?3, ?4)",
            )?,
            ins_chunk: tx.prepare(
                r#"
                INSERT INTO wiki_chunks (
                    pack_id, doc_uid, rel_path, section_id, heading, level,
                    heading_path, anchor, parent_intro_chunk_id, body, body_md,
                    code, code_languages_json, est_tokens, short_tokens
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                "#,
            )?,
            ins_trigram: tx.prepare(
                "INSERT INTO chunks_fts_trigram(rowid, heading, body, code) VALUES (?1, ?2, ?3, ?4)",
            )?,
            ins_short: tx.prepare("INSERT INTO chunks_fts_short(rowid, tokens) VALUES (?1, ?2)")?,
        })
    }
}

fn replace_document_in_tx(
    tx: &rusqlite::Transaction<'_>,
    stmts: &mut ReplaceDocStmts<'_>,
    pack_id: &str,
    doc: &PreparedDocReplace<'_>,
) -> Result<usize> {
    // 1. Explicitly delete existing FTS5 rows for (pack_id, rel_path)
    stmts.fts_del.delete_for_doc(pack_id, doc.rel_path)?;
    stmts.del_chunks.execute(params![pack_id, doc.rel_path])?;

    // 2. Upsert pack_files row
    stmts.upsert_file.execute(params![
        pack_id,
        doc.rel_path,
        doc.mtime_ns,
        doc.byte_size,
        doc.content_sha256,
        doc.doc_uid,
        doc.title,
        doc.tags_json,
        doc.prereq_json,
        doc.rendered_md,
        doc.cb_json,
        doc.mf_json,
        doc.md_json,
    ])?;

    // 3. Replace snippet_deps for this consumer doc
    stmts.del_deps.execute(params![pack_id, doc.rel_path])?;
    for (target, target_sha) in doc.snippet_deps {
        stmts
            .ins_dep
            .execute(params![pack_id, target, doc.rel_path, target_sha])?;
    }

    // 4. Insert new chunks + explicit FTS5 trigram & short token inserts
    let mut intro_chunk_id: Option<i64> = None;
    let mut inserted = 0usize;
    for chunk in doc.chunks {
        let langs_json = serde_json::to_string(&chunk.code_languages)?;
        let short_tokens = tokenize_for_short_fts(&chunk.heading_path, &chunk.plain_text);
        let parent_id = if chunk.is_intro { None } else { intro_chunk_id };

        stmts.ins_chunk.execute(params![
            pack_id,
            doc.doc_uid,
            doc.rel_path,
            chunk.section_id,
            chunk.heading,
            i64::from(chunk.level),
            chunk.heading_path,
            chunk.anchor,
            parent_id,
            chunk.plain_text,
            chunk.body_md,
            chunk.code_text,
            langs_json,
            chunk.est_tokens as i64,
            short_tokens,
        ])?;
        let rowid = tx.last_insert_rowid();
        if chunk.is_intro {
            intro_chunk_id = Some(rowid);
        }
        stmts.ins_trigram.execute(params![
            rowid,
            chunk.heading,
            chunk.plain_text,
            chunk.code_text
        ])?;
        stmts.ins_short.execute(params![rowid, short_tokens])?;
        inserted += 1;
    }

    Ok(inserted)
}

struct RemoveDocStmts<'tx> {
    fts_del: FtsDocDeleteStmts<'tx>,
    del_chunks: rusqlite::Statement<'tx>,
    del_deps: rusqlite::Statement<'tx>,
    del_file: rusqlite::Statement<'tx>,
}

impl<'tx> RemoveDocStmts<'tx> {
    fn prepare(tx: &'tx rusqlite::Transaction<'_>) -> Result<Self> {
        Ok(Self {
            fts_del: FtsDocDeleteStmts::prepare(tx)?,
            del_chunks: tx
                .prepare("DELETE FROM wiki_chunks WHERE pack_id = ?1 AND rel_path = ?2")?,
            del_deps: tx.prepare(
                "DELETE FROM snippet_deps WHERE pack_id = ?1 AND consumer_doc_path = ?2",
            )?,
            del_file: tx.prepare("DELETE FROM pack_files WHERE pack_id = ?1 AND rel_path = ?2")?,
        })
    }
}

fn remove_document_in_tx(
    stmts: &mut RemoveDocStmts<'_>,
    pack_id: &str,
    rel_path: &str,
) -> Result<()> {
    stmts.fts_del.delete_for_doc(pack_id, rel_path)?;
    stmts.del_chunks.execute(params![pack_id, rel_path])?;
    stmts.del_deps.execute(params![pack_id, rel_path])?;
    stmts.del_file.execute(params![pack_id, rel_path])?;
    Ok(())
}

fn delete_fts_for_pack(tx: &rusqlite::Transaction<'_>, pack_id: &str) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT id, heading, body, code, short_tokens FROM wiki_chunks WHERE pack_id = ?1",
    )?;
    let existing: Vec<(i64, String, String, String, String)> = stmt
        .query_map(params![pack_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);

    if existing.is_empty() {
        return Ok(());
    }

    let mut del_tri = tx.prepare(
        "INSERT INTO chunks_fts_trigram(chunks_fts_trigram, rowid, heading, body, code) VALUES ('delete', ?1, ?2, ?3, ?4)",
    )?;
    let mut del_short = tx.prepare(
        "INSERT INTO chunks_fts_short(chunks_fts_short, rowid, tokens) VALUES ('delete', ?1, ?2)",
    )?;
    for (id, heading, body, code, short_tokens) in existing {
        del_tri.execute(params![id, heading, body, code])?;
        del_short.execute(params![id, short_tokens])?;
    }
    Ok(())
}

// ============================================================================
// Row Mappers
// ============================================================================

fn row_to_pack(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<WikiPack>> {
    let kind_s: String = row.get(2)?;
    let flavor_s: String = row.get(3)?;
    let snippets_raw: String = row.get(6)?;
    let attr_raw: Option<String> = row.get(11)?;
    let doc_count: i64 = row.get(15)?;

    let pack_id: String = row.get(0)?;
    let name: String = row.get(1)?;
    let root_path: String = row.get(4)?;
    let docs_dir: String = row.get(5)?;
    let plugin_id: Option<String> = row.get(7)?;
    let version: Option<String> = row.get(8)?;
    let upstream_repo: Option<String> = row.get(9)?;
    let license: Option<String> = row.get(10)?;
    let copyright: Option<String> = row.get(12)?;
    let last_synced_at: Option<i64> = row.get(13)?;
    let created_at: i64 = row.get(14)?;

    Ok((|| {
        let kind: WikiPackKind = kind_s.parse()?;
        let layout_flavor: WikiLayoutFlavor = flavor_s.parse()?;
        let snippets_base_paths: Vec<String> =
            serde_json::from_str(&snippets_raw).unwrap_or_default();
        let attribution: Option<TaslAttribution> = attr_raw
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok());
        Ok(WikiPack {
            pack_id,
            name,
            kind,
            layout_flavor,
            root_path,
            docs_dir,
            snippets_base_paths,
            plugin_id,
            version,
            upstream_repo,
            license,
            attribution,
            copyright,
            doc_count: doc_count.max(0) as usize,
            last_synced_at,
            created_at,
            root_missing: false,
        })
    })())
}

fn row_to_file_full(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredPackFileFull> {
    let tags_raw: String = row.get(4)?;
    let prereq_raw: String = row.get(5)?;
    let cb_raw: String = row.get(7)?;
    let mf_raw: String = row.get(8)?;
    let md_raw: String = row.get(9)?;
    Ok(StoredPackFileFull {
        pack_id: row.get(0)?,
        rel_path: row.get(1)?,
        doc_uid: row.get(2)?,
        title: row.get(3)?,
        tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
        prerequisites: serde_json::from_str(&prereq_raw).unwrap_or_default(),
        rendered_md: row.get(6)?,
        code_blocks: serde_json::from_str(&cb_raw).unwrap_or_default(),
        math_formulas: serde_json::from_str(&mf_raw).unwrap_or_default(),
        math_diagnostics: serde_json::from_str(&md_raw).unwrap_or_default(),
    })
}

fn row_to_chunk(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredWikiChunk> {
    let langs_raw: String = row.get(12)?;
    Ok(StoredWikiChunk {
        id: row.get(0)?,
        pack_id: row.get(1)?,
        doc_uid: row.get(2)?,
        rel_path: row.get(3)?,
        section_id: row.get(4)?,
        heading: row.get(5)?,
        level: row.get::<_, i64>(6)?.clamp(1, 6) as u8,
        heading_path: row.get(7)?,
        anchor: row.get(8)?,
        parent_intro_chunk_id: row.get(9)?,
        body: row.get(10)?,
        body_md: row.get(11)?,
        code_languages: serde_json::from_str(&langs_raw).unwrap_or_default(),
        est_tokens: row.get::<_, i64>(13)?.max(0) as usize,
    })
}

/// Switches `conn` to WAL mode, retrying on immediate `SQLITE_BUSY`/`SQLITE_LOCKED` errors.
///
/// On a fresh database (rollback journal mode), concurrent `PRAGMA journal_mode = WAL` calls can
/// collide on the SHARED->EXCLUSIVE upgrade; SQLite breaks that deadlock by returning `SQLITE_BUSY`
/// immediately without invoking `busy_timeout`.
pub(crate) fn enable_wal_mode(conn: &Connection, timeout: Duration) -> Result<()> {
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
mod tests {
    use super::*;

    fn seed_v1_wiki_db(path: &Path, mtime_ns: i64, sha256: &str) {
        let conn = Connection::open(path).unwrap();
        conn.busy_timeout(Duration::from_millis(5000)).unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .unwrap();
        conn.execute_batch(WIKI_INDEX_V1_SQL).unwrap();
        conn.execute(
            "INSERT INTO wiki_packs (
                pack_id, name, kind, layout_flavor, root_path, created_at
            ) VALUES ('pack-1', 'Test Pack', 'builtin', 'mkdocs', '/tmp/pack', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO pack_files (
                pack_id, rel_path, mtime_ns, byte_size, content_sha256, doc_uid, title
            ) VALUES ('pack-1', 'intro.md', ?1, 42, ?2, 'pack-1:intro.md', 'Intro')",
            params![mtime_ns, sha256],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
    }

    #[test]
    fn concurrent_wiki_index_db_open_on_fresh_db_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(WIKI_INDEX_DB_FILENAME);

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
                        WikiIndexDb::open(path).expect("concurrent WikiIndexDb::open should work");
                    let version: i32 = db
                        .conn
                        .query_row("PRAGMA user_version", [], |row| row.get(0))
                        .unwrap();
                    assert_eq!(version, WIKI_INDEX_SCHEMA_VERSION);
                    assert!(!db.expand_aliases("dp").unwrap().is_empty());
                }));
            }
            for h in handles {
                h.join().unwrap();
            }
        });

        let db = WikiIndexDb::open(&db_path).unwrap();
        let version: i32 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, WIKI_INDEX_SCHEMA_VERSION);
    }

    #[test]
    fn concurrent_v1_to_v2_migration_preserves_post_upgrade_fingerprints() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(WIKI_INDEX_DB_FILENAME);
        seed_v1_wiki_db(&db_path, 100_000, "v1-old-sha256");

        // Hold a BEGIN IMMEDIATE lock while the DB is still at v1 so all racing openers read
        // user_version == 1 outside the transaction and queue on BEGIN IMMEDIATE.
        let mut upgrader = Connection::open(&db_path).unwrap();
        upgrader.busy_timeout(Duration::from_millis(5000)).unwrap();
        let tx = upgrader
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();

        let threads = 12usize;
        let barrier = std::sync::Barrier::new(threads + 1);

        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                let b = &barrier;
                let path = &db_path;
                handles.push(s.spawn(move || {
                    b.wait();
                    WikiIndexDb::open(path).expect("racing WikiIndexDb::open should succeed")
                }));
            }

            // Release all racing openers, then wait briefly so they read user_version == 1
            // and block on TransactionBehavior::Immediate.
            barrier.wait();
            std::thread::sleep(Duration::from_millis(50));

            // Simulate the winning v1 -> v2 upgrade followed by fresh v2 indexing fingerprints.
            tx.execute(
                "UPDATE pack_files SET mtime_ns = 999_000, content_sha256 = 'v2-fresh-sha256'
                 WHERE pack_id = 'pack-1' AND rel_path = 'intro.md'",
                [],
            )
            .unwrap();
            tx.pragma_update(None, "user_version", WIKI_INDEX_SCHEMA_VERSION)
                .unwrap();
            tx.commit().unwrap();

            for h in handles {
                let db = h.join().unwrap();
                let version: i32 = db
                    .conn
                    .query_row("PRAGMA user_version", [], |row| row.get(0))
                    .unwrap();
                assert_eq!(version, WIKI_INDEX_SCHEMA_VERSION);
            }
        });

        let db = WikiIndexDb::open(&db_path).unwrap();
        let files = db.list_pack_files_meta("pack-1").unwrap();
        let meta = files
            .get("intro.md")
            .expect("intro.md should still be present");
        assert_eq!(meta.mtime_ns, 999_000);
        assert_eq!(meta.content_sha256, "v2-fresh-sha256");
    }

    #[test]
    fn concurrent_v1_to_v2_upgrade_resets_v1_fingerprints_and_reaches_v2() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(WIKI_INDEX_DB_FILENAME);
        seed_v1_wiki_db(&db_path, 123_456, "v1-stale-sha256");

        let threads = 12usize;
        let barrier = std::sync::Barrier::new(threads);

        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                let b = &barrier;
                let path = &db_path;
                handles.push(s.spawn(move || {
                    b.wait();
                    let db = WikiIndexDb::open(path)
                        .expect("concurrent v1->v2 WikiIndexDb::open should succeed");
                    let version: i32 = db
                        .conn
                        .query_row("PRAGMA user_version", [], |row| row.get(0))
                        .unwrap();
                    assert_eq!(version, WIKI_INDEX_SCHEMA_VERSION);
                }));
            }
            for h in handles {
                h.join().unwrap();
            }
        });

        let db = WikiIndexDb::open(&db_path).unwrap();
        let files = db.list_pack_files_meta("pack-1").unwrap();
        let meta = files.get("intro.md").expect("intro.md should exist");
        assert_eq!(meta.mtime_ns, 0);
        assert_eq!(meta.content_sha256, "");
    }
}
