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

use std::collections::HashMap;
use std::fs;

use chrono::{DateTime, Local, NaiveDateTime, SecondsFormat, TimeZone};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value};

use crate::watcher::SELF_DELETE_SENTINEL;
use crate::{Error, Result, Workspace, io, system_time_to_rfc3339_utc};

/// Workspace-relative directory holding the notes.
pub const NOTES_DIR: &str = "notes";
/// Workspace-relative directory holding the notes' pasted images.
pub const NOTES_ASSETS_DIR: &str = "notes/assets";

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

/// One note as the app and the CLI / MCP see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    /// The file stem (`notes/<id>.md`).
    pub id: String,
    /// ISO-8601 creation time.
    pub created: String,
    /// ISO-8601 time of the last edit.
    pub updated: String,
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
}

/// The notes of a workspace with their reverse links (target → notes) and tag counts.
#[derive(Debug, Clone, Default)]
pub struct NotesIndex {
    /// Newest first (by `created`, then id).
    pub notes: Vec<Note>,
    backlinks: HashMap<(&'static str, String), Vec<usize>>,
}

impl NotesIndex {
    pub fn new(mut notes: Vec<Note>) -> Self {
        notes.sort_by(|a, b| {
            b.created_unix()
                .cmp(&a.created_unix())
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

    /// Indices (into `notes`) of the notes linking `target` under `kind`, newest first.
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

    /// Every note, newest first, with reverse links. Unreadable files are skipped.
    pub fn notes_index(&self) -> Result<NotesIndex> {
        let notes = self
            .note_ids()?
            .into_iter()
            .filter_map(|id| self.read_note(&id).ok())
            .collect();
        Ok(NotesIndex::new(notes))
    }

    /// Creates a note (`id = None`) or rewrites the body of `id`; `links = Some` replaces its
    /// links. Unknown frontmatter fields stay; `updated` becomes now. Written atomically.
    pub fn write_note(
        &self,
        id: Option<&str>,
        body: &str,
        links: Option<&NoteLinks>,
    ) -> Result<Note> {
        let body = body.trim_matches(|c| c == '\n' || c == '\r').trim_end();
        let now = Local::now();
        let stamp = now.to_rfc3339_opts(SecondsFormat::Secs, false);
        let (id, mut map) = match id {
            Some(id) => {
                check_note_id(id)?;
                let rel = note_rel(id);
                let raw = self.read_text(&rel)?;
                let (yaml, _) = split_frontmatter(&raw);
                let map = match yaml {
                    Some(y) => parse_mapping(y).ok_or_else(|| Error::Invalid {
                        path: rel.clone(),
                        message: "the frontmatter is not a YAML mapping".to_owned(),
                    })?,
                    None => Mapping::new(),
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
                let mut map = Mapping::new();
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
        if let Some(links) = links {
            let links = links.normalized();
            if links.is_empty() {
                map.remove("links");
            } else {
                let value = serde_yaml::to_value(&links).map_err(|e| Error::Invalid {
                    path: rel.clone(),
                    message: e.to_string(),
                })?;
                map.insert("links".into(), value);
            }
        }
        let yaml = serde_yaml::to_string(&Value::Mapping(map)).map_err(|e| Error::Invalid {
            path: rel.clone(),
            message: e.to_string(),
        })?;
        let text = format!("---\n{yaml}---\n\n{body}\n");
        self.write(&rel, text.as_bytes())?;
        self.read_note(&id)
    }

    /// Deletes a note (its images stay in `notes/assets/`).
    pub fn delete_note(&self, id: &str) -> Result<()> {
        check_note_id(id)?;
        let rel = note_rel(id);
        self.check_writable(&rel)?;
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
        })
    }

    /// Writes a pasted image to `notes/assets/<stem>.<ext>` (a free name) and returns the path
    /// a note's body uses for it (`assets/<name>`).
    pub fn write_note_asset(&self, stem: &str, ext: &str, bytes: &[u8]) -> Result<String> {
        for n in 1u32..=10_000 {
            let name = if n == 1 {
                format!("{stem}.{ext}")
            } else {
                format!("{stem}-{n}.{ext}")
            };
            let rel = format!("{NOTES_ASSETS_DIR}/{name}");
            if self.resolve(&rel)?.symlink_metadata().is_err() {
                self.write(&rel, bytes)?;
                return Ok(format!("assets/{name}"));
            }
        }
        Err(Error::Invalid {
            path: NOTES_ASSETS_DIR.to_owned(),
            message: "too many images with the same name".to_owned(),
        })
    }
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

fn parse_mapping(yaml: &str) -> Option<Mapping> {
    if yaml.trim().is_empty() {
        return Some(Mapping::new());
    }
    match serde_yaml::from_str::<Value>(yaml).ok()? {
        Value::Mapping(m) => Some(m),
        Value::Null => Some(Mapping::new()),
        _ => None,
    }
}

fn yaml_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Tagged(t) => yaml_str(&t.value),
        _ => None,
    }
}

fn yaml_strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Sequence(seq)) => seq.iter().filter_map(yaml_str).collect(),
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
        .and_then(|v| serde_yaml::from_value::<NoteLinks>(v.clone()).ok())
        .map(|l| l.normalized())
        .unwrap_or_default();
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
}
