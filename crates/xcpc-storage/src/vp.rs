//! Workspace-resident Virtual Participation (VP) sessions (`training/vp/<session_id>.json`).
//!
//! Each VP session is stored in its own pretty-printed UTF-8 JSON file under
//! `<workspace>/training/vp/<session_id>.json` so multi-machine Git sync merges cleanly
//! without SQLite conflicts.

use std::collections::BTreeMap;
use std::fs;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::watcher::SELF_DELETE_SENTINEL;
use crate::{Error, Result, Workspace, io};

/// Workspace-relative directory storing per-session VP JSON files.
pub const TRAINING_VP_DIR: &str = "training/vp";

/// Current schema version for `training/vp/<session_id>.json`.
pub const VP_SCHEMA_VERSION: u32 = 1;

/// Maximum length of a VP session ID.
const MAX_VP_SESSION_ID_LEN: usize = 128;

fn default_vp_schema_version() -> u32 {
    VP_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

fn default_rule_set() -> String {
    "original".to_owned()
}

fn default_vp_run_source() -> String {
    "manual".to_owned()
}

/// Validates that `id` is a safe VP session identifier usable as a single filename stem
/// across Linux, macOS, and Windows: non-empty, `<= 128` chars, starting with an ASCII
/// alphanumeric character, and containing only ASCII letters, digits, `-`, and `_`.
pub fn check_vp_session_id(id: &str) -> Result<()> {
    let valid = !id.is_empty()
        && id.len() <= MAX_VP_SESSION_ID_LEN
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(Error::Invalid {
            path: format!("{TRAINING_VP_DIR}/{id}.json"),
            message: format!("invalid VP session id {id:?}: must match [A-Za-z0-9][A-Za-z0-9_-]*"),
        });
    }
    Ok(())
}

/// Converts a legacy or arbitrary VP session ID (e.g. `vp:a1b2c3d4`) into a safe filename
/// stem accepted by [`check_vp_session_id`].
pub fn sanitize_vp_session_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_VP_SESSION_ID_LEN));
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= MAX_VP_SESSION_ID_LEN {
            break;
        }
    }
    let trimmed = out.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if trimmed.is_empty() {
        "vp-session".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Single submission recorded inside a workspace VP session file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceVpRun {
    pub id: String,
    pub problem_index: usize,
    pub timestamp_seconds: u64,
    pub status: String,
    #[serde(default = "default_vp_run_source")]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_run_id: Option<String>,
    /// Forward-compatible container preserving unknown JSON fields on round-trips.
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

/// Portable JSON representation of one VP session under `training/vp/<session_id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceVpSessionFile {
    #[serde(default = "default_vp_schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub contest_id: String,
    pub contest_title: String,
    pub team_name: String,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub elapsed_seconds: u64,
    #[serde(default = "default_true")]
    pub apply_freeze: bool,
    #[serde(default = "default_rule_set")]
    pub rule_set: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_rank: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_medal: Option<String>,
    #[serde(default)]
    pub solved_count: u32,
    #[serde(default)]
    pub penalty_minutes: u64,
    #[serde(default)]
    pub runs: Vec<WorkspaceVpRun>,
    /// Forward-compatible container preserving unknown JSON fields on round-trips.
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

impl WorkspaceVpSessionFile {
    /// Sorts `runs` deterministically by `(timestamp_seconds, id)` for clean Git diffs.
    pub fn sort_runs(&mut self) {
        self.runs.sort_by(|a, b| {
            a.timestamp_seconds
                .cmp(&b.timestamp_seconds)
                .then_with(|| a.id.cmp(&b.id))
        });
    }
}

impl Workspace {
    /// Returns the workspace-relative path `training/vp/<session_id>.json` after validating `session_id`.
    pub fn vp_session_rel_path(session_id: &str) -> Result<String> {
        check_vp_session_id(session_id)?;
        Ok(format!("{TRAINING_VP_DIR}/{session_id}.json"))
    }

    /// Returns `true` if `training/vp/` contains at least one `.json` session file.
    pub fn has_vp_session_files(&self) -> bool {
        let Ok(dir) = self.resolve(TRAINING_VP_DIR) else {
            return false;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        entries.flatten().any(|e| {
            e.path().is_file()
                && e.path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
    }

    /// Reads one VP session file `training/vp/<session_id>.json`, returning `Ok(None)` if absent.
    pub fn read_vp_session(&self, session_id: &str) -> Result<Option<WorkspaceVpSessionFile>> {
        let rel = Self::vp_session_rel_path(session_id)?;
        let text = match self.read_text(&rel) {
            Ok(t) => t,
            Err(Error::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut parsed: WorkspaceVpSessionFile =
            serde_json::from_str(&text).map_err(|e| Error::Invalid {
                path: rel,
                message: format!("invalid VP session JSON: {e}"),
            })?;
        parsed.sort_runs();
        Ok(Some(parsed))
    }

    /// Lists all VP session files in `training/vp/`, sorted newest first (`started_at DESC, id ASC`).
    pub fn list_vp_sessions(&self) -> Result<Vec<WorkspaceVpSessionFile>> {
        let dir = self.resolve(TRAINING_VP_DIR)?;
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => {
                return Err(Error::Io {
                    path: TRAINING_VP_DIR.to_owned(),
                    source: e,
                });
            }
        };

        let mut sessions = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !ext.eq_ignore_ascii_case("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if check_vp_session_id(stem).is_err() {
                continue;
            }
            let rel = format!("{TRAINING_VP_DIR}/{stem}.json");
            let text = self.read_text(&rel)?;
            let mut parsed: WorkspaceVpSessionFile =
                serde_json::from_str(&text).map_err(|e| Error::Invalid {
                    path: rel,
                    message: format!("invalid VP session JSON: {e}"),
                })?;
            parsed.sort_runs();
            sessions.push(parsed);
        }

        sessions.sort_by(|a, b| {
            b.started_at
                .cmp(&a.started_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(sessions)
    }

    /// Atomically writes `training/vp/<session.id>.json` with `runs` sorted by
    /// `(timestamp_seconds, id)`. Refuses writes on read-only workspaces.
    pub fn write_vp_session(&self, session: &WorkspaceVpSessionFile) -> Result<()> {
        let rel = Self::vp_session_rel_path(&session.id)?;
        let mut normalized = session.clone();
        if normalized.schema_version == 0 {
            normalized.schema_version = VP_SCHEMA_VERSION;
        }
        normalized.sort_runs();
        let mut bytes = serde_json::to_vec_pretty(&normalized).map_err(|e| Error::Invalid {
            path: rel.clone(),
            message: format!("failed to serialize VP session JSON: {e}"),
        })?;
        bytes.push(b'\n');
        self.write(&rel, &bytes)
    }

    /// Deletes `training/vp/<session_id>.json`. Returns `Ok(true)` if removed, `Ok(false)` if absent.
    pub fn delete_vp_session(&self, session_id: &str) -> Result<bool> {
        let rel = Self::vp_session_rel_path(session_id)?;
        self.check_writable(&rel)?;
        let abs = self.resolve(&rel)?;
        if !abs.is_file() {
            return Ok(false);
        }
        if let Some(tracker) = &self.self_writes {
            tracker.record(&rel, SELF_DELETE_SENTINEL);
        }
        match fs::remove_file(&abs) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(tracker) = &self.self_writes {
                    tracker.unrecord(&rel);
                }
                Ok(false)
            }
            Err(e) => {
                if let Some(tracker) = &self.self_writes {
                    tracker.unrecord(&rel);
                }
                Err(io(rel, e))
            }
        }
    }
}
