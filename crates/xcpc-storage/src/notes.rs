//! 笔记 (Phase 10 §4): Memos-style notes, one Markdown file per note under `notes/`.
//!
//! - A note is `notes/<id>.md`; new notes are named after their local creation time
//!   (`YYYYMMDD-HHmmss`), but any `notes/*.md` written by another tool is a note too (its file
//!   stem is its id).
//! - The frontmatter holds `created`, `updated` (ISO-8601) and `links`; every other field
//!   (`title`, `kind`, ... from other tools) is kept as it is on rewrite.
//! - Tags are inline `#tag`s in the body (code and math excluded), united with a frontmatter
//!   `tags` field when present; the app never writes frontmatter tags.
//! - Pasted images live in `notes/assets/` and the body refers to them as `assets/<name>`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Local, NaiveDateTime, SecondsFormat, TimeZone};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::assets::is_windows_reserved_name;
use crate::watcher::SELF_DELETE_SENTINEL;
use crate::{Error, Result, Workspace, io, system_time_to_rfc3339_utc};

/// Workspace-relative directory holding the notes.
pub const NOTES_DIR: &str = "notes";
/// Workspace-relative directory holding the notes' pasted images and attachments.
pub const NOTES_ASSETS_DIR: &str = "notes/assets";
/// Maximum size in bytes allowed when importing a local note attachment (50 MiB).
pub const MAX_NOTE_ASSET_BYTES: u64 = 50 * 1024 * 1024;

/// The objects a note is about, by kind (Phase 10 §4.1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteLinks {
    /// Problem identities: `board:<contest>/<label>` or `<platform>:<key>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
    /// VP session ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vps: Vec<String>,
    /// Wiki document uids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wikis: Vec<String>,
    /// Skill tree node ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Snippet slugs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snippets: Vec<String>,
}

/// The link kinds, as they are spelled in `links` (and in `<kind>:<target>` filters).
pub const NOTE_LINK_KINDS: [&str; 5] = ["problems", "vps", "wikis", "skills", "snippets"];

impl NoteLinks {
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    /// The targets of `kind` (one of [`NOTE_LINK_KINDS`]).
    pub fn of(&self, kind: &str) -> &[String] {
        match kind {
            "problems" => &self.problems,
            "vps" => &self.vps,
            "wikis" => &self.wikis,
            "skills" => &self.skills,
            "snippets" => &self.snippets,
            _ => &[],
        }
    }

    fn of_mut(&mut self, kind: &str) -> Option<&mut Vec<String>> {
        match kind {
            "problems" => Some(&mut self.problems),
            "vps" => Some(&mut self.vps),
            "wikis" => Some(&mut self.wikis),
            "skills" => Some(&mut self.skills),
            "snippets" => Some(&mut self.snippets),
            _ => None,
        }
    }

    /// Adds `target` under `kind` unless it is there already; unknown kinds are ignored.
    pub fn add(&mut self, kind: &str, target: &str) {
        let target = target.trim();
        if target.is_empty() {
            return;
        }
        if let Some(list) = self.of_mut(kind)
            && !list.iter().any(|t| t == target)
        {
            list.push(target.to_owned());
        }
    }

    /// Every `(kind, target)` pair.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, &str)> {
        NOTE_LINK_KINDS
            .into_iter()
            .flat_map(move |k| self.of(k).iter().map(move |t| (k, t.as_str())))
    }

    /// Trimmed, without blanks or repeats.
    pub fn normalized(&self) -> NoteLinks {
        let mut out = NoteLinks::default();
        for (k, t) in self.iter() {
            out.add(k, t);
        }
        out
    }
}

/// Metadata returned when an image or attachment is imported into `notes/assets/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteAssetImport {
    /// Note-relative path used in Markdown body (`assets/<file_name>`).
    pub rel_path: String,
    /// Final sanitized file name under `notes/assets/`.
    pub file_name: String,
    /// Whether the asset has an image extension (`png`, `jpg`, `jpeg`, `webp`, `gif`, `svg`).
    pub is_image: bool,
    /// File size in bytes.
    pub size: u64,
}

/// One note as the app and the CLI / MCP see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    /// The file stem (`notes/<id>.md`).
    pub id: String,
    /// ISO-8601 creation time.
    pub created: String,
    /// ISO-8601 time of the last edit.
    pub updated: String,
    /// Whether this note is pinned to the top of the timeline (`pinned: true` in frontmatter).
    #[serde(default)]
    pub pinned: bool,
    pub links: NoteLinks,
    /// Inline `#tag`s of the body (without `#`), then frontmatter tags, in order, once each.
    pub tags: Vec<String>,
    /// The Markdown body (no frontmatter).
    pub body: String,
}

impl Note {
    /// Unix seconds of `created` (0 when unreadable), for ordering.
    pub fn created_unix(&self) -> i64 {
        DateTime::parse_from_rfc3339(&self.created)
            .map(|d| d.timestamp())
            .unwrap_or(0)
    }

    /// Whether this note links at least one object of `kind` (`problem`/`problems`, `vp`/`vps`,
    /// `contest`/`contests`, `board`, `wiki`/`wikis`, `skill`/`skills`, `snippet`/`snippets`).
    pub fn matches_link_kind(&self, kind: &str) -> bool {
        match kind.trim().to_ascii_lowercase().trim_end_matches(':') {
            "problem" | "problems" => !self.links.problems.is_empty(),
            "vp" | "vps" => !self.links.vps.is_empty(),
            "contest" | "contests" => {
                !self.links.vps.is_empty()
                    || self.links.problems.iter().any(|p| p.starts_with("board:"))
            }
            "board" => self.links.problems.iter().any(|p| p.starts_with("board:")),
            "wiki" | "wikis" => !self.links.wikis.is_empty(),
            "skill" | "skills" => !self.links.skills.is_empty(),
            "snippet" | "snippets" => !self.links.snippets.is_empty(),
            _ => false,
        }
    }

    fn matches_link_kind_term(&self, kind: &str, term_lower: &str) -> bool {
        if term_lower.is_empty() {
            return self.matches_link_kind(kind);
        }
        match kind {
            "problem" | "problems" => self
                .links
                .problems
                .iter()
                .any(|p| p.to_lowercase().contains(term_lower)),
            "vp" | "vps" => self
                .links
                .vps
                .iter()
                .any(|v| v.to_lowercase().contains(term_lower)),
            "contest" | "contests" => {
                self.links
                    .vps
                    .iter()
                    .any(|v| v.to_lowercase().contains(term_lower))
                    || self.links.problems.iter().any(|p| {
                        p.strip_prefix("board:")
                            .is_some_and(|rest| rest.to_lowercase().contains(term_lower))
                    })
            }
            "board" => self.links.problems.iter().any(|p| {
                p.strip_prefix("board:")
                    .is_some_and(|rest| rest.to_lowercase().contains(term_lower))
            }),
            "wiki" | "wikis" => self
                .links
                .wikis
                .iter()
                .any(|w| w.to_lowercase().contains(term_lower)),
            "skill" | "skills" => self
                .links
                .skills
                .iter()
                .any(|s| s.to_lowercase().contains(term_lower)),
            "snippet" | "snippets" => self
                .links
                .snippets
                .iter()
                .any(|s| s.to_lowercase().contains(term_lower)),
            _ => false,
        }
    }

    fn matches_token(&self, body_lower: &str, token_lower: &str) -> bool {
        if let Some((prefix, rest)) = token_lower.split_once(':')
            && is_link_kind_alias(prefix)
        {
            return self.matches_link_kind_term(prefix, rest) || body_lower.contains(token_lower);
        }
        if body_lower.contains(token_lower) {
            return true;
        }
        let tag_needle = token_lower.strip_prefix('#').unwrap_or(token_lower);
        if !tag_needle.is_empty()
            && self
                .tags
                .iter()
                .any(|t| t.to_lowercase().contains(tag_needle))
        {
            return true;
        }
        self.links.iter().any(|(kind, target)| {
            target.to_lowercase().contains(token_lower)
                || format!("{kind}:{target}")
                    .to_lowercase()
                    .contains(token_lower)
        })
    }

    /// Whitespace-separated multi-term AND match across body, `#tag`s, and linked objects
    /// (including `<kind>:<term>` prefixes such as `problem:`, `contest:`, `wiki:`, `snippets:`, `board:`).
    pub fn matches_query(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return true;
        }
        let body_lower = self.body.to_lowercase();
        query.split_whitespace().all(|raw| {
            let token = raw.to_lowercase();
            self.matches_token(&body_lower, &token)
        })
    }
}

/// Whether `prefix` is a recognized link-kind filter alias.
pub fn is_link_kind_alias(prefix: &str) -> bool {
    matches!(
        prefix.trim().to_ascii_lowercase().trim_end_matches(':'),
        "problem"
            | "problems"
            | "vp"
            | "vps"
            | "contest"
            | "contests"
            | "board"
            | "wiki"
            | "wikis"
            | "skill"
            | "skills"
            | "snippet"
            | "snippets"
    )
}

/// The notes of a workspace with their reverse links (target → notes) and tag counts.
#[derive(Debug, Clone, Default)]
pub struct NotesIndex {
    /// Pinned notes first, then unpinned; newest first (by `created`, then id) within each group.
    pub notes: Vec<Note>,
    backlinks: HashMap<(&'static str, String), Vec<usize>>,
}

impl NotesIndex {
    pub fn new(mut notes: Vec<Note>) -> Self {
        notes.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.created_unix().cmp(&a.created_unix()))
                .then_with(|| b.id.cmp(&a.id))
        });
        let mut backlinks: HashMap<(&'static str, String), Vec<usize>> = HashMap::new();
        for (i, note) in notes.iter().enumerate() {
            for (kind, target) in note.links.iter() {
                backlinks
                    .entry((kind, target.to_owned()))
                    .or_default()
                    .push(i);
            }
        }
        Self { notes, backlinks }
    }

    /// Number of pinned notes in the workspace.
    pub fn pinned_count(&self) -> usize {
        self.notes.iter().filter(|n| n.pinned).count()
    }

    /// Searches notes using multi-term AND query, optional tag, optional link-kind prefix,
    /// and optional pinned filter, preserving pinned-first + newest-first order.
    pub fn search(
        &self,
        query: &str,
        tag: Option<&str>,
        link_kind: Option<&str>,
        pinned: Option<bool>,
    ) -> Vec<&Note> {
        let tag = tag
            .map(|t| t.trim().trim_start_matches('#'))
            .filter(|t| !t.is_empty());
        let link_kind = link_kind.map(str::trim).filter(|k| !k.is_empty());
        self.notes
            .iter()
            .filter(|n| pinned.is_none_or(|p| n.pinned == p))
            .filter(|n| n.matches_query(query))
            .filter(|n| tag.is_none_or(|t| n.tags.iter().any(|x| x == t)))
            .filter(|n| link_kind.is_none_or(|k| n.matches_link_kind(k)))
            .collect()
    }

    /// Indices (into `notes`) of the notes linking `target` under `kind`, pinned then newest first.
    pub fn linking(&self, kind: &str, target: &str) -> &[usize] {
        NOTE_LINK_KINDS
            .into_iter()
            .find(|k| *k == kind)
            .and_then(|k| self.backlinks.get(&(k, target.to_owned())))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Every linked `(kind, target)` with how many notes link it.
    pub fn link_counts(&self) -> impl Iterator<Item = (&'static str, &str, usize)> {
        self.backlinks
            .iter()
            .map(|((k, t), v)| (*k, t.as_str(), v.len()))
    }

    /// Every tag with how many notes carry it, most used first (then by name).
    pub fn tag_counts(&self) -> Vec<(String, usize)> {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for note in &self.notes {
            for tag in &note.tags {
                *counts.entry(tag.as_str()).or_default() += 1;
            }
        }
        let mut out: Vec<(String, usize)> =
            counts.into_iter().map(|(t, n)| (t.to_owned(), n)).collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    pub fn get(&self, id: &str) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NoteFileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

/// In-memory mtime/size cache for [`NotesIndex`], avoiding full-disk re-reads and re-parses
/// when `notes/*.md` files have not changed.
#[derive(Debug, Default)]
pub(crate) struct NotesCache {
    entries: HashMap<String, (NoteFileStamp, Note)>,
    last_index: Option<Arc<NotesIndex>>,
    parse_count: u64,
}

impl NotesCache {
    pub(crate) fn invalidate_note(&mut self, id: &str) {
        self.entries.remove(id);
        self.last_index = None;
    }

    #[cfg(test)]
    pub(crate) fn parse_count(&self) -> u64 {
        self.parse_count
    }
}

/// Whether `id` can name a note file: one plain file stem.
pub fn check_note_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id.len() <= 160
        && !id.starts_with('.')
        && !id
            .chars()
            .any(|c| matches!(c, '/' | '\\') || c.is_control());
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid {
            path: format!("{NOTES_DIR}/{id}.md"),
            message: format!("invalid note id {id:?}"),
        })
    }
}

fn note_rel(id: &str) -> String {
    format!("{NOTES_DIR}/{id}.md")
}

impl Workspace {
    /// Ids of every `notes/*.md` (hidden files and sub-directories skipped), unsorted.
    pub fn note_ids(&self) -> Result<Vec<String>> {
        let dir = self.resolve(NOTES_DIR)?;
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(NOTES_DIR, e)),
        };
        let mut ids = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Some(stem) = name.strip_suffix(".md") else {
                continue;
            };
            if check_note_id(stem).is_err() || !entry.path().is_file() {
                continue;
            }
            ids.push(stem.to_owned());
        }
        Ok(ids)
    }

    /// Reads one note.
    pub fn read_note(&self, id: &str) -> Result<Note> {
        check_note_id(id)?;
        let rel = note_rel(id);
        let raw = self.read_text(&rel)?;
        let mtime = fs::metadata(self.resolve(&rel)?)
            .and_then(|m| m.modified())
            .map(system_time_to_rfc3339_utc)
            .ok();
        Ok(parse_note(id, &raw, mtime.as_deref()))
    }

    /// Every note, pinned first then newest first, with reverse links. Uses an in-memory
    /// mtime/size cache so unchanged `.md` files are not re-read or re-parsed, and returns
    /// a shared `Arc<NotesIndex>` so warm calls avoid deep-cloning note bodies and backlinks.
    /// Unreadable files are skipped.
    pub fn notes_index_shared(&self) -> Result<Arc<NotesIndex>> {
        let dir = self.resolve(NOTES_DIR)?;
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let empty = Arc::new(NotesIndex::default());
                if let Ok(mut cache) = self.notes_cache.lock() {
                    cache.entries.clear();
                    cache.last_index = Some(Arc::clone(&empty));
                }
                return Ok(empty);
            }
            Err(e) => return Err(io(NOTES_DIR, e)),
        };

        let mut current_stamps: HashMap<String, NoteFileStamp> = HashMap::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Some(stem) = name.strip_suffix(".md") else {
                continue;
            };
            if check_note_id(stem).is_err() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            current_stamps.insert(
                stem.to_owned(),
                NoteFileStamp {
                    modified: meta.modified().ok(),
                    len: meta.len(),
                },
            );
        }

        let mut cache = self.notes_cache.lock().unwrap();
        let unchanged = cache.last_index.is_some()
            && cache.entries.len() == current_stamps.len()
            && current_stamps
                .iter()
                .all(|(id, stamp)| cache.entries.get(id).is_some_and(|(s, _)| s == stamp));
        if unchanged && let Some(idx) = cache.last_index.as_ref() {
            return Ok(Arc::clone(idx));
        }

        let current_ids: HashSet<&str> = current_stamps.keys().map(String::as_str).collect();
        cache
            .entries
            .retain(|id, _| current_ids.contains(id.as_str()));

        let mut to_read: Vec<(String, NoteFileStamp)> = Vec::new();
        for (id, stamp) in current_stamps {
            if !cache.entries.get(&id).is_some_and(|(s, _)| s == &stamp) {
                to_read.push((id, stamp));
            }
        }

        // Drop lock while doing filesystem reads/parses.
        drop(cache);
        let mut freshly_parsed: Vec<(String, NoteFileStamp, Option<Note>)> =
            Vec::with_capacity(to_read.len());
        for (id, stamp) in to_read {
            let parsed = self.read_note(&id).ok();
            freshly_parsed.push((id, stamp, parsed));
        }

        let mut cache = self.notes_cache.lock().unwrap();
        for (id, stamp, parsed) in freshly_parsed {
            cache.parse_count += 1;
            match parsed {
                Some(note) => {
                    cache.entries.insert(id, (stamp, note));
                }
                None => {
                    cache.entries.remove(&id);
                }
            }
        }
        let notes: Vec<Note> = cache.entries.values().map(|(_, n)| n.clone()).collect();
        let idx = Arc::new(NotesIndex::new(notes));
        cache.last_index = Some(Arc::clone(&idx));
        Ok(idx)
    }

    /// Every note, pinned first then newest first, with reverse links. Uses an in-memory
    /// mtime/size cache so unchanged `.md` files are not re-read or re-parsed. Unreadable
    /// files are skipped.
    pub fn notes_index(&self) -> Result<NotesIndex> {
        self.notes_index_shared().map(|idx| (*idx).clone())
    }

    /// Creates a note (`id = None`) or rewrites the body of `id`; `links = Some` replaces its
    /// links. Unknown frontmatter fields and existing `pinned` state stay; `updated` becomes now.
    /// Written atomically.
    pub fn write_note(
        &self,
        id: Option<&str>,
        body: &str,
        links: Option<&NoteLinks>,
    ) -> Result<Note> {
        self.write_note_with_pinned(id, body, links, None)
    }

    /// Creates or rewrites a note, optionally setting or clearing `pinned: true` in frontmatter
    /// (`Some(true)` writes `pinned: true`; `Some(false)` removes the key; `None` preserves
    /// existing state for edits and omits the key for new notes).
    pub fn write_note_with_pinned(
        &self,
        id: Option<&str>,
        body: &str,
        links: Option<&NoteLinks>,
        pinned: Option<bool>,
    ) -> Result<Note> {
        let body = body.trim_matches(|c| c == '\n' || c == '\r').trim_end();
        if let Some(id) = id {
            check_note_id(id)?;
        }
        let _lock = self.lock_scope("notes")?;
        let now = Local::now();
        let stamp = now.to_rfc3339_opts(SecondsFormat::Secs, false);
        let (id, mut map) = match id {
            Some(id) => {
                let rel = note_rel(id);
                let raw = self.read_text(&rel)?;
                let (yaml, _) = split_frontmatter(&raw);
                let map = match yaml {
                    Some(y) => parse_mapping(y).ok_or_else(|| Error::Invalid {
                        path: rel.clone(),
                        message: "the frontmatter is not a YAML mapping".to_owned(),
                    })?,
                    None => Map::new(),
                };
                (id.to_owned(), map)
            }
            None => {
                let mut at = now;
                let id = loop {
                    let candidate = at.format("%Y%m%d-%H%M%S").to_string();
                    if !self.resolve(&note_rel(&candidate))?.exists() {
                        break candidate;
                    }
                    at += chrono::Duration::seconds(1);
                };
                let mut map = Map::new();
                map.insert("created".into(), stamp.clone().into());
                (id, map)
            }
        };
        let rel = note_rel(&id);
        self.check_writable(&rel)?;
        if body.is_empty() {
            return Err(Error::Invalid {
                path: rel,
                message: "a note cannot be empty".to_owned(),
            });
        }
        if !map.contains_key("created") {
            map.insert("created".into(), stamp.clone().into());
        }
        map.insert("updated".into(), stamp.into());
        if let Some(pin) = pinned {
            if pin {
                map.insert("pinned".into(), Value::Bool(true));
            } else {
                map.remove("pinned");
            }
        }
        if let Some(links) = links {
            let links = links.normalized();
            if links.is_empty() {
                map.remove("links");
            } else {
                let value = serde_json::to_value(&links).map_err(|e| Error::Invalid {
                    path: rel.clone(),
                    message: e.to_string(),
                })?;
                map.insert("links".into(), value);
            }
        }
        let yaml = serde_saphyr::to_string(&Value::Object(map)).map_err(|e| Error::Invalid {
            path: rel.clone(),
            message: e.to_string(),
        })?;
        let text = format!("---\n{yaml}---\n\n{body}\n");
        self.write(&rel, text.as_bytes())?;
        if let Ok(mut cache) = self.notes_cache.lock() {
            cache.invalidate_note(&id);
        }
        self.read_note(&id)
    }

    /// Sets or clears `pinned: true` on an existing note atomically without altering its body,
    /// links, `created` timestamp, or unknown frontmatter fields.
    pub fn set_note_pinned(&self, id: &str, pinned: bool) -> Result<Note> {
        check_note_id(id)?;
        let rel = note_rel(id);
        self.check_writable(&rel)?;
        let _lock = self.lock_scope("notes")?;
        let raw = self.read_text(&rel)?;
        let (yaml, body) = split_frontmatter(&raw);
        let mut map = match yaml {
            Some(y) => parse_mapping(y).ok_or_else(|| Error::Invalid {
                path: rel.clone(),
                message: "the frontmatter is not a YAML mapping".to_owned(),
            })?,
            None => Map::new(),
        };
        if !map.contains_key("created") {
            let fallback = created_from_id(id)
                .unwrap_or_else(|| Local::now().to_rfc3339_opts(SecondsFormat::Secs, false));
            map.insert("created".into(), fallback.into());
        }
        if pinned {
            map.insert("pinned".into(), Value::Bool(true));
        } else {
            map.remove("pinned");
        }
        let body = body.trim_matches(|c| c == '\n' || c == '\r').trim_end();
        let yaml = serde_saphyr::to_string(&Value::Object(map)).map_err(|e| Error::Invalid {
            path: rel.clone(),
            message: e.to_string(),
        })?;
        let text = format!("---\n{yaml}---\n\n{body}\n");
        self.write(&rel, text.as_bytes())?;
        if let Ok(mut cache) = self.notes_cache.lock() {
            cache.invalidate_note(id);
        }
        self.read_note(id)
    }

    /// Deletes a note (its images stay in `notes/assets/`).
    pub fn delete_note(&self, id: &str) -> Result<()> {
        check_note_id(id)?;
        let rel = note_rel(id);
        self.check_writable(&rel)?;
        let _lock = self.lock_scope("notes")?;
        let path = self.resolve(&rel)?;
        if !path.is_file() {
            return Err(Error::NotFound(rel));
        }
        if let Some(tracker) = &self.self_writes {
            tracker.record(&rel, SELF_DELETE_SENTINEL);
        }
        fs::remove_file(&path).map_err(|e| {
            if let Some(tracker) = &self.self_writes {
                tracker.unrecord(&rel);
            }
            io(&rel, e)
        })?;
        if let Ok(mut cache) = self.notes_cache.lock() {
            cache.invalidate_note(id);
        }
        Ok(())
    }

    /// Writes a pasted image to `notes/assets/<stem>.<ext>` (a free name) and returns the path
    /// a note's body uses for it (`assets/<name>`).
    pub fn write_note_asset(&self, stem: &str, ext: &str, bytes: &[u8]) -> Result<String> {
        let stem = sanitize_asset_stem(stem);
        let ext = sanitize_asset_ext(ext);
        let imported = self.write_note_asset_parts(&stem, ext.as_deref(), bytes)?;
        Ok(imported.rel_path)
    }

    /// Atomically writes raw bytes of an image or attachment into `notes/assets/` with
    /// filename sanitization, collision avoidance, and workspace sandbox enforcement.
    pub fn import_note_asset_bytes(
        &self,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<NoteAssetImport> {
        self.check_writable(NOTES_ASSETS_DIR)?;
        if bytes.len() as u64 > MAX_NOTE_ASSET_BYTES {
            return Err(Error::Invalid {
                path: NOTES_ASSETS_DIR.to_owned(),
                message: format!(
                    "attachment is too large ({} bytes, max {} bytes)",
                    bytes.len(),
                    MAX_NOTE_ASSET_BYTES
                ),
            });
        }
        let base_name = Path::new(file_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment");
        let base_path = Path::new(base_name);
        let raw_stem = base_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment");
        let raw_ext = base_path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let stem = sanitize_asset_stem(raw_stem);
        let ext = sanitize_asset_ext(raw_ext);
        self.write_note_asset_parts(&stem, ext.as_deref(), bytes)
    }

    /// Atomically copies a local image or attachment file into `notes/assets/` and returns its
    /// note-relative path (`assets/<name>`) and metadata. Enforces read-only, file-type, size,
    /// collision-avoidance, and workspace sandbox checks.
    pub fn import_note_asset_file(&self, source_path: impl AsRef<Path>) -> Result<NoteAssetImport> {
        self.check_writable(NOTES_ASSETS_DIR)?;
        let src = source_path.as_ref();
        let meta = fs::metadata(src).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(src.display().to_string()),
            _ => io(src.display(), e),
        })?;
        if !meta.is_file() {
            return Err(Error::Invalid {
                path: src.display().to_string(),
                message: "attachment source is not a regular file".to_owned(),
            });
        }
        if meta.len() > MAX_NOTE_ASSET_BYTES {
            return Err(Error::Invalid {
                path: src.display().to_string(),
                message: format!(
                    "attachment is too large ({} bytes, max {} bytes)",
                    meta.len(),
                    MAX_NOTE_ASSET_BYTES
                ),
            });
        }
        let bytes = fs::read(src).map_err(|e| io(src.display(), e))?;
        let file_name = src
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment");
        self.import_note_asset_bytes(file_name, &bytes)
    }

    fn write_note_asset_parts(
        &self,
        stem: &str,
        ext: Option<&str>,
        bytes: &[u8],
    ) -> Result<NoteAssetImport> {
        self.check_writable(NOTES_ASSETS_DIR)?;
        let _lock = self.lock_scope("notes-assets")?;
        let is_image = ext.is_some_and(is_note_image_ext);
        for n in 1u32..=10_000 {
            let name = match (n, ext) {
                (1, Some(ext)) => format!("{stem}.{ext}"),
                (n, Some(ext)) => format!("{stem}-{n}.{ext}"),
                (1, None) => stem.to_owned(),
                (n, None) => format!("{stem}-{n}"),
            };
            let rel = format!("{NOTES_ASSETS_DIR}/{name}");
            if self.resolve(&rel)?.symlink_metadata().is_err() {
                self.write(&rel, bytes)?;
                return Ok(NoteAssetImport {
                    rel_path: format!("assets/{name}"),
                    file_name: name,
                    is_image,
                    size: bytes.len() as u64,
                });
            }
        }
        Err(Error::Invalid {
            path: NOTES_ASSETS_DIR.to_owned(),
            message: "too many assets with the same name".to_owned(),
        })
    }
}

/// Whether `ext` (without leading dot) is an image extension supported inline in notes.
pub fn is_note_image_ext(ext: &str) -> bool {
    matches!(
        ext.trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg"
    )
}

fn sanitize_asset_stem(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if out.chars().count() >= 80 {
            break;
        }
        if ch.is_alphanumeric() || ch == '_' {
            out.push(ch);
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '.') && !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches(['-', '_']);
    if trimmed.is_empty() || is_windows_reserved_name(trimmed) {
        "attachment".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn sanitize_asset_ext(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// The frontmatter's YAML (when the file opens with `---`) and the body after it.
fn split_frontmatter(raw: &str) -> (Option<&str>, &str) {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let Some(rest) = raw
        .strip_prefix("---\n")
        .or_else(|| raw.strip_prefix("---\r\n"))
    else {
        return (None, raw);
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if bare == "---" || bare == "..." {
            return (Some(&rest[..offset]), &rest[offset + line.len()..]);
        }
        offset += line.len();
    }
    (None, raw)
}

fn parse_mapping(yaml: &str) -> Option<Map<String, Value>> {
    if yaml.trim().is_empty() {
        return Some(Map::new());
    }
    match serde_saphyr::from_str::<Value>(yaml).ok()? {
        Value::Object(m) => Some(m),
        Value::Null => Some(Map::new()),
        _ => None,
    }
}

fn yaml_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn yaml_strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(seq)) => seq.iter().filter_map(yaml_str).collect(),
        Some(other) => yaml_str(other)
            .map(|s| {
                s.split([',', ' '])
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

/// The creation time a note's id spells (`YYYYMMDD-HHmmss`, local time).
fn created_from_id(id: &str) -> Option<String> {
    let stamp = id.get(..15)?;
    let naive = NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S").ok()?;
    let local = Local.from_local_datetime(&naive).earliest()?;
    Some(local.to_rfc3339_opts(SecondsFormat::Secs, false))
}

fn parse_note(id: &str, raw: &str, mtime: Option<&str>) -> Note {
    let (yaml, body) = split_frontmatter(raw);
    let map = yaml.and_then(parse_mapping);
    // A frontmatter that is not a mapping is shown as text rather than lost from view.
    let body = if yaml.is_some() && map.is_none() {
        raw
    } else {
        body
    };
    let map = map.unwrap_or_default();
    let fallback = || {
        created_from_id(id)
            .or_else(|| mtime.map(str::to_owned))
            .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_owned())
    };
    let created = map
        .get("created")
        .and_then(yaml_str)
        .unwrap_or_else(fallback);
    let updated = map
        .get("updated")
        .and_then(yaml_str)
        .or_else(|| mtime.map(str::to_owned))
        .unwrap_or_else(|| created.clone());
    let links = map
        .get("links")
        .and_then(|v| serde_json::from_value::<NoteLinks>(v.clone()).ok())
        .map(|l| l.normalized())
        .unwrap_or_default();
    let pinned = map.get("pinned").and_then(Value::as_bool).unwrap_or(false);
    let body = body.trim_start_matches(['\n', '\r']).trim_end().to_owned();
    let mut tags = extract_note_tags(&body);
    for t in yaml_strings(map.get("tags")) {
        let t = t.trim_start_matches('#').to_owned();
        if !t.is_empty() && !tags.contains(&t) {
            tags.push(t);
        }
    }
    Note {
        id: id.to_owned(),
        created,
        updated,
        pinned,
        links,
        tags,
        body,
    }
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

fn scan_tags(text: &str, out: &mut Vec<String>) {
    let mut prev: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let starts = c == '#' && !prev.is_some_and(|p| is_tag_char(p) || matches!(p, '#' | '&'));
        prev = Some(c);
        if !starts {
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while let Some(&(j, d)) = chars.peek() {
            if !is_tag_char(d) {
                break;
            }
            end = j + d.len_utf8();
            prev = Some(d);
            chars.next();
        }
        let tag = text[start..end].trim_end_matches(['/', '-']);
        if !tag.is_empty()
            && !tag.chars().all(|c| c.is_ascii_digit())
            && !out.iter().any(|t| t == tag)
        {
            out.push(tag.to_owned());
        }
    }
}

/// The inline `#tag`s of a Markdown body, in order, once each (code spans, code blocks and
/// math excluded; `#1` and `a#b` are not tags).
pub fn extract_note_tags(body: &str) -> Vec<String> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_MATH);
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut in_code_block = false;
    for event in Parser::new_ext(body, opts) {
        match event {
            Event::Text(t) if !in_code_block => buf.push_str(&t),
            Event::Start(Tag::CodeBlock(_)) => in_code_block = true,
            Event::End(TagEnd::CodeBlock) => in_code_block = false,
            _ => {
                scan_tags(&buf, &mut out);
                buf.clear();
            }
        }
    }
    scan_tags(&buf, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("workspace.toml"), "").unwrap();
        let ws = Workspace::open(dir.path(), false).unwrap();
        (dir, ws)
    }

    #[test]
    fn tags_skip_code_math_headings_and_numbers() {
        let body = "# 标题\n\nF 题卡在边界，#dp #线段树 应该先离散化 #dp\n\n`#notatag` $#x$ a#b #1 #a/b/ &#39;\n\n```\n#nope\n```\n";
        assert_eq!(extract_note_tags(body), vec!["dp", "线段树", "a/b"]);
    }

    #[test]
    fn write_read_roundtrip_keeps_unknown_fields() {
        let (dir, ws) = ws();
        let links = NoteLinks {
            vps: vec!["s1".into()],
            problems: vec!["board:c1/F".into(), "board:c1/F".into()],
            ..Default::default()
        };
        let note = ws.write_note(None, "hello #dp\n", Some(&links)).unwrap();
        assert_eq!(note.body, "hello #dp");
        assert_eq!(note.tags, vec!["dp"]);
        assert_eq!(note.links.problems, vec!["board:c1/F"]);
        assert_eq!(note.id.len(), 15);

        // Another tool adds fields; our rewrite keeps them and `created`.
        let path = dir.path().join(format!("notes/{}.md", note.id));
        let raw = fs::read_to_string(&path).unwrap();
        let raw = raw.replacen("---\n", "---\ntitle: Kept\nkind: memo\ntags: [extra]\n", 1);
        fs::write(&path, raw).unwrap();
        let again = ws.write_note(Some(&note.id), "edited", None).unwrap();
        assert_eq!(again.created, note.created);
        assert_eq!(again.links, note.links);
        assert_eq!(again.tags, vec!["extra"]);
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("title: Kept"), "{raw}");
        assert!(raw.contains("kind: memo"), "{raw}");

        let cleared = ws
            .write_note(Some(&note.id), "edited", Some(&NoteLinks::default()))
            .unwrap();
        assert!(cleared.links.is_empty());
        assert!(!fs::read_to_string(&path).unwrap().contains("links"));
    }

    #[test]
    fn foreign_files_and_index() {
        let (dir, ws) = ws();
        fs::create_dir_all(dir.path().join("notes/assets")).unwrap();
        fs::write(dir.path().join("notes/plain.md"), "no frontmatter #x\n").unwrap();
        fs::write(
            dir.path().join("notes/20240101-120000.md"),
            "---\nlinks:\n  wikis: [w1]\n---\nold\n",
        )
        .unwrap();
        fs::write(dir.path().join("notes/.hidden.md"), "x").unwrap();
        let idx = ws.notes_index().unwrap();
        assert_eq!(idx.notes.len(), 2);
        let old = idx.get("20240101-120000").unwrap();
        assert!(old.created.starts_with("2024-01-01T12:00:00"));
        assert_eq!(idx.linking("wikis", "w1").len(), 1);
        assert_eq!(idx.tag_counts(), vec![("x".to_owned(), 1)]);
        ws.delete_note("plain").unwrap();
        assert_eq!(ws.notes_index().unwrap().notes.len(), 1);
    }

    #[test]
    fn read_only_and_empty_are_refused() {
        let (dir, ws) = ws();
        assert!(ws.write_note(None, "  \n", None).is_err());
        let ro = Workspace::open(dir.path(), true).unwrap();
        assert!(matches!(
            ro.write_note(None, "x", None),
            Err(Error::ReadOnly)
        ));
        assert!(check_note_id("../x").is_err());
    }

    #[test]
    fn same_second_ids_do_not_collide() {
        let (_dir, ws) = ws();
        let a = ws.write_note(None, "a", None).unwrap();
        let b = ws.write_note(None, "b", None).unwrap();
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn pinned_roundtrip_omits_false_and_sorts_pinned_first() {
        let (dir, ws) = ws();
        let n1 = ws.write_note(None, "first note", None).unwrap();
        assert!(!n1.pinned);
        let p1 = dir.path().join(format!("notes/{}.md", n1.id));
        assert!(!fs::read_to_string(&p1).unwrap().contains("pinned"));

        // Add unknown field, then pin via set_note_pinned.
        let raw = fs::read_to_string(&p1)
            .unwrap()
            .replacen("---\n", "---\ncustom: keep\n", 1);
        fs::write(&p1, raw).unwrap();

        let pinned = ws.set_note_pinned(&n1.id, true).unwrap();
        assert!(pinned.pinned);
        assert_eq!(pinned.body, "first note");
        let raw_pinned = fs::read_to_string(&p1).unwrap();
        assert!(raw_pinned.contains("pinned: true"), "{raw_pinned}");
        assert!(raw_pinned.contains("custom: keep"), "{raw_pinned}");

        // Regular write_note without explicit pinned keeps pinned: true.
        let edited = ws.write_note(Some(&n1.id), "edited pinned", None).unwrap();
        assert!(edited.pinned);

        // Unpin removes `pinned` key completely from frontmatter.
        let unpinned = ws.set_note_pinned(&n1.id, false).unwrap();
        assert!(!unpinned.pinned);
        let raw_unpinned = fs::read_to_string(&p1).unwrap();
        let (fm_unpinned, _) = split_frontmatter(&raw_unpinned);
        assert!(
            !fm_unpinned.unwrap_or("").contains("pinned"),
            "{raw_unpinned}"
        );

        // Sorting: pinned notes first (newest first), then unpinned (newest first).
        fs::write(
            dir.path().join("notes/20240101-100000.md"),
            "---\ncreated: 2024-01-01T10:00:00Z\npinned: true\n---\nold pinned\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("notes/20250101-100000.md"),
            "---\ncreated: 2025-01-01T10:00:00Z\npinned: true\n---\nnew pinned\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("notes/20260101-100000.md"),
            "---\ncreated: 2026-01-01T10:00:00Z\n---\nnewest unpinned\n",
        )
        .unwrap();
        let idx = ws.notes_index().unwrap();
        assert_eq!(idx.pinned_count(), 2);
        let ids: Vec<&str> = idx.notes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids[0], "20250101-100000");
        assert_eq!(ids[1], "20240101-100000");
        assert!(!idx.notes[2].pinned);
    }

    #[test]
    fn import_note_asset_file_and_bytes_sanitize_dedupe_and_enforce_sandbox() {
        let (dir, ws) = ws();
        let src_dir = tempfile::tempdir().unwrap();
        let img = src_dir.path().join("diagram 1?.PNG");
        fs::write(&img, b"\x89PNG\r\n\x1a\nfake").unwrap();
        let pdf = src_dir.path().join("notes.pdf");
        fs::write(&pdf, b"%PDF-1.7\n").unwrap();

        let first = ws.import_note_asset_file(&img).unwrap();
        assert!(first.is_image);
        assert_eq!(first.file_name, "diagram-1.png");
        assert_eq!(first.rel_path, "assets/diagram-1.png");
        assert_eq!(first.size, 12);
        assert_eq!(
            fs::read(dir.path().join("notes/assets/diagram-1.png")).unwrap(),
            b"\x89PNG\r\n\x1a\nfake"
        );

        // Collision avoidance.
        let second = ws.import_note_asset_file(&img).unwrap();
        assert_eq!(second.file_name, "diagram-1-2.png");
        assert_eq!(second.rel_path, "assets/diagram-1-2.png");

        // Non-image attachment.
        let doc = ws.import_note_asset_file(&pdf).unwrap();
        assert!(!doc.is_image);
        assert_eq!(doc.file_name, "notes.pdf");
        assert_eq!(doc.rel_path, "assets/notes.pdf");

        // Traversal and reserved name sanitization.
        let safe = ws
            .import_note_asset_bytes("../../CON.txt", b"hello")
            .unwrap();
        assert_eq!(safe.file_name, "attachment.txt");
        assert_eq!(safe.rel_path, "assets/attachment.txt");

        // Directory and missing file rejected.
        assert!(ws.import_note_asset_file(src_dir.path()).is_err());
        assert!(matches!(
            ws.import_note_asset_file(src_dir.path().join("nope.png")),
            Err(Error::NotFound(_))
        ));

        // Read-only workspace rejected.
        let ro = Workspace::open(dir.path(), true).unwrap();
        assert!(matches!(
            ro.import_note_asset_file(&img),
            Err(Error::ReadOnly)
        ));
    }

    #[test]
    fn notes_index_mtime_cache_skips_unchanged_and_detects_changes() {
        let (dir, ws) = ws();
        fs::create_dir_all(dir.path().join("notes")).unwrap();
        let a = dir.path().join("notes/20250101-100000.md");
        let b = dir.path().join("notes/20250102-100000.md");
        fs::write(&a, "---\ncreated: 2025-01-01T10:00:00Z\n---\nalpha\n").unwrap();
        fs::write(&b, "---\ncreated: 2025-01-02T10:00:00Z\n---\nbeta\n").unwrap();

        let idx1 = ws.notes_index().unwrap();
        assert_eq!(idx1.notes.len(), 2);
        assert_eq!(ws.notes_cache.lock().unwrap().parse_count(), 2);

        // Second call with no file changes must not re-parse any file.
        let idx2 = ws.notes_index().unwrap();
        assert_eq!(idx2.notes.len(), 2);
        assert_eq!(ws.notes_cache.lock().unwrap().parse_count(), 2);

        // Modifying one file externally re-parses only that file.
        fs::write(
            &a,
            "---\ncreated: 2025-01-01T10:00:00Z\n---\nalpha updated body\n",
        )
        .unwrap();
        let idx3 = ws.notes_index().unwrap();
        assert_eq!(ws.notes_cache.lock().unwrap().parse_count(), 3);
        assert_eq!(
            idx3.get("20250101-100000").unwrap().body,
            "alpha updated body"
        );

        // Deleting one file removes it without re-parsing remaining files.
        fs::remove_file(&b).unwrap();
        let idx4 = ws.notes_index().unwrap();
        assert_eq!(idx4.notes.len(), 1);
        assert_eq!(ws.notes_cache.lock().unwrap().parse_count(), 3);

        // Pinning through Workspace invalidates cache immediately.
        ws.set_note_pinned("20250101-100000", true).unwrap();
        let idx5 = ws.notes_index().unwrap();
        assert!(idx5.get("20250101-100000").unwrap().pinned);
    }

    #[test]
    fn notes_index_shared_reuses_arc_on_warm_hit_without_cloning() {
        let (dir, ws) = ws();
        fs::create_dir_all(dir.path().join("notes")).unwrap();
        let a = dir.path().join("notes/20250101-100000.md");
        fs::write(&a, "---\ncreated: 2025-01-01T10:00:00Z\n---\nalpha\n").unwrap();

        let idx1 = ws.notes_index_shared().unwrap();
        let idx2 = ws.notes_index_shared().unwrap();
        assert!(Arc::ptr_eq(&idx1, &idx2));
        assert_eq!(ws.notes_cache.lock().unwrap().parse_count(), 1);

        // External edit builds a fresh Arc<NotesIndex>.
        fs::write(
            &a,
            "---\ncreated: 2025-01-01T10:00:00Z\n---\nalpha edited\n",
        )
        .unwrap();
        let idx3 = ws.notes_index_shared().unwrap();
        assert!(!Arc::ptr_eq(&idx2, &idx3));
        assert_eq!(idx3.get("20250101-100000").unwrap().body, "alpha edited");
    }

    #[test]
    fn multi_word_and_search_and_link_kind_filter() {
        let (_dir, ws) = ws();
        let n1 = ws
            .write_note_with_pinned(
                None,
                "树形 DP 转移顺序要注意 #dp #tree",
                Some(&NoteLinks {
                    problems: vec!["board:icpc2025/F".into()],
                    snippets: vec!["tree-dp".into()],
                    ..Default::default()
                }),
                Some(true),
            )
            .unwrap();
        let n2 = ws
            .write_note(
                None,
                "线段树懒标记模板总结 #ds",
                Some(&NoteLinks {
                    wikis: vec!["oi-wiki/ds/seg".into()],
                    ..Default::default()
                }),
            )
            .unwrap();

        let idx = ws.notes_index().unwrap();
        // Multi-word AND across body + tag + link.
        let hits = idx.search("dp tree-dp icpc2025", None, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, n1.id);

        // Missing second term yields empty.
        assert!(idx.search("dp 线段树", None, None, None).is_empty());

        // Prefix filters in query.
        assert_eq!(idx.search("board:icpc2025", None, None, None).len(), 1);
        assert_eq!(idx.search("wiki:seg", None, None, None)[0].id, n2.id);
        assert_eq!(idx.search("snippets:", None, None, None)[0].id, n1.id);

        // Explicit link_kind and pinned filters.
        assert_eq!(idx.search("", None, Some("contest"), None)[0].id, n1.id);
        assert_eq!(idx.search("", None, Some("wiki"), None)[0].id, n2.id);
        assert_eq!(idx.search("", None, None, Some(true)).len(), 1);
        assert_eq!(idx.search("", None, None, Some(false)).len(), 1);
    }

    #[test]
    fn null_and_empty_frontmatter_parse_and_rewrite_cleanly() {
        let (dir, ws) = ws();
        fs::create_dir_all(dir.path().join("notes")).unwrap();

        let null_path = dir.path().join("notes/20250101-120000.md");
        fs::write(&null_path, "---\nnull\n---\nnull frontmatter body\n").unwrap();
        let note = ws.read_note("20250101-120000").unwrap();
        assert_eq!(note.body, "null frontmatter body");
        assert!(note.created.starts_with("2025-01-01T12:00:00"));
        assert!(!note.pinned);
        assert!(note.links.is_empty());

        let tilde_path = dir.path().join("notes/20250102-120000.md");
        fs::write(&tilde_path, "---\n~\n---\ntilde frontmatter body\n").unwrap();
        let tilde_note = ws.read_note("20250102-120000").unwrap();
        assert_eq!(tilde_note.body, "tilde frontmatter body");
        assert!(tilde_note.created.starts_with("2025-01-02T12:00:00"));

        let empty_path = dir.path().join("notes/20250103-120000.md");
        fs::write(&empty_path, "---\n\n---\nempty frontmatter body\n").unwrap();
        let empty_note = ws.read_note("20250103-120000").unwrap();
        assert_eq!(empty_note.body, "empty frontmatter body");

        // Rewriting a null-frontmatter note succeeds and keeps proper `---` delimiter lines.
        let rewritten = ws
            .write_note(Some("20250101-120000"), "rewritten body", None)
            .unwrap();
        assert_eq!(rewritten.body, "rewritten body");
        let raw = fs::read_to_string(&null_path).unwrap();
        assert!(raw.starts_with("---\n"), "{raw}");
        assert!(raw.contains("\n---\n\nrewritten body\n"), "{raw}");
    }

    #[test]
    fn non_mapping_frontmatter_falls_back_on_read_and_errors_on_write() {
        let (dir, ws) = ws();
        fs::create_dir_all(dir.path().join("notes")).unwrap();

        let cases = [
            ("seq-fm", "---\n- item1\n- item2\n---\nbody text\n"),
            ("scalar-fm", "---\njust a string\n---\nbody text\n"),
            ("seq-key-fm", "---\n[1, 2]: value\n---\nbody text\n"),
        ];

        for (id, raw) in cases {
            fs::write(dir.path().join(format!("notes/{id}.md")), raw).unwrap();
            let note = ws.read_note(id).unwrap();
            assert_eq!(note.body, raw.trim_end(), "fallback failed for {id}");
            assert!(!note.pinned);
            assert!(note.links.is_empty());

            assert!(
                matches!(
                    ws.write_note(Some(id), "new body", None),
                    Err(Error::Invalid { .. })
                ),
                "write_note should reject non-mapping frontmatter for {id}"
            );
            assert!(
                matches!(ws.set_note_pinned(id, true), Err(Error::Invalid { .. })),
                "set_note_pinned should reject non-mapping frontmatter for {id}"
            );
        }
    }

    #[test]
    fn tagged_string_scalars_parse_as_strings() {
        let (dir, ws) = ws();
        fs::create_dir_all(dir.path().join("notes")).unwrap();
        fs::write(
            dir.path().join("notes/20250201-080000.md"),
            "---\ncreated: !!str 2025-02-01T08:00:00Z\ntags:\n  - !!str 123\n  - !!str dp\n---\nbody\n",
        )
        .unwrap();

        let note = ws.read_note("20250201-080000").unwrap();
        assert_eq!(note.created, "2025-02-01T08:00:00Z");
        assert_eq!(note.tags, vec!["123", "dp"]);
        assert_eq!(note.body, "body");
    }

    #[test]
    fn unknown_keys_and_delimiters_roundtrip_across_writes_and_pinning() {
        let (dir, ws) = ws();
        fs::create_dir_all(dir.path().join("notes")).unwrap();
        let path = dir.path().join("notes/20250301-090000.md");
        fs::write(
            &path,
            "---\ncreated: 2025-03-01T09:00:00Z\ntitle: Algorithm Note\npriority: 2\nmeta:\n  source: obsidian\n  flags: [a, b]\n---\ninitial body\n",
        )
        .unwrap();

        let pinned = ws.set_note_pinned("20250301-090000", true).unwrap();
        assert!(pinned.pinned);
        assert_eq!(pinned.created, "2025-03-01T09:00:00Z");
        let raw_after_pin = fs::read_to_string(&path).unwrap();
        assert!(raw_after_pin.starts_with("---\n"), "{raw_after_pin}");
        assert!(
            raw_after_pin.contains("\n---\n\ninitial body\n"),
            "{raw_after_pin}"
        );

        let edited = ws
            .write_note_with_pinned(Some("20250301-090000"), "updated body", None, None)
            .unwrap();
        assert!(edited.pinned);
        assert_eq!(edited.created, "2025-03-01T09:00:00Z");
        assert_eq!(edited.body, "updated body");

        let raw_after_edit = fs::read_to_string(&path).unwrap();
        assert!(
            raw_after_edit.contains("\n---\n\nupdated body\n"),
            "{raw_after_edit}"
        );
        let (fm, _) = split_frontmatter(&raw_after_edit);
        let map = parse_mapping(fm.unwrap()).unwrap();
        assert_eq!(
            map.get("title"),
            Some(&Value::String("Algorithm Note".to_owned()))
        );
        assert_eq!(map.get("priority"), Some(&Value::from(2)));
        assert_eq!(
            map.get("meta").and_then(|v| v.get("source")),
            Some(&Value::String("obsidian".to_owned()))
        );
        assert_eq!(
            map.get("meta").and_then(|v| v.get("flags")),
            Some(&serde_json::json!(["a", "b"]))
        );
    }

    #[test]
    fn concurrent_same_second_note_creation_preserves_all_notes() {
        let (_dir, ws) = ws();
        let ws = std::sync::Arc::new(ws);
        let threads = 6;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);
        for i in 0..threads {
            let ws = std::sync::Arc::clone(&ws);
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                ws.write_note_with_pinned(None, &format!("concurrent note {i}"), None, None)
                    .unwrap()
            }));
        }
        let created: Vec<Note> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let ids: std::collections::BTreeSet<String> =
            created.iter().map(|n| n.id.clone()).collect();
        assert_eq!(
            ids.len(),
            threads,
            "every concurrent creation must receive a distinct note ID"
        );
        let listed = ws.notes_index().unwrap().notes;
        assert_eq!(listed.len(), threads);
        let bodies: std::collections::BTreeSet<String> =
            listed.into_iter().map(|n| n.body).collect();
        for i in 0..threads {
            assert!(
                bodies.contains(&format!("concurrent note {i}")),
                "missing note body {i}"
            );
        }
    }

    #[test]
    fn concurrent_note_edit_and_pin_preserve_both_updates() {
        let (_dir, ws) = ws();
        let ws = std::sync::Arc::new(ws);
        for round in 0..16 {
            let note = ws
                .write_note_with_pinned(None, &format!("initial body {round}"), None, Some(false))
                .unwrap();
            let id = note.id.clone();
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));

            let ws1 = std::sync::Arc::clone(&ws);
            let b1 = std::sync::Arc::clone(&barrier);
            let id1 = id.clone();
            let edited_body = format!("edited body {round}");
            let expected_body = edited_body.clone();
            let t1 = std::thread::spawn(move || {
                b1.wait();
                ws1.write_note_with_pinned(Some(&id1), &edited_body, None, None)
                    .unwrap();
            });

            let ws2 = std::sync::Arc::clone(&ws);
            let b2 = std::sync::Arc::clone(&barrier);
            let id2 = id.clone();
            let t2 = std::thread::spawn(move || {
                b2.wait();
                ws2.set_note_pinned(&id2, true).unwrap();
            });

            t1.join().unwrap();
            t2.join().unwrap();

            let final_note = ws.read_note(&id).unwrap();
            assert_eq!(final_note.body, expected_body, "round {round} lost body");
            assert!(final_note.pinned, "round {round} lost pinned flag");
        }
    }

    #[test]
    fn concurrent_note_asset_imports_with_same_filename_preserve_all_payloads() {
        let (_dir, ws) = ws();
        let ws = std::sync::Arc::new(ws);
        let threads = 8;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);
        for i in 0..threads {
            let ws = std::sync::Arc::clone(&ws);
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let payload = format!("png-payload-{i}").into_bytes();
                barrier.wait();
                let imported = ws.import_note_asset_bytes("diagram.png", &payload).unwrap();
                (imported, payload)
            }));
        }
        let mut paths = std::collections::BTreeSet::new();
        for handle in handles {
            let (imported, expected_payload) = handle.join().unwrap();
            assert!(
                paths.insert(imported.rel_path.clone()),
                "duplicate asset path allocated: {}",
                imported.rel_path
            );
            let disk_path = ws.root().join("notes").join(&imported.rel_path);
            let actual = fs::read(&disk_path).unwrap();
            assert_eq!(actual, expected_payload);
        }
        assert_eq!(paths.len(), threads);
    }

    #[test]
    fn read_only_note_mutations_fail_without_creating_lock_dir() {
        let (dir, ws) = ws();
        let note = ws.write_note(None, "seed", None).unwrap();
        // Remove any lock dir created during seeding so we can assert read-only never creates it.
        let locks_dir = dir.path().join(".xcpc/cache/locks");
        if locks_dir.exists() {
            fs::remove_dir_all(&locks_dir).unwrap();
        }
        let ro = Workspace::open(dir.path(), true).unwrap();
        assert!(matches!(
            ro.write_note_with_pinned(None, "new", None, None),
            Err(Error::ReadOnly)
        ));
        assert!(matches!(
            ro.set_note_pinned(&note.id, true),
            Err(Error::ReadOnly)
        ));
        assert!(matches!(ro.delete_note(&note.id), Err(Error::ReadOnly)));
        assert!(matches!(
            ro.import_note_asset_bytes("img.png", b"123"),
            Err(Error::ReadOnly)
        ));
        assert!(
            !locks_dir.exists(),
            "read-only workspace must not create .xcpc/cache/locks/"
        );
    }
}
