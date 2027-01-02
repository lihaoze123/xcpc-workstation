//! Workspace-bucketed append-only JSONL session store, image blobs, truncate-and-resend, and `/compact`.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::ai_dir;

/// Bucket ID used when no workspace is open.
pub const GLOBAL_BUCKET_ID: &str = "_global";

/// Subdirectory under `<dataDir>/ai/` storing session buckets.
pub const SESSIONS_DIR_NAME: &str = "sessions";

/// Mapping file under `<dataDir>/ai/sessions/` (`bucket_id -> readable workspace path`).
pub const BUCKET_INDEX_FILE_NAME: &str = "index.json";

/// Per-bucket summary index file under `<dataDir>/ai/sessions/<bucket_id>/`.
pub const BUCKET_SUMMARY_INDEX_FILE_NAME: &str = "sessions.json";

const SUMMARY_INDEX_VERSION: u32 = 1;

#[cfg(test)]
thread_local! {
    static LOAD_SESSION_READ_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Subdirectory inside each bucket storing content-hashed image blobs.
pub const BLOBS_DIR_NAME: &str = "blobs";

/// Maximum Unicode character length for auto-derived session titles.
pub const AUTO_TITLE_MAX_CHARS: usize = 24;

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("invalid identifier {0:?}")]
    InvalidId(String),
    #[error("session {0:?} not found")]
    SessionNotFound(String),
    #[error("user message {0:?} not found in session {1:?}")]
    MessageNotFound(String, String),
    #[error("blob {0:?} not found")]
    BlobNotFound(String),
    #[error("failed to read or write {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid JSON in {path}: {source}")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
}

/// Content-addressed image blob reference stored under `<bucket_dir>/blobs/<sha256>.<ext>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobRef {
    pub sha256: String,
    pub ext: String,
    pub mime: String,
    /// Relative path inside the bucket directory (`blobs/<sha256>.<ext>`).
    pub rel_path: String,
}

/// Silent snapshot of the object currently focused in the left main window.
///
/// Persisted as optional metadata on [`SessionEvent::UserMessage`] so multi-turn
/// replay preserves which object the user was viewing, while never rendered in UI bubbles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveViewContext {
    /// Domain view kind: `"studio:problem"`, `"studio:contest"`, `"snippet"`, `"trd"`,
    /// `"practice"`, `"note"`, `"vp"`, `"board"`, or `"wiki"`.
    pub kind: String,
    /// Primary domain identifier (problem slug, contest id, snippet slug, trd id,
    /// practice problem key, note id, vp session id, board contest id, or `<pack_id>:<doc_path>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Workspace-relative or `@practice/`-relative path when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Optional human-readable title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Optional selected problem code within a contest studio (e.g. `"A"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_code: Option<String>,
}

impl ActiveViewContext {
    /// Trims fields and discards empty/unusable contexts (requires non-empty `kind`
    /// and at least one of `id` or `path`).
    pub fn normalized(self) -> Option<Self> {
        let trim_opt = |opt: Option<String>| -> Option<String> {
            opt.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
        };
        let kind = self.kind.trim().to_owned();
        if kind.is_empty() {
            return None;
        }
        let id = trim_opt(self.id);
        let path = trim_opt(self.path);
        if id.is_none() && path.is_none() {
            return None;
        }
        Some(Self {
            kind,
            id,
            path,
            title: trim_opt(self.title),
            problem_code: trim_opt(self.problem_code),
        })
    }

    /// Formats a guaranteed single-line `<current_view ... />` metadata tag to prepend
    /// to the user message sent to the LLM (never appended to the static system prompt).
    pub fn to_prompt_tag(&self) -> String {
        let mut out = String::from("<current_view kind=\"");
        push_xml_attr(&mut out, &self.kind);
        out.push('"');
        if let Some(id) = self.id.as_deref() {
            out.push_str(" id=\"");
            push_xml_attr(&mut out, id);
            out.push('"');
        }
        if let Some(path) = self.path.as_deref() {
            out.push_str(" path=\"");
            push_xml_attr(&mut out, path);
            out.push('"');
        }
        if let Some(code) = self.problem_code.as_deref() {
            out.push_str(" problem_code=\"");
            push_xml_attr(&mut out, code);
            out.push('"');
        }
        if let Some(title) = self.title.as_deref() {
            out.push_str(" title=\"");
            push_xml_attr(&mut out, title);
            out.push('"');
        }
        out.push_str(
            " note=\"User is currently viewing this object on the left; prioritize it when they refer to 这道题/这个板子/这篇笔记/这场VP, otherwise ignore.\" />",
        );
        out
    }
}

fn push_xml_attr(out: &mut String, raw: &str) {
    let mut prev_ws = false;
    for ch in raw.chars() {
        match ch {
            '\r' | '\n' | '\t' | ' ' => {
                if !prev_ws {
                    out.push(' ');
                    prev_ws = true;
                }
            }
            '&' => {
                out.push_str("&amp;");
                prev_ws = false;
            }
            '"' => {
                out.push_str("&quot;");
                prev_ws = false;
            }
            '<' => {
                out.push_str("&lt;");
                prev_ws = false;
            }
            '>' => {
                out.push_str("&gt;");
                prev_ws = false;
            }
            c if c.is_control() => {}
            c => {
                out.push(c);
                prev_ws = false;
            }
        }
    }
}

/// Persisted tool call attached to an assistant message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredToolCall {
    pub id: String,
    pub name: String,
    pub arguments_json: String,
    /// Preserved provider-specific metadata (e.g. Gemini thought signature `extra_content`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_content: Option<Value>,
}

/// Metadata header written as the first line of a session JSONL file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionHeader {
    pub session_id: String,
    pub bucket_id: String,
    #[serde(default)]
    pub title: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
}

/// Immutable append-only event persisted as one line of `<session_id>.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEvent {
    Header {
        session_id: String,
        bucket_id: String,
        #[serde(default)]
        title: String,
        created_at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_id: Option<String>,
    },
    UserMessage {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<BlobRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_context: Option<ActiveViewContext>,
        created_at: String,
    },
    AssistantMessage {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thinking: Option<String>,
        /// Preserved Responses API `reasoning` item `encrypted_content` for stateless replay.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        encrypted_content: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tool_calls: Vec<StoredToolCall>,
        created_at: String,
    },
    ToolResult {
        tool_call_id: String,
        name: String,
        output: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blob: Option<BlobRef>,
        duration_ms: u64,
        is_error: bool,
        created_at: String,
    },
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        duration_ms: u64,
        created_at: String,
    },
    CompactCheckpoint {
        summary: String,
        created_at: String,
    },
}

impl SessionEvent {
    /// Returns the RFC 3339 timestamp of this event.
    pub fn created_at(&self) -> &str {
        match self {
            SessionEvent::Header { created_at, .. }
            | SessionEvent::UserMessage { created_at, .. }
            | SessionEvent::AssistantMessage { created_at, .. }
            | SessionEvent::ToolResult { created_at, .. }
            | SessionEvent::Usage { created_at, .. }
            | SessionEvent::CompactCheckpoint { created_at, .. } => created_at,
        }
    }
}

/// Lightweight summary of a session for history lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub session_id: String,
    pub bucket_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
}

/// Complete loaded session: derived summary + all persisted events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub summary: SessionSummary,
    pub events: Vec<SessionEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SessionIndexEntry {
    len: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
    #[serde(default)]
    has_header_title: bool,
    #[serde(default)]
    has_user_message: bool,
    summary: SessionSummary,
}

impl SessionIndexEntry {
    fn matches_stamp(&self, stamp: FileStamp) -> bool {
        self.len == stamp.len
            && self.mtime_secs == stamp.mtime_secs
            && self.mtime_nanos == stamp.mtime_nanos
    }

    fn set_stamp(&mut self, stamp: FileStamp) {
        self.len = stamp.len;
        self.mtime_secs = stamp.mtime_secs;
        self.mtime_nanos = stamp.mtime_nanos;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BucketSummaryIndex {
    version: u32,
    #[serde(default)]
    sessions: BTreeMap<String, SessionIndexEntry>,
}

impl Default for BucketSummaryIndex {
    fn default() -> Self {
        Self {
            version: SUMMARY_INDEX_VERSION,
            sessions: BTreeMap::new(),
        }
    }
}

/// Computes the bucket ID for an optional workspace root.
///
/// - `None` -> `"_global"`
/// - `Some(path)` -> first 16 lowercase hex chars of SHA-256 of the canonical workspace path.
pub fn bucket_id_for_workspace(workspace_root: Option<&Path>) -> String {
    let Some(root) = workspace_root else {
        return GLOBAL_BUCKET_ID.to_owned();
    };
    let canonical = xcpc_storage::canonicalize_clean(root).unwrap_or_else(|_| root.to_path_buf());
    let key = canonical.to_string_lossy();
    let hash = xcpc_storage::content_hash(key.as_bytes());
    hash[..16].to_owned()
}

/// Derives a local session title from the first 24 Unicode characters of `text`,
/// collapsing internal newlines and whitespace runs into single spaces.
pub fn auto_title_from_text(text: &str) -> String {
    let mut normalized = String::new();
    let mut prev_ws = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                normalized.push(' ');
                prev_ws = true;
            }
        } else {
            normalized.push(ch);
            prev_ws = false;
        }
    }
    normalized.chars().take(AUTO_TITLE_MAX_CHARS).collect()
}

/// Returns the slice of `events` that should be replayed to the LLM API:
/// starting from the latest [`SessionEvent::CompactCheckpoint`] forward (inclusive),
/// or the full `events` slice if no checkpoint exists yet.
///
/// The complete history in `events` remains intact for scrolling up in the UI.
pub fn effective_events(events: &[SessionEvent]) -> &[SessionEvent] {
    if let Some(idx) = events
        .iter()
        .rposition(|ev| matches!(ev, SessionEvent::CompactCheckpoint { .. }))
    {
        &events[idx..]
    } else {
        events
    }
}

/// Generates a unique, filename-safe session identifier.
pub fn new_session_id() -> String {
    let ts = Utc::now().timestamp_millis();
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("s-{ts}-{seq}")
}

/// Generates a unique message identifier.
pub fn new_message_id() -> String {
    let ts = Utc::now().timestamp_millis();
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("m-{ts}-{seq}")
}

/// Workspace-bucketed JSONL session and image-blob store rooted at `<dataDir>/ai/sessions/`.
#[derive(Debug, Clone)]
pub struct SessionStore {
    sessions_root: PathBuf,
}

impl SessionStore {
    /// Creates a store rooted at `<dataDir>/ai/sessions/`.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        Self {
            sessions_root: ai_dir(&data_dir).join(SESSIONS_DIR_NAME),
        }
    }

    /// Returns `<dataDir>/ai/sessions/`.
    pub fn sessions_root(&self) -> &Path {
        &self.sessions_root
    }

    /// Returns `<dataDir>/ai/sessions/index.json`.
    pub fn index_path(&self) -> PathBuf {
        self.sessions_root.join(BUCKET_INDEX_FILE_NAME)
    }

    /// Returns `<dataDir>/ai/sessions/<bucket_id>`.
    pub fn bucket_dir(&self, bucket_id: &str) -> Result<PathBuf, SessionError> {
        validate_safe_id(bucket_id)?;
        Ok(self.sessions_root.join(bucket_id))
    }

    /// Returns `<dataDir>/ai/sessions/<bucket_id>/<session_id>.jsonl`.
    pub fn session_path(&self, bucket_id: &str, session_id: &str) -> Result<PathBuf, SessionError> {
        validate_safe_id(bucket_id)?;
        validate_safe_id(session_id)?;
        Ok(self
            .sessions_root
            .join(bucket_id)
            .join(format!("{session_id}.jsonl")))
    }

    /// Ensures the bucket directory exists and records `bucket_id -> readable path`
    /// in `<dataDir>/ai/sessions/index.json` when a workspace is provided.
    pub fn ensure_bucket(&self, workspace_root: Option<&Path>) -> Result<String, SessionError> {
        let bucket_id = bucket_id_for_workspace(workspace_root);
        let dir = self.bucket_dir(&bucket_id)?;
        fs::create_dir_all(&dir).map_err(|source| SessionError::Io {
            path: dir.display().to_string(),
            source,
        })?;

        if let Some(root) = workspace_root {
            let canonical =
                xcpc_storage::canonicalize_clean(root).unwrap_or_else(|_| root.to_path_buf());
            let readable = canonical.to_string_lossy().into_owned();
            let mut index = self.read_bucket_index()?;
            if index.get(&bucket_id).map(String::as_str) != Some(readable.as_str()) {
                index.insert(bucket_id.clone(), readable);
                self.write_bucket_index(&index)?;
            }
        }
        Ok(bucket_id)
    }

    /// Reads `<dataDir>/ai/sessions/index.json` (`bucket_id -> workspace path`).
    pub fn read_bucket_index(&self) -> Result<BTreeMap<String, String>, SessionError> {
        let path = self.index_path();
        match fs::read_to_string(&path) {
            Ok(raw) => {
                if raw.trim().is_empty() {
                    return Ok(BTreeMap::new());
                }
                serde_json::from_str(&raw).map_err(|source| SessionError::Json {
                    path: path.display().to_string(),
                    source,
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(source) => Err(SessionError::Io {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    fn write_bucket_index(&self, index: &BTreeMap<String, String>) -> Result<(), SessionError> {
        let path = self.index_path();
        fs::create_dir_all(&self.sessions_root).map_err(|source| SessionError::Io {
            path: self.sessions_root.display().to_string(),
            source,
        })?;
        let json = serde_json::to_string_pretty(index).map_err(|source| SessionError::Json {
            path: path.display().to_string(),
            source,
        })?;
        xcpc_storage::write_atomic(&path, json.as_bytes()).map_err(|source| SessionError::Io {
            path: path.display().to_string(),
            source,
        })
    }

    /// Creates a new session in the workspace's bucket (or `_global`) and writes its initial `Header`.
    pub fn create_session(
        &self,
        workspace_root: Option<&Path>,
        provider_id: Option<&str>,
        model_id: Option<&str>,
    ) -> Result<SessionHeader, SessionError> {
        let bucket_id = self.ensure_bucket(workspace_root)?;
        let session_id = new_session_id();
        let created_at = Utc::now().to_rfc3339();
        let header = SessionHeader {
            session_id: session_id.clone(),
            bucket_id: bucket_id.clone(),
            title: String::new(),
            created_at: created_at.clone(),
            provider_id: provider_id.map(str::to_owned),
            model_id: model_id.map(str::to_owned),
        };
        let event = SessionEvent::Header {
            session_id: header.session_id.clone(),
            bucket_id: header.bucket_id.clone(),
            title: header.title.clone(),
            created_at,
            provider_id: header.provider_id.clone(),
            model_id: header.model_id.clone(),
        };
        let path = self.session_path(&bucket_id, &session_id)?;
        let mut line = serde_json::to_string(&event).map_err(|source| SessionError::Json {
            path: path.display().to_string(),
            source,
        })?;
        line.push('\n');
        xcpc_storage::write_atomic(&path, line.as_bytes()).map_err(|source| SessionError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if let Some(stamp) = file_stamp(&path) {
            let summary = derive_summary(&bucket_id, &session_id, std::slice::from_ref(&event));
            let (has_header_title, has_user_message) =
                summary_flags_from_events(std::slice::from_ref(&event));
            self.upsert_summary_index_entry(
                &bucket_id,
                &session_id,
                SessionIndexEntry {
                    len: stamp.len,
                    mtime_secs: stamp.mtime_secs,
                    mtime_nanos: stamp.mtime_nanos,
                    has_header_title,
                    has_user_message,
                    summary,
                },
            );
        }
        Ok(header)
    }

    /// Lists all sessions in the workspace's bucket (or `_global`), sorted newest active first.
    pub fn list_sessions(
        &self,
        workspace_root: Option<&Path>,
    ) -> Result<Vec<SessionSummary>, SessionError> {
        let bucket_id = bucket_id_for_workspace(workspace_root);
        self.list_sessions_in_bucket(&bucket_id)
    }

    /// Lists all sessions in an explicit `bucket_id`, sorted newest active first.
    pub fn list_sessions_in_bucket(
        &self,
        bucket_id: &str,
    ) -> Result<Vec<SessionSummary>, SessionError> {
        let dir = self.bucket_dir(bucket_id)?;
        let entries = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(SessionError::Io {
                    path: dir.display().to_string(),
                    source,
                });
            }
        };

        let loaded_index = self.read_summary_index(bucket_id);
        let mut dirty = loaded_index.is_none();
        let mut index = loaded_index.unwrap_or_default();
        let mut seen_ids = HashSet::new();
        let mut summaries = Vec::new();

        for entry in entries {
            let entry = entry.map_err(|source| SessionError::Io {
                path: dir.display().to_string(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            seen_ids.insert(stem.to_owned());

            let stamp = file_stamp(&path);
            if let Some(stamp) = stamp
                && let Some(cached) = index.sessions.get(stem)
                && cached.matches_stamp(stamp)
            {
                summaries.push(cached.summary.clone());
                continue;
            }

            if let Ok(record) = self.load_session(bucket_id, stem) {
                if let Some(stamp) = stamp {
                    let (has_header_title, has_user_message) =
                        summary_flags_from_events(&record.events);
                    index.sessions.insert(
                        stem.to_owned(),
                        SessionIndexEntry {
                            len: stamp.len,
                            mtime_secs: stamp.mtime_secs,
                            mtime_nanos: stamp.mtime_nanos,
                            has_header_title,
                            has_user_message,
                            summary: record.summary.clone(),
                        },
                    );
                    dirty = true;
                }
                summaries.push(record.summary);
            } else if index.sessions.remove(stem).is_some() {
                dirty = true;
            }
        }

        let before_prune = index.sessions.len();
        index.sessions.retain(|id, _| seen_ids.contains(id));
        if index.sessions.len() != before_prune {
            dirty = true;
        }

        if dirty
            && (!index.sessions.is_empty()
                || self.summary_index_path(bucket_id).is_ok_and(|p| p.exists()))
        {
            let _ = self.write_summary_index(bucket_id, &index);
        }

        summaries.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| b.created_at.cmp(&a.created_at))
                .then_with(|| b.session_id.cmp(&a.session_id))
        });
        Ok(summaries)
    }

    /// Loads a full session record (summary + all events) from `<bucket_id>/<session_id>.jsonl`.
    pub fn load_session(
        &self,
        bucket_id: &str,
        session_id: &str,
    ) -> Result<SessionRecord, SessionError> {
        let path = self.session_path(bucket_id, session_id)?;
        #[cfg(test)]
        LOAD_SESSION_READ_COUNT.with(|c| c.set(c.get() + 1));
        let raw = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(SessionError::SessionNotFound(session_id.to_owned()));
            }
            Err(source) => {
                return Err(SessionError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };

        let mut events = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let ev: SessionEvent =
                serde_json::from_str(trimmed).map_err(|source| SessionError::Json {
                    path: path.display().to_string(),
                    source,
                })?;
            events.push(ev);
        }

        let summary = derive_summary(bucket_id, session_id, &events);
        Ok(SessionRecord { summary, events })
    }

    /// Deletes a session JSONL file from `<bucket_id>`.
    pub fn delete_session(&self, bucket_id: &str, session_id: &str) -> Result<(), SessionError> {
        let path = self.session_path(bucket_id, session_id)?;
        match fs::remove_file(&path) {
            Ok(()) => {
                self.remove_summary_index_entry(bucket_id, session_id);
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(SessionError::SessionNotFound(session_id.to_owned()))
            }
            Err(source) => Err(SessionError::Io {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    /// Appends a single immutable [`SessionEvent`] line to `<bucket_id>/<session_id>.jsonl`.
    pub fn append_event(
        &self,
        bucket_id: &str,
        session_id: &str,
        event: &SessionEvent,
    ) -> Result<(), SessionError> {
        let path = self.session_path(bucket_id, session_id)?;
        if !path.is_file() {
            return Err(SessionError::SessionNotFound(session_id.to_owned()));
        }
        let mut line = serde_json::to_string(event).map_err(|source| SessionError::Json {
            path: path.display().to_string(),
            source,
        })?;
        line.push('\n');

        let mut file = OpenOptions::new()
            .append(true)
            .open(&path)
            .map_err(|source| SessionError::Io {
                path: path.display().to_string(),
                source,
            })?;
        file.write_all(line.as_bytes())
            .and_then(|()| file.flush())
            .map_err(|source| SessionError::Io {
                path: path.display().to_string(),
                source,
            })?;

        if let Some(stamp) = file_stamp(&path) {
            if let Some(mut index) = self.read_summary_index(bucket_id)
                && let Some(entry) = index.sessions.get_mut(session_id)
            {
                apply_event_to_index_entry(entry, event);
                entry.set_stamp(stamp);
                let _ = self.write_summary_index(bucket_id, &index);
            } else if let Ok(record) = self.load_session(bucket_id, session_id) {
                let (has_header_title, has_user_message) =
                    summary_flags_from_events(&record.events);
                self.upsert_summary_index_entry(
                    bucket_id,
                    session_id,
                    SessionIndexEntry {
                        len: stamp.len,
                        mtime_secs: stamp.mtime_secs,
                        mtime_nanos: stamp.mtime_nanos,
                        has_header_title,
                        has_user_message,
                        summary: record.summary,
                    },
                );
            }
        }
        Ok(())
    }

    /// Truncates a session immediately before the `UserMessage` matching `user_message_id`,
    /// appends the edited `UserMessage`, and atomically rewrites the JSONL file.
    pub fn truncate_from_user_message(
        &self,
        bucket_id: &str,
        session_id: &str,
        user_message_id: &str,
        edited_text: String,
        edited_images: Vec<BlobRef>,
        edited_view_context: Option<ActiveViewContext>,
    ) -> Result<SessionRecord, SessionError> {
        let mut record = self.load_session(bucket_id, session_id)?;
        let Some(pos) = record.events.iter().position(|ev| {
            matches!(
                ev,
                SessionEvent::UserMessage { id, .. } if id == user_message_id
            )
        }) else {
            return Err(SessionError::MessageNotFound(
                user_message_id.to_owned(),
                session_id.to_owned(),
            ));
        };

        record.events.truncate(pos);
        record.events.push(SessionEvent::UserMessage {
            id: user_message_id.to_owned(),
            text: edited_text,
            images: edited_images,
            view_context: edited_view_context,
            created_at: Utc::now().to_rfc3339(),
        });

        let path = self.session_path(bucket_id, session_id)?;
        let mut buf = String::new();
        for ev in &record.events {
            let line = serde_json::to_string(ev).map_err(|source| SessionError::Json {
                path: path.display().to_string(),
                source,
            })?;
            buf.push_str(&line);
            buf.push('\n');
        }
        xcpc_storage::write_atomic(&path, buf.as_bytes()).map_err(|source| SessionError::Io {
            path: path.display().to_string(),
            source,
        })?;

        record.summary = derive_summary(bucket_id, session_id, &record.events);
        if let Some(stamp) = file_stamp(&path) {
            let (has_header_title, has_user_message) = summary_flags_from_events(&record.events);
            self.upsert_summary_index_entry(
                bucket_id,
                session_id,
                SessionIndexEntry {
                    len: stamp.len,
                    mtime_secs: stamp.mtime_secs,
                    mtime_nanos: stamp.mtime_nanos,
                    has_header_title,
                    has_user_message,
                    summary: record.summary.clone(),
                },
            );
        }
        Ok(record)
    }

    fn summary_index_path(&self, bucket_id: &str) -> Result<PathBuf, SessionError> {
        Ok(self
            .bucket_dir(bucket_id)?
            .join(BUCKET_SUMMARY_INDEX_FILE_NAME))
    }

    fn read_summary_index(&self, bucket_id: &str) -> Option<BucketSummaryIndex> {
        let path = self.summary_index_path(bucket_id).ok()?;
        let raw = fs::read_to_string(&path).ok()?;
        let index: BucketSummaryIndex = serde_json::from_str(&raw).ok()?;
        (index.version == SUMMARY_INDEX_VERSION).then_some(index)
    }

    fn write_summary_index(
        &self,
        bucket_id: &str,
        index: &BucketSummaryIndex,
    ) -> Result<(), SessionError> {
        let path = self.summary_index_path(bucket_id)?;
        let json = serde_json::to_string(index).map_err(|source| SessionError::Json {
            path: path.display().to_string(),
            source,
        })?;
        xcpc_storage::write_atomic(&path, json.as_bytes()).map_err(|source| SessionError::Io {
            path: path.display().to_string(),
            source,
        })
    }

    fn upsert_summary_index_entry(
        &self,
        bucket_id: &str,
        session_id: &str,
        entry: SessionIndexEntry,
    ) {
        let mut index = self.read_summary_index(bucket_id).unwrap_or_default();
        index.sessions.insert(session_id.to_owned(), entry);
        let _ = self.write_summary_index(bucket_id, &index);
    }

    fn remove_summary_index_entry(&self, bucket_id: &str, session_id: &str) {
        if let Some(mut index) = self.read_summary_index(bucket_id)
            && index.sessions.remove(session_id).is_some()
        {
            let _ = self.write_summary_index(bucket_id, &index);
        }
    }

    /// Stores raw image bytes under `<bucket_dir>/blobs/<sha256>.<ext>` (content-addressed).
    pub fn store_blob(
        &self,
        bucket_id: &str,
        bytes: &[u8],
        ext: &str,
    ) -> Result<BlobRef, SessionError> {
        let clean_ext = sanitize_ext(ext)?;
        let sha256 = xcpc_storage::content_hash(bytes);
        let rel_path = format!("{BLOBS_DIR_NAME}/{sha256}.{clean_ext}");
        let blobs_dir = self.bucket_dir(bucket_id)?.join(BLOBS_DIR_NAME);
        let dest = blobs_dir.join(format!("{sha256}.{clean_ext}"));

        if !dest.is_file() {
            fs::create_dir_all(&blobs_dir).map_err(|source| SessionError::Io {
                path: blobs_dir.display().to_string(),
                source,
            })?;
            xcpc_storage::write_atomic(&dest, bytes).map_err(|source| SessionError::Io {
                path: dest.display().to_string(),
                source,
            })?;
        }

        Ok(BlobRef {
            sha256,
            mime: mime_for_ext(&clean_ext).to_owned(),
            ext: clean_ext,
            rel_path,
        })
    }

    /// Loads raw image bytes for `blob` from `<bucket_dir>/blobs/<sha256>.<ext>`.
    pub fn load_blob(&self, bucket_id: &str, blob: &BlobRef) -> Result<Vec<u8>, SessionError> {
        validate_sha256(&blob.sha256)?;
        let clean_ext = sanitize_ext(&blob.ext)?;
        let path = self
            .bucket_dir(bucket_id)?
            .join(BLOBS_DIR_NAME)
            .join(format!("{}.{clean_ext}", blob.sha256));
        match fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(SessionError::BlobNotFound(blob.rel_path.clone()))
            }
            Err(source) => Err(SessionError::Io {
                path: path.display().to_string(),
                source,
            }),
        }
    }
}

fn derive_summary(bucket_id: &str, session_id: &str, events: &[SessionEvent]) -> SessionSummary {
    let mut header_title = String::new();
    let mut created_at = String::new();
    let mut updated_at = String::new();
    let mut provider_id = None;
    let mut model_id = None;
    let mut first_user_text: Option<&str> = None;
    let mut message_count = 0usize;

    for ev in events {
        let ts = ev.created_at();
        if !ts.is_empty() && (updated_at.is_empty() || ts >= updated_at.as_str()) {
            updated_at = ts.to_owned();
        }
        match ev {
            SessionEvent::Header {
                title,
                created_at: header_created,
                provider_id: pid,
                model_id: mid,
                ..
            } => {
                if !title.trim().is_empty() {
                    header_title = title.clone();
                }
                created_at = header_created.clone();
                provider_id = pid.clone();
                model_id = mid.clone();
            }
            SessionEvent::UserMessage { text, .. } => {
                message_count += 1;
                if first_user_text.is_none() {
                    first_user_text = Some(text.as_str());
                }
            }
            SessionEvent::AssistantMessage { .. } => {
                message_count += 1;
            }
            _ => {}
        }
    }

    let title = if !header_title.is_empty() {
        header_title
    } else if let Some(text) = first_user_text {
        auto_title_from_text(text)
    } else {
        String::new()
    };

    if updated_at.is_empty() {
        updated_at = created_at.clone();
    }

    SessionSummary {
        session_id: session_id.to_owned(),
        bucket_id: bucket_id.to_owned(),
        title,
        created_at,
        updated_at,
        message_count,
        provider_id,
        model_id,
    }
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(UNIX_EPOCH).ok()?;
    Some(FileStamp {
        len: meta.len(),
        mtime_secs: dur.as_secs(),
        mtime_nanos: dur.subsec_nanos(),
    })
}

fn summary_flags_from_events(events: &[SessionEvent]) -> (bool, bool) {
    let mut has_header_title = false;
    let mut has_user_message = false;
    for ev in events {
        match ev {
            SessionEvent::Header { title, .. } if !title.trim().is_empty() => {
                has_header_title = true;
            }
            SessionEvent::UserMessage { .. } => {
                has_user_message = true;
            }
            _ => {}
        }
    }
    (has_header_title, has_user_message)
}

fn apply_event_to_index_entry(entry: &mut SessionIndexEntry, event: &SessionEvent) {
    let ts = event.created_at();
    if !ts.is_empty()
        && (entry.summary.updated_at.is_empty() || ts >= entry.summary.updated_at.as_str())
    {
        entry.summary.updated_at = ts.to_owned();
    }
    match event {
        SessionEvent::Header {
            title,
            created_at,
            provider_id,
            model_id,
            ..
        } => {
            if !title.trim().is_empty() {
                entry.summary.title = title.clone();
                entry.has_header_title = true;
            }
            entry.summary.created_at = created_at.clone();
            entry.summary.provider_id = provider_id.clone();
            entry.summary.model_id = model_id.clone();
            if entry.summary.updated_at.is_empty() {
                entry.summary.updated_at = entry.summary.created_at.clone();
            }
        }
        SessionEvent::UserMessage { text, .. } => {
            entry.summary.message_count += 1;
            if !entry.has_user_message {
                entry.has_user_message = true;
                if !entry.has_header_title {
                    entry.summary.title = auto_title_from_text(text);
                }
            }
        }
        SessionEvent::AssistantMessage { .. } => {
            entry.summary.message_count += 1;
        }
        _ => {}
    }
}

fn validate_safe_id(id: &str) -> Result<(), SessionError> {
    if id.is_empty()
        || id == "."
        || id == ".."
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(SessionError::InvalidId(id.to_owned()));
    }
    Ok(())
}

fn validate_sha256(hash: &str) -> Result<(), SessionError> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(SessionError::InvalidId(hash.to_owned()));
    }
    Ok(())
}

fn sanitize_ext(ext: &str) -> Result<String, SessionError> {
    let trimmed = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > 10
        || !trimmed.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err(SessionError::InvalidId(ext.to_owned()));
    }
    Ok(trimmed)
}

fn mime_for_ext(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_id_and_index_mapping_for_workspace_and_global() {
        let data_dir = tempfile::tempdir().unwrap();
        let ws_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());

        assert_eq!(bucket_id_for_workspace(None), GLOBAL_BUCKET_ID);

        let ws_bucket = store.ensure_bucket(Some(ws_dir.path())).unwrap();
        assert_eq!(ws_bucket.len(), 16);
        assert!(ws_bucket.chars().all(|c| c.is_ascii_hexdigit()));

        let index = store.read_bucket_index().unwrap();
        let canonical = xcpc_storage::canonicalize_clean(ws_dir.path()).unwrap();
        assert_eq!(
            index.get(&ws_bucket).map(String::as_str),
            Some(canonical.to_string_lossy().as_ref())
        );

        // Global bucket does not pollute index.json.
        let global_bucket = store.ensure_bucket(None).unwrap();
        assert_eq!(global_bucket, GLOBAL_BUCKET_ID);
        assert!(
            !store
                .read_bucket_index()
                .unwrap()
                .contains_key(GLOBAL_BUCKET_ID)
        );
    }

    #[test]
    fn blob_store_and_load_deduplicates_by_sha256() {
        let data_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());
        let bucket = store.ensure_bucket(None).unwrap();

        let png_bytes = b"\x89PNG\r\n\x1a\nfake-image-payload";
        let b1 = store.store_blob(&bucket, png_bytes, ".PNG").unwrap();
        let b2 = store.store_blob(&bucket, png_bytes, "png").unwrap();
        assert_eq!(b1, b2);
        assert_eq!(b1.ext, "png");
        assert_eq!(b1.mime, "image/png");
        assert_eq!(b1.sha256.len(), 64);
        assert!(b1.rel_path.starts_with("blobs/"));

        let loaded = store.load_blob(&bucket, &b1).unwrap();
        assert_eq!(loaded, png_bytes);
    }

    #[test]
    fn auto_title_truncates_to_24_unicode_chars() {
        let short = auto_title_from_text("  帮我检查 A 题版面  ");
        assert_eq!(short, "帮我检查 A 题版面");

        let long = "这是一段非常长的中文提问内容用来验证自动标题是否严格截取前二十四个字符而不会截断半个字符";
        let title = auto_title_from_text(long);
        assert_eq!(title.chars().count(), AUTO_TITLE_MAX_CHARS);
        assert_eq!(title, "这是一段非常长的中文提问内容用来验证自动标题是否");

        let multiline = "第一行\n\n  第二行\t第三行";
        assert_eq!(auto_title_from_text(multiline), "第一行 第二行 第三行");
    }

    #[test]
    fn create_append_list_order_and_delete_sessions() {
        let data_dir = tempfile::tempdir().unwrap();
        let ws_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());

        let s1 = store
            .create_session(Some(ws_dir.path()), Some("deepseek"), Some("deepseek-chat"))
            .unwrap();
        let s2 = store
            .create_session(Some(ws_dir.path()), Some("openai"), Some("gpt-5"))
            .unwrap();

        // Append an earlier event to s2, then a later event to s1 so s1 is newest active.
        store
            .append_event(
                &s2.bucket_id,
                &s2.session_id,
                &SessionEvent::UserMessage {
                    id: "m-2".to_owned(),
                    text: "Second session question".to_owned(),
                    images: Vec::new(),
                    view_context: None,
                    created_at: "2026-12-08T10:00:00Z".to_owned(),
                },
            )
            .unwrap();
        store
            .append_event(
                &s1.bucket_id,
                &s1.session_id,
                &SessionEvent::UserMessage {
                    id: "m-1".to_owned(),
                    text: "帮我检查一下 A 题的样例和公式排版".to_owned(),
                    images: Vec::new(),
                    view_context: None,
                    created_at: "2099-01-01T00:00:00Z".to_owned(),
                },
            )
            .unwrap();
        store
            .append_event(
                &s1.bucket_id,
                &s1.session_id,
                &SessionEvent::AssistantMessage {
                    id: "m-a1".to_owned(),
                    text: "好的，我先编译检查。".to_owned(),
                    thinking: Some("Checking statement layout".to_owned()),
                    encrypted_content: Some("enc_blob_123".to_owned()),
                    tool_calls: vec![StoredToolCall {
                        id: "call_1".to_owned(),
                        name: "xcpc".to_owned(),
                        arguments_json: r#"{"action":"compile_and_diagnose"}"#.to_owned(),
                        extra_content: Some(
                            serde_json::json!({"google": {"thought_signature": "sig"}}),
                        ),
                    }],
                    created_at: "2099-01-01T00:00:01Z".to_owned(),
                },
            )
            .unwrap();

        let list = store.list_sessions(Some(ws_dir.path())).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].session_id, s1.session_id);
        assert_eq!(list[0].title, "帮我检查一下 A 题的样例和公式排版");
        assert_eq!(list[0].message_count, 2);
        assert_eq!(list[1].session_id, s2.session_id);

        // Verify round-trip of encrypted_content and extra_content.
        let loaded = store.load_session(&s1.bucket_id, &s1.session_id).unwrap();
        assert_eq!(loaded.events.len(), 3);
        match &loaded.events[2] {
            SessionEvent::AssistantMessage {
                encrypted_content,
                tool_calls,
                ..
            } => {
                assert_eq!(encrypted_content.as_deref(), Some("enc_blob_123"));
                assert_eq!(tool_calls.len(), 1);
                assert!(tool_calls[0].extra_content.is_some());
            }
            other => panic!("unexpected event: {other:?}"),
        }

        store.delete_session(&s2.bucket_id, &s2.session_id).unwrap();
        assert_eq!(store.list_sessions(Some(ws_dir.path())).unwrap().len(), 1);
    }

    #[test]
    fn truncate_from_user_message_rewrites_atomically_for_edit_and_resend() {
        let data_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());
        let header = store
            .create_session(None, Some("openai"), Some("gpt-5"))
            .unwrap();

        for ev in [
            SessionEvent::UserMessage {
                id: "u1".to_owned(),
                text: "First question".to_owned(),
                images: Vec::new(),
                view_context: None,
                created_at: "2026-12-08T10:00:01Z".to_owned(),
            },
            SessionEvent::AssistantMessage {
                id: "a1".to_owned(),
                text: "First answer".to_owned(),
                thinking: None,
                encrypted_content: None,
                tool_calls: Vec::new(),
                created_at: "2026-12-08T10:00:02Z".to_owned(),
            },
            SessionEvent::UserMessage {
                id: "u2".to_owned(),
                text: "Second question (typo)".to_owned(),
                images: Vec::new(),
                view_context: None,
                created_at: "2026-12-08T10:00:03Z".to_owned(),
            },
            SessionEvent::AssistantMessage {
                id: "a2".to_owned(),
                text: "Second answer (should be dropped)".to_owned(),
                thinking: None,
                encrypted_content: None,
                tool_calls: Vec::new(),
                created_at: "2026-12-08T10:00:04Z".to_owned(),
            },
        ] {
            store
                .append_event(&header.bucket_id, &header.session_id, &ev)
                .unwrap();
        }

        let updated = store
            .truncate_from_user_message(
                &header.bucket_id,
                &header.session_id,
                "u2",
                "Second question (edited)".to_owned(),
                Vec::new(),
                None,
            )
            .unwrap();

        // Header + u1 + a1 + edited u2 = 4 events; a2 is gone.
        assert_eq!(updated.events.len(), 4);
        match updated.events.last().unwrap() {
            SessionEvent::UserMessage { id, text, .. } => {
                assert_eq!(id, "u2");
                assert_eq!(text, "Second question (edited)");
            }
            other => panic!("unexpected last event: {other:?}"),
        }

        // Verify persisted file matches.
        let reloaded = store
            .load_session(&header.bucket_id, &header.session_id)
            .unwrap();
        assert_eq!(reloaded.events.len(), 4);
    }

    #[test]
    fn effective_events_slices_from_latest_compact_checkpoint_forward() {
        let events = vec![
            SessionEvent::Header {
                session_id: "s-1".to_owned(),
                bucket_id: "_global".to_owned(),
                title: String::new(),
                created_at: "2026-12-08T10:00:00Z".to_owned(),
                provider_id: None,
                model_id: None,
            },
            SessionEvent::UserMessage {
                id: "u1".to_owned(),
                text: "Old question 1".to_owned(),
                images: Vec::new(),
                view_context: None,
                created_at: "2026-12-08T10:00:01Z".to_owned(),
            },
            SessionEvent::CompactCheckpoint {
                summary: "Summary #1".to_owned(),
                created_at: "2026-12-08T10:01:00Z".to_owned(),
            },
            SessionEvent::UserMessage {
                id: "u2".to_owned(),
                text: "Middle question".to_owned(),
                images: Vec::new(),
                view_context: None,
                created_at: "2026-12-08T10:02:00Z".to_owned(),
            },
            SessionEvent::CompactCheckpoint {
                summary: "Summary #2 (latest)".to_owned(),
                created_at: "2026-12-08T10:03:00Z".to_owned(),
            },
            SessionEvent::UserMessage {
                id: "u3".to_owned(),
                text: "Newest question".to_owned(),
                images: Vec::new(),
                view_context: None,
                created_at: "2026-12-08T10:04:00Z".to_owned(),
            },
        ];

        // Without any checkpoint, all events are returned.
        assert_eq!(effective_events(&events[..2]).len(), 2);

        // With multiple checkpoints, slice starts at the latest checkpoint while full history stays intact.
        let slice = effective_events(&events);
        assert_eq!(slice.len(), 2);
        match &slice[0] {
            SessionEvent::CompactCheckpoint { summary, .. } => {
                assert_eq!(summary, "Summary #2 (latest)");
            }
            other => panic!("expected CompactCheckpoint, got {other:?}"),
        }
        match &slice[1] {
            SessionEvent::UserMessage { id, .. } => assert_eq!(id, "u3"),
            other => panic!("expected UserMessage, got {other:?}"),
        }
        assert_eq!(events.len(), 6);
    }

    #[test]
    fn user_message_view_context_round_trips_and_omits_when_none() {
        let data_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());
        let header = store
            .create_session(None, Some("openai"), Some("gpt-5"))
            .unwrap();

        let ctx = ActiveViewContext {
            kind: "studio:contest".to_owned(),
            id: Some("icpc-2026".to_owned()),
            path: Some("contests/icpc-2026/".to_owned()),
            title: Some("ICPC 2026".to_owned()),
            problem_code: Some("B".to_owned()),
        };

        store
            .append_event(
                &header.bucket_id,
                &header.session_id,
                &SessionEvent::UserMessage {
                    id: "u-ctx".to_owned(),
                    text: "检查一下这道题的样例".to_owned(),
                    images: Vec::new(),
                    view_context: Some(ctx.clone()),
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                },
            )
            .unwrap();

        store
            .append_event(
                &header.bucket_id,
                &header.session_id,
                &SessionEvent::UserMessage {
                    id: "u-plain".to_owned(),
                    text: "纯文本消息".to_owned(),
                    images: Vec::new(),
                    view_context: None,
                    created_at: "2026-12-09T00:01:00Z".to_owned(),
                },
            )
            .unwrap();

        // Raw JSONL omits `view_context` when None and keeps `text` strictly raw.
        let jsonl = fs::read_to_string(
            data_dir
                .path()
                .join("ai")
                .join("sessions")
                .join(&header.bucket_id)
                .join(format!("{}.jsonl", header.session_id)),
        )
        .unwrap();
        let lines: Vec<&str> = jsonl.lines().collect();
        assert!(lines[1].contains("\"view_context\""));
        assert!(!lines[2].contains("view_context"));

        let loaded = store
            .load_session(&header.bucket_id, &header.session_id)
            .unwrap();
        // Auto-derived title uses raw user text, never `<current_view ... />`.
        assert_eq!(loaded.summary.title, "检查一下这道题的样例");
        match &loaded.events[1] {
            SessionEvent::UserMessage {
                text, view_context, ..
            } => {
                assert_eq!(text, "检查一下这道题的样例");
                assert_eq!(view_context.as_ref(), Some(&ctx));
            }
            other => panic!("unexpected event: {other:?}"),
        }
        match &loaded.events[2] {
            SessionEvent::UserMessage {
                text, view_context, ..
            } => {
                assert_eq!(text, "纯文本消息");
                assert_eq!(view_context, &None);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn active_view_context_tag_is_single_line_and_escaped() {
        let ctx = ActiveViewContext {
            kind: "practice".to_owned(),
            id: Some("cf-1000-a".to_owned()),
            path: Some("@practice/cf/1000A/".to_owned()),
            title: Some("Line1\n\"Quoted\" <Tag> & More".to_owned()),
            problem_code: None,
        };
        let tag = ctx.to_prompt_tag();
        assert!(!tag.contains('\n'));
        assert!(!tag.contains('\r'));
        assert!(tag.starts_with("<current_view kind=\"practice\" "));
        assert!(tag.ends_with(" />"));
        assert!(tag.contains("id=\"cf-1000-a\""));
        assert!(tag.contains("path=\"@practice/cf/1000A/\""));
        assert!(tag.contains("title=\"Line1 &quot;Quoted&quot; &lt;Tag&gt; &amp; More\""));

        // Empty or incomplete contexts normalize to None.
        assert!(
            ActiveViewContext {
                kind: "   ".to_owned(),
                id: Some("x".to_owned()),
                path: None,
                title: None,
                problem_code: None,
            }
            .normalized()
            .is_none()
        );
        assert!(
            ActiveViewContext {
                kind: "note".to_owned(),
                id: Some(" ".to_owned()),
                path: None,
                title: Some("Title only".to_owned()),
                problem_code: None,
            }
            .normalized()
            .is_none()
        );
    }

    #[test]
    fn warm_summary_index_lists_without_reading_jsonl_and_tracks_mutations() {
        let data_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());

        let h1 = store
            .create_session(None, Some("openai"), Some("gpt-5"))
            .unwrap();
        let h2 = store
            .create_session(None, Some("anthropic"), Some("claude-4"))
            .unwrap();

        let bucket = GLOBAL_BUCKET_ID;
        let idx_path = store.summary_index_path(bucket).unwrap();
        assert!(
            idx_path.is_file(),
            "sessions.json should be created on create_session"
        );

        // Append events to h1 and h2 (including large tool output and assistant messages).
        let u1_id = new_message_id();
        store
            .append_event(
                bucket,
                &h1.session_id,
                &SessionEvent::UserMessage {
                    id: u1_id.clone(),
                    text: "第一条提问   带换行\n继续".to_owned(),
                    images: vec![],
                    view_context: None,
                    created_at: "2026-06-01T10:00:01Z".to_owned(),
                },
            )
            .unwrap();
        store
            .append_event(
                bucket,
                &h1.session_id,
                &SessionEvent::AssistantMessage {
                    id: new_message_id(),
                    text: "回答内容".to_owned(),
                    thinking: Some("thinking...".to_owned()),
                    encrypted_content: None,
                    tool_calls: vec![],
                    created_at: "2026-06-01T10:00:02Z".to_owned(),
                },
            )
            .unwrap();
        store
            .append_event(
                bucket,
                &h1.session_id,
                &SessionEvent::ToolResult {
                    tool_call_id: "tc1".to_owned(),
                    name: "read_file".to_owned(),
                    output: "x".repeat(64 * 1024),
                    blob: None,
                    duration_ms: 5,
                    is_error: false,
                    created_at: "2026-06-01T10:00:03Z".to_owned(),
                },
            )
            .unwrap();
        store
            .append_event(
                bucket,
                &h2.session_id,
                &SessionEvent::UserMessage {
                    id: new_message_id(),
                    text: "第二会话问题".to_owned(),
                    images: vec![],
                    view_context: None,
                    created_at: "2026-06-01T11:00:00Z".to_owned(),
                },
            )
            .unwrap();

        // Warm listing must perform ZERO load_session (.jsonl) reads!
        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let listed = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(
            LOAD_SESSION_READ_COUNT.with(|c| c.get()),
            0,
            "warm list_sessions_in_bucket must not read .jsonl files"
        );
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].session_id, h2.session_id);
        assert_eq!(listed[1].session_id, h1.session_id);

        // Verify exact parity with load_session / derive_summary.
        for s in &listed {
            let full = store.load_session(bucket, &s.session_id).unwrap();
            assert_eq!(s, &full.summary);
        }

        // Truncate h1 and verify index stays synchronized without .jsonl reads on next list.
        let truncated = store
            .truncate_from_user_message(
                bucket,
                &h1.session_id,
                &u1_id,
                "修改后的第一条提问".to_owned(),
                vec![],
                None,
            )
            .unwrap();
        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let after_trunc = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(LOAD_SESSION_READ_COUNT.with(|c| c.get()), 0);
        let h1_after = after_trunc
            .iter()
            .find(|s| s.session_id == h1.session_id)
            .unwrap();
        assert_eq!(h1_after, &truncated.summary);

        // Delete h2 and verify index prunes it with zero .jsonl reads on next list.
        store.delete_session(bucket, &h2.session_id).unwrap();
        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let after_del = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(LOAD_SESSION_READ_COUNT.with(|c| c.get()), 0);
        assert_eq!(after_del.len(), 1);
        assert_eq!(after_del[0].session_id, h1.session_id);
    }

    #[test]
    fn summary_index_self_heals_on_missing_corrupt_and_external_edits() {
        let data_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());
        let bucket = GLOBAL_BUCKET_ID;

        let h1 = store.create_session(None, Some("p1"), Some("m1")).unwrap();
        let h2 = store.create_session(None, Some("p2"), Some("m2")).unwrap();
        let idx_path = store.summary_index_path(bucket).unwrap();

        // 1. Corrupt sessions.json -> transparently rebuilds from .jsonl files.
        fs::write(&idx_path, "{ not valid json").unwrap();
        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let rebuilt = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(LOAD_SESSION_READ_COUNT.with(|c| c.get()), 2);
        assert_eq!(rebuilt.len(), 2);

        // Next call is warm again (0 reads).
        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let warm = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(LOAD_SESSION_READ_COUNT.with(|c| c.get()), 0);
        assert_eq!(warm, rebuilt);

        // 2. Delete sessions.json -> rebuilds on next list.
        fs::remove_file(&idx_path).unwrap();
        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let rebuilt2 = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(LOAD_SESSION_READ_COUNT.with(|c| c.get()), 2);
        assert_eq!(rebuilt2, rebuilt);

        // 3. Externally edit only h1.jsonl -> only h1 is re-derived (1 read, not 2).
        let h1_path = store.session_path(bucket, &h1.session_id).unwrap();
        let extra = SessionEvent::UserMessage {
            id: "ext-u1".to_owned(),
            text: "外部追加消息".to_owned(),
            images: vec![],
            view_context: None,
            created_at: "2099-07-01T00:00:00Z".to_owned(),
        };
        let mut line = serde_json::to_string(&extra).unwrap();
        line.push('\n');
        let mut f = OpenOptions::new().append(true).open(&h1_path).unwrap();
        f.write_all(line.as_bytes()).unwrap();
        f.flush().unwrap();

        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let after_edit = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(
            LOAD_SESSION_READ_COUNT.with(|c| c.get()),
            1,
            "only externally modified .jsonl should be re-derived"
        );
        assert_eq!(after_edit[0].session_id, h1.session_id);
        assert_eq!(after_edit[0].title, "外部追加消息");
        assert_eq!(after_edit[0].message_count, 1);

        // 4. Externally delete h2.jsonl and add a malformed .jsonl -> prunes h2 and skips malformed.
        fs::remove_file(store.session_path(bucket, &h2.session_id).unwrap()).unwrap();
        fs::write(
            store
                .bucket_dir(bucket)
                .unwrap()
                .join("corrupt-session.jsonl"),
            "{ broken json line\n",
        )
        .unwrap();
        let after_ext_del = store.list_sessions_in_bucket(bucket).unwrap();
        assert_eq!(after_ext_del.len(), 1);
        assert_eq!(after_ext_del[0].session_id, h1.session_id);
    }

    #[test]
    fn warm_listing_stays_fast_with_50_large_transcripts() {
        let data_dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(data_dir.path());
        let bucket = GLOBAL_BUCKET_ID;
        let large_output = "A".repeat(128 * 1024);

        for i in 0..50 {
            let h = store
                .create_session(None, Some("openai"), Some("gpt-5"))
                .unwrap();
            store
                .append_event(
                    bucket,
                    &h.session_id,
                    &SessionEvent::UserMessage {
                        id: format!("u-{i}"),
                        text: format!("Session question #{i}"),
                        images: vec![],
                        view_context: None,
                        created_at: format!("2026-06-01T00:{:02}:00Z", i),
                    },
                )
                .unwrap();
            store
                .append_event(
                    bucket,
                    &h.session_id,
                    &SessionEvent::ToolResult {
                        tool_call_id: format!("tc-{i}"),
                        name: "run_cmd".to_owned(),
                        output: large_output.clone(),
                        blob: None,
                        duration_ms: 10,
                        is_error: false,
                        created_at: format!("2026-06-01T00:{:02}:01Z", i),
                    },
                )
                .unwrap();
        }

        LOAD_SESSION_READ_COUNT.with(|c| c.set(0));
        let start = std::time::Instant::now();
        let listed = store.list_sessions_in_bucket(bucket).unwrap();
        let elapsed = start.elapsed();

        assert_eq!(listed.len(), 50);
        assert_eq!(LOAD_SESSION_READ_COUNT.with(|c| c.get()), 0);
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "expected warm 50-session listing to be fast, took {elapsed:?}"
        );
    }
}
