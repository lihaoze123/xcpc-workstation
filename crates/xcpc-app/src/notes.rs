//! 笔记 (Phase 10 §4): the notes timeline over `notes/*.md`, the objects notes link (with the
//! names the UI shows for them), the `@` picker's candidates, and the counts the entry points
//! show (做题 rows and VP groups, wiki pages, skills).
//!
//! Link targets travel as `<kind>:<target>` keys (`problems:board:<contest>/F`,
//! `vps:<session>`, `wikis:<doc_uid>`, `skills:<node>`, `snippets:<slug>`); a VP round as a whole
//! is `contest:<board_contest_id>`: the notes linking any of its VPs or any of its problems.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::Ordering;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use xcpc_info::{FeedRenderDoc, InfoService, WikiSearchQuery, render_note_markdown};
use xcpc_storage::{Note, NoteAssetImport, NoteLinks, NotesIndex, Workspace, is_link_kind_alias};
use xcpc_sync::SyncDb;

use crate::info::{err_json, ok_json};
use crate::practice::practice_view;
use crate::state::{State, normalize_image_ext, paste_timestamp_stem};
use crate::types::{ActionResult, JsonReportResultJs};

/// One note as the timeline shows it.
#[derive(Debug, Clone, Serialize)]
pub struct NoteView {
    #[serde(flatten)]
    pub note: Note,
    /// The body as `TextView` blocks (omitted when `include_render` is `false`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render: Option<FeedRenderDoc>,
}

/// What a link chip shows and where it leads.
#[derive(Debug, Clone, Default, Serialize)]
pub struct LinkLabel {
    /// A string, or a `{ zh, en }` map for skills.
    pub label: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    /// Web page of an OJ problem.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The board contest of a VP or of a VP problem.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contest_id: Option<String>,
    /// A VP round's latest VP (what a note written in its context links).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The object is gone (a deleted VP, an unmounted wiki page, ...): the chip still shows.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ListRequest {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    tag: Option<String>,
    /// A `<kind>:<target>` key or `contest:<board_contest_id>`; a bare target matches any kind.
    #[serde(default)]
    link: Option<String>,
    /// Optional link kind prefix (`problem`, `contest`, `vp`, `wiki`, `skill`, `snippets`, `board`).
    #[serde(default)]
    link_kind: Option<String>,
    /// Optional pinned filter (`true` = only pinned, `false` = only unpinned).
    #[serde(default)]
    pinned: Option<bool>,
    /// Optional exact note id filter.
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default = "default_true")]
    include_render: bool,
    #[serde(default = "default_true")]
    include_tags: bool,
    #[serde(default)]
    include_kind_counts: bool,
}

impl Default for ListRequest {
    fn default() -> Self {
        Self {
            query: None,
            tag: None,
            link: None,
            link_kind: None,
            pinned: None,
            id: None,
            offset: 0,
            limit: None,
            include_render: true,
            include_tags: true,
            include_kind_counts: false,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct WriteRequest {
    #[serde(default)]
    id: Option<String>,
    body: String,
    #[serde(default)]
    links: Option<NoteLinks>,
    #[serde(default)]
    pinned: Option<bool>,
}

/// Filter criteria for [`select_notes_filtered`].
#[derive(Debug, Default, Clone, Copy)]
pub struct NotesFilter<'a> {
    pub query: &'a str,
    pub tag: Option<&'a str>,
    pub link: Option<&'a str>,
    pub link_kind: Option<&'a str>,
    pub pinned: Option<bool>,
}

/// Splits `problems:board:c/F` into `("problems", "board:c/F")`; `None` for a bare target.
fn split_link(key: &str) -> Option<(&str, &str)> {
    let (kind, target) = key.split_once(':')?;
    (xcpc_storage::NOTE_LINK_KINDS.contains(&kind) || kind == "contest").then_some((kind, target))
}

fn link_key(kind: &str, target: &str) -> String {
    format!("{kind}:{target}")
}

/// The board contest of a `board:<contest>/<label>` problem.
fn board_contest(problem: &str) -> Option<&str> {
    problem
        .strip_prefix("board:")?
        .rsplit_once('/')
        .map(|(c, _)| c)
}

/// Whether `note` is about the VP round `contest_id` (`sessions` are its VPs).
fn touches_contest(note: &Note, contest_id: &str, sessions: &HashSet<String>) -> bool {
    note.links.vps.iter().any(|s| sessions.contains(s))
        || note
            .links
            .problems
            .iter()
            .any(|p| board_contest(p) == Some(contest_id))
}

fn matches_link(note: &Note, link: &str, sessions: &HashSet<String>) -> bool {
    if let Some((prefix, rest)) = link.split_once(':')
        && rest.trim().is_empty()
        && is_link_kind_alias(prefix)
    {
        return note.matches_link_kind(prefix);
    }
    match split_link(link) {
        Some(("contest", cid)) => touches_contest(note, cid, sessions),
        Some((kind, target)) => note.links.of(kind).iter().any(|t| t == target),
        None => note.links.iter().any(|(_, t)| t == link),
    }
}

/// The VP sessions of the board contest a `contest:<id>` link names (empty for other links).
pub fn contest_sessions(ws: &Workspace, link: Option<&str>) -> HashSet<String> {
    match link.and_then(split_link) {
        Some(("contest", cid)) => crate::vp_store::list_vp_sessions(ws, Some(cid), None)
            .map(|ss| ss.into_iter().map(|s| s.id).collect())
            .unwrap_or_default(),
        _ => HashSet::new(),
    }
}

/// Lists workspace notes filtered by optional `tag` and `link`, preserving pinned-first +
/// newest-first order.
pub fn list_notes(
    ws: &Workspace,
    tag: Option<&str>,
    link: Option<&str>,
) -> Result<Vec<Note>, xcpc_storage::Error> {
    let index = ws.notes_index()?;
    let sessions = contest_sessions(ws, link);
    Ok(select_notes(&index, "", tag, link, &sessions)
        .into_iter()
        .cloned()
        .collect())
}

/// Reads a single workspace note by ID.
pub fn read_note(ws: &Workspace, id: &str) -> Result<Note, xcpc_storage::Error> {
    ws.read_note(id)
}

/// The notes (pinned first, then newest first) matching `query` (multi-word AND across body,
/// `#tag`s, and linked objects), carrying `tag`, and linking `link` (`<kind>:<target>`,
/// `contest:<id>` with its VP `sessions`, a `<kind>:` prefix, or a bare target).
pub fn select_notes<'a>(
    index: &'a NotesIndex,
    query: &str,
    tag: Option<&str>,
    link: Option<&str>,
    sessions: &HashSet<String>,
) -> Vec<&'a Note> {
    select_notes_filtered(
        index,
        &NotesFilter {
            query,
            tag,
            link,
            link_kind: None,
            pinned: None,
        },
        sessions,
    )
}

/// Full filter variant of [`select_notes`], adding `link_kind` and `pinned` filters while
/// preserving pinned-first + newest-first order.
pub fn select_notes_filtered<'a>(
    index: &'a NotesIndex,
    filter: &NotesFilter<'_>,
    sessions: &HashSet<String>,
) -> Vec<&'a Note> {
    let tag = filter
        .tag
        .map(|t| t.trim().trim_start_matches('#'))
        .filter(|t| !t.is_empty());
    let link = filter.link.map(str::trim).filter(|l| !l.is_empty());
    let link_kind = filter.link_kind.map(str::trim).filter(|k| !k.is_empty());
    index
        .notes
        .iter()
        .filter(|n| filter.pinned.is_none_or(|p| n.pinned == p))
        .filter(|n| n.matches_query(filter.query))
        .filter(|n| tag.is_none_or(|t| n.tags.iter().any(|x| x == t)))
        .filter(|n| link_kind.is_none_or(|k| n.matches_link_kind(k)))
        .filter(|n| link.is_none_or(|l| matches_link(n, l, sessions)))
        .collect()
}

fn is_done(status: xcpc_domain::TrainingStatus) -> bool {
    status == xcpc_domain::TrainingStatus::Ac
}

#[cfg(test)]
thread_local! {
    static NOTE_RENDER_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn note_view(note: Note) -> NoteView {
    note_view_with_render(note, true)
}

fn note_view_with_render(note: Note, include_render: bool) -> NoteView {
    let render = if include_render {
        #[cfg(test)]
        NOTE_RENDER_COUNT.with(|c| c.set(c.get() + 1));
        Some(render_note_markdown(&note.body))
    } else {
        None
    };
    NoteView { note, render }
}

fn mime_for(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn lower_contains(hay: &str, needle_lower: &str) -> bool {
    needle_lower.is_empty() || hay.to_lowercase().contains(needle_lower)
}

fn localized_strings(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Object(m) => m
            .values()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

/// Lazily loaded names of the objects notes link.
struct Names<'a> {
    state: &'a State,
    ws: &'a Workspace,
    svc: Option<Option<InfoService>>,
    practice: Option<Option<crate::practice::PracticeView>>,
    skills: Option<Vec<(String, Value)>>,
}

impl<'a> Names<'a> {
    fn new(state: &'a State, ws: &'a Workspace) -> Self {
        Self {
            state,
            ws,
            svc: None,
            practice: None,
            skills: None,
        }
    }

    fn ensure_svc(&mut self) {
        if self.svc.is_none() {
            self.svc = Some(self.state.open_info_service().ok().map(|(_, svc)| svc));
        }
    }

    fn svc(&mut self) -> Option<&InfoService> {
        self.ensure_svc();
        self.svc.as_ref().and_then(Option::as_ref)
    }

    fn practice(&mut self) -> Option<&crate::practice::PracticeView> {
        if self.practice.is_none() {
            self.ensure_svc();
            let view = (|| {
                let svc = self.svc.as_ref().and_then(Option::as_ref)?;
                let dir = self.state.effective_data_dir().ok()?;
                let db = SyncDb::open(&dir).ok()?;
                practice_view(svc, self.ws, &db).ok()
            })();
            self.practice = Some(view);
        }
        self.practice.as_ref().and_then(Option::as_ref)
    }

    fn skills(&mut self) -> &[(String, Value)] {
        if self.skills.is_none() {
            let nodes = self
                .state
                .resolve_skill_node_names(Some(self.ws))
                .map(|nodes| {
                    nodes
                        .into_iter()
                        .map(|(id, name)| (id, serde_json::to_value(name).unwrap_or(Value::Null)))
                        .collect()
                })
                .unwrap_or_default();
            self.skills = Some(nodes);
        }
        self.skills.as_deref().unwrap_or(&[])
    }

    fn contest_title(&mut self, contest_id: &str) -> Option<String> {
        let meta = self.svc()?.get_board_contest_meta(contest_id).ok()??.meta;
        Some(meta.short_title.unwrap_or(meta.title))
    }

    fn label(&mut self, kind: &str, target: &str) -> LinkLabel {
        let missing = |label: &str| LinkLabel {
            label: Value::String(label.to_owned()),
            missing: true,
            ..Default::default()
        };
        match kind {
            "problems" => {
                if let Some(cid) = board_contest(target) {
                    let letter = target.rsplit('/').next().unwrap_or(target);
                    return match self.contest_title(cid) {
                        Some(title) => LinkLabel {
                            label: Value::String(format!("{title} {letter}")),
                            contest_id: Some(cid.to_owned()),
                            ..Default::default()
                        },
                        None => missing(target),
                    };
                }
                let item = self.practice().and_then(|v| {
                    v.loose
                        .iter()
                        .chain(v.done.iter())
                        .find(|i| i.key == target)
                        .cloned()
                });
                match item {
                    Some(item) => LinkLabel {
                        label: Value::String(
                            item.title
                                .clone()
                                .unwrap_or_else(|| item.problem_key.clone()),
                        ),
                        sub: Some(item.platform.clone()),
                        url: item.url.clone(),
                        ..Default::default()
                    },
                    None => LinkLabel {
                        label: Value::String(target.to_owned()),
                        ..Default::default()
                    },
                }
            }
            "vps" => {
                let session = crate::vp_store::get_vp_session(self.ws, target)
                    .ok()
                    .flatten();
                match session {
                    Some(s) => LinkLabel {
                        label: Value::String(
                            self.contest_title(&s.contest_id)
                                .unwrap_or_else(|| s.contest_title.clone()),
                        ),
                        sub: Some(
                            xcpc_sync::unix_secs_to_rfc3339_utc(s.started_at)[..10].to_owned(),
                        ),
                        contest_id: Some(s.contest_id),
                        ..Default::default()
                    },
                    None => missing(target),
                }
            }
            "wikis" => match self.svc().and_then(|s| s.wiki_get_toc(target).ok()) {
                Some(toc) => LinkLabel {
                    label: Value::String(toc.title),
                    ..Default::default()
                },
                None => missing(target),
            },
            "skills" => match self.skills().iter().find(|(id, _)| id == target) {
                Some((_, name)) => LinkLabel {
                    label: name.clone(),
                    ..Default::default()
                },
                None => missing(target),
            },
            "snippets" => match self.ws.load_snippet_meta(target) {
                Ok(meta) => LinkLabel {
                    label: Value::String(meta.title),
                    ..Default::default()
                },
                Err(_) => missing(target),
            },
            _ => missing(target),
        }
    }
}

impl State {
    fn notes_workspace(&self) -> Result<Workspace, (String, String)> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        ws.ok_or_else(|| ("no_workspace".to_owned(), "no workspace is open".to_owned()))
    }

    /// The VP session ids of each board contest from workspace JSON files.
    fn vp_sessions_by_contest(ws: &Workspace) -> HashMap<String, HashSet<String>> {
        let mut out: HashMap<String, HashSet<String>> = HashMap::new();
        if let Ok(sessions) = crate::vp_store::list_vp_sessions(ws, None, None) {
            for s in sessions {
                out.entry(s.contest_id).or_default().insert(s.id);
            }
        }
        out
    }

    /// The timeline: notes matching `query` / `tag` / `link`, newest first (paginated via
    /// `offset` and `limit`), with optional tag counts, kind counts, rendered Markdown ASTs,
    /// and the names of the objects the shown notes link.
    pub fn notes_list(&self, req_json: &str) -> JsonReportResultJs {
        let req: ListRequest = if req_json.trim().is_empty() {
            ListRequest::default()
        } else {
            match serde_json::from_str(req_json) {
                Ok(r) => r,
                Err(e) => return err_json("invalid_arguments", e.to_string()),
            }
        };
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        let index = match ws.notes_index_shared() {
            Ok(i) => i,
            Err(e) => return err_json(e.code(), e.to_string()),
        };
        let mut names = Names::new(self, &ws);
        let sessions = contest_sessions(&ws, req.link.as_deref());
        let mut matched = select_notes_filtered(
            &index,
            &NotesFilter {
                query: req.query.as_deref().unwrap_or(""),
                tag: req.tag.as_deref(),
                link: req.link.as_deref(),
                link_kind: req.link_kind.as_deref(),
                pinned: req.pinned,
            },
            &sessions,
        );
        if let Some(id) = req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            matched.retain(|n| n.id == id);
        }
        let total = matched.len();
        let shown: Vec<Note> = matched
            .into_iter()
            .skip(req.offset)
            .take(req.limit.unwrap_or(usize::MAX))
            .cloned()
            .collect();

        let mut labels: BTreeMap<String, LinkLabel> = BTreeMap::new();
        for note in &shown {
            for (kind, target) in note.links.iter() {
                let key = link_key(kind, target);
                if let std::collections::btree_map::Entry::Vacant(slot) = labels.entry(key) {
                    slot.insert(names.label(kind, target));
                }
            }
        }
        if let Some(link) = req.link.as_deref() {
            let label = match split_link(link) {
                Some(("contest", cid)) => {
                    let title = names.contest_title(cid).unwrap_or_else(|| cid.to_owned());
                    let session_id = crate::vp_store::list_vp_sessions(&ws, Some(cid), Some(1))
                        .ok()
                        .and_then(|v| v.into_iter().next().map(|s| s.id));
                    LinkLabel {
                        label: Value::String(title),
                        contest_id: Some(cid.to_owned()),
                        session_id,
                        ..Default::default()
                    }
                }
                Some((kind, target)) => names.label(kind, target),
                None => LinkLabel {
                    label: Value::String(link.to_owned()),
                    ..Default::default()
                },
            };
            labels.insert(link.to_owned(), label);
        }

        let tags: Vec<Value> = if req.include_tags {
            index
                .tag_counts()
                .into_iter()
                .map(|(tag, count)| json!({ "tag": tag, "count": count }))
                .collect()
        } else {
            Vec::new()
        };
        let notes: Vec<NoteView> = shown
            .into_iter()
            .map(|n| note_view_with_render(n, req.include_render))
            .collect();

        let mut payload = serde_json::Map::new();
        payload.insert("notes".to_owned(), json!(notes));
        payload.insert("total".to_owned(), json!(total));
        payload.insert("all".to_owned(), json!(index.notes.len()));
        payload.insert("pinned".to_owned(), json!(index.pinned_count()));
        payload.insert("tags".to_owned(), json!(tags));
        payload.insert("labels".to_owned(), json!(labels));
        if req.include_kind_counts {
            let mut kind_counts: BTreeMap<&'static str, usize> = xcpc_storage::NOTE_LINK_KINDS
                .into_iter()
                .map(|k| (k, 0))
                .collect();
            for note in &index.notes {
                for kind in xcpc_storage::NOTE_LINK_KINDS {
                    if note.matches_link_kind(kind) {
                        *kind_counts.entry(kind).or_default() += 1;
                    }
                }
            }
            payload.insert("kind_counts".to_owned(), json!(kind_counts));
        }
        ok_json(&Value::Object(payload))
    }

    /// One note (CLI `notes show`, MCP `read_note`).
    pub fn notes_read(&self, id: &str) -> JsonReportResultJs {
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        match ws.read_note(id) {
            Ok(note) => ok_json(&note),
            Err(e) => err_json(e.code(), e.to_string()),
        }
    }

    /// Creates (`id` absent) or rewrites a note: `{ id?, body, links?, pinned? }`.
    pub fn notes_write(&self, req_json: &str) -> JsonReportResultJs {
        let req: WriteRequest = match serde_json::from_str(req_json) {
            Ok(r) => r,
            Err(e) => return err_json("invalid_arguments", e.to_string()),
        };
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        let id = req.id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        match ws.write_note_with_pinned(id, &req.body, req.links.as_ref(), req.pinned) {
            Ok(note) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                ok_json(&note_view(note))
            }
            Err(e) => err_json(e.code(), e.to_string()),
        }
    }

    /// Pins or unpins an existing note (`pinned: true` in frontmatter, omitted when `false`).
    pub fn notes_set_pinned(&self, id: &str, pinned: bool) -> JsonReportResultJs {
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        match ws.set_note_pinned(id.trim(), pinned) {
            Ok(note) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                ok_json(&note_view(note))
            }
            Err(e) => err_json(e.code(), e.to_string()),
        }
    }

    /// Deletes a note (GUI only; MCP has no delete).
    pub fn notes_delete(&self, id: &str) -> ActionResult {
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return ActionResult::err(code, msg),
        };
        match ws.delete_note(id) {
            Ok(()) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.to_string()),
        }
    }

    /// How many notes link each object: `{ "<kind>:<target>": n, "contest:<id>": n }`.
    pub fn notes_link_counts(&self) -> JsonReportResultJs {
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        let index = match ws.notes_index_shared() {
            Ok(i) => i,
            Err(e) => return err_json(e.code(), e.to_string()),
        };
        ok_json(&link_counts(&index, &Self::vp_sessions_by_contest(&ws)))
    }

    /// Saves a pasted image under `notes/assets/` and returns the body's path for it.
    pub fn notes_import_image(&self, ext: &str, bytes: &[u8]) -> Result<String, String> {
        let ws = self.notes_workspace().map_err(|(_, m)| m)?;
        if bytes.is_empty() {
            return Err("image bytes are empty".to_owned());
        }
        let ext = if ext.trim().is_empty() {
            "png".to_owned()
        } else {
            normalize_image_ext(ext)?
        };
        ws.write_note_asset(&paste_timestamp_stem(), &ext, bytes)
            .map_err(|e| e.to_string())
    }

    /// Atomically copies a local image or attachment file into `notes/assets/` and returns
    /// `{ rel_path, file_name, is_image, size, markdown }` for the note editor's `+` button.
    pub fn notes_import_asset_file(&self, source_path: &str) -> JsonReportResultJs {
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        let src = source_path.trim();
        if src.is_empty() {
            return err_json("invalid_arguments", "source path is empty");
        }
        match ws.import_note_asset_file(src) {
            Ok(imported) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                let markdown = if imported.is_image {
                    format!("![]({})", imported.rel_path)
                } else {
                    format!("[{}]({})", imported.file_name, imported.rel_path)
                };
                ok_json(&json!({
                    "rel_path": imported.rel_path,
                    "file_name": imported.file_name,
                    "is_image": imported.is_image,
                    "size": imported.size,
                    "markdown": markdown,
                }))
            }
            Err(e) => err_json(e.code(), e.to_string()),
        }
    }

    /// Atomically writes raw bytes of an image or attachment into `notes/assets/`.
    pub fn notes_import_asset_bytes(
        &self,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<NoteAssetImport, String> {
        let ws = self.notes_workspace().map_err(|(_, m)| m)?;
        let imported = ws
            .import_note_asset_bytes(file_name, bytes)
            .map_err(|e| e.to_string())?;
        self.session.revision.fetch_add(1, Ordering::AcqRel);
        Ok(imported)
    }

    /// An image a note shows (`assets/<name>`), as base64.
    pub fn notes_read_asset(&self, rel: &str) -> JsonReportResultJs {
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        let name = rel.trim().trim_start_matches("./");
        let Some(file) = name.strip_prefix("assets/") else {
            return err_json("invalid", format!("not a note image: {rel}"));
        };
        if file.is_empty() || file.starts_with('.') || file.contains(['/', '\\']) {
            return err_json("invalid", format!("not a note image: {rel}"));
        }
        match ws.read_bytes(&format!("{}/{file}", xcpc_storage::NOTES_ASSETS_DIR)) {
            Ok(bytes) => ok_json(&json!({
                "mime_type": mime_for(file),
                "base64": base64::engine::general_purpose::STANDARD.encode(bytes),
            })),
            Err(e) => err_json(e.code(), e.to_string()),
        }
    }

    /// The `@` picker. With `query`: every kind searched (problems in 做题, VPs, wiki pages,
    /// skills, snippets), at most 8 per kind with how many more match. Without: a few recent
    /// objects only (open problems in 做题, the latest VP rounds).
    pub fn notes_link_candidates(&self, query: &str) -> JsonReportResultJs {
        let ws = match self.notes_workspace() {
            Ok(ws) => ws,
            Err((code, msg)) => return err_json(code, msg),
        };
        let q = query.trim().to_lowercase();
        let browsing = q.is_empty();
        let limit = if browsing { 3 } else { 8 };
        let mut names = Names::new(self, &ws);
        let item = |target: &str, label: Value, sub: Option<String>| json!({ "target": target, "label": label, "sub": sub });
        let mut groups: Vec<Value> = Vec::new();
        let mut push = |kind: &str, mut items: Vec<Value>| {
            if items.is_empty() {
                return;
            }
            let more = items.len().saturating_sub(limit);
            items.truncate(limit);
            groups.push(json!({ "kind": kind, "items": items, "more": more }));
        };

        // Problems in 做题: VP problems, then loose ones; browsing shows only open ones.
        let mut problems = Vec::new();
        if let Some(view) = names.practice().cloned() {
            for g in &view.vp_groups {
                let title = g.short_title.clone().unwrap_or_else(|| g.title.clone());
                for p in g.problems.iter().chain(g.removed.iter()) {
                    if browsing && is_done(p.status) {
                        continue;
                    }
                    let label = format!("{title} {}", p.label);
                    if lower_contains(&label, &q) {
                        problems.push(item(&p.key, Value::String(label), None));
                    }
                }
            }
            let done = view.done.iter().filter(|_| !browsing);
            for i in view.loose.iter().chain(done) {
                let label = i.title.clone().unwrap_or_else(|| i.problem_key.clone());
                if lower_contains(&label, &q) || lower_contains(&i.key, &q) {
                    problems.push(item(&i.key, Value::String(label), Some(i.platform.clone())));
                }
            }
        }
        push("problems", problems);

        // VP rounds, newest first: one per contest (its latest VP).
        let mut vps = Vec::new();
        if let Ok(sessions) = crate::vp_store::list_vp_sessions(&ws, None, None) {
            let mut seen = HashSet::new();
            for s in sessions {
                if !seen.insert(s.contest_id.clone()) {
                    continue;
                }
                let title = names
                    .contest_title(&s.contest_id)
                    .unwrap_or_else(|| s.contest_title.clone());
                if lower_contains(&title, &q) {
                    let date = xcpc_sync::unix_secs_to_rfc3339_utc(s.started_at)[..10].to_owned();
                    vps.push(item(&s.id, Value::String(title), Some(date)));
                }
            }
        }
        push("vps", vps);

        if browsing {
            return ok_json(&json!({ "groups": groups }));
        }

        // Wiki pages.
        let mut wikis = Vec::new();
        if let Some(svc) = names.svc()
            && let Ok(hits) = svc.wiki_search(&WikiSearchQuery {
                query: query.trim().to_owned(),
                limit: Some(50),
                ..Default::default()
            })
        {
            let mut seen = HashSet::new();
            for h in hits {
                if seen.insert(h.doc_uid.clone()) {
                    wikis.push(item(&h.doc_uid, Value::String(h.title), Some(h.pack_name)));
                }
            }
        }
        push("wikis", wikis);

        // Skills.
        let skills: Vec<Value> = names
            .skills()
            .iter()
            .filter(|(id, name)| {
                lower_contains(id, &q)
                    || localized_strings(name)
                        .iter()
                        .any(|s| lower_contains(s, &q))
            })
            .map(|(id, name)| item(id, name.clone(), None))
            .collect();
        push("skills", skills);

        // Snippets.
        let mut snippets = Vec::new();
        for slug in ws.list_snippets().unwrap_or_default() {
            let Ok(meta) = ws.load_snippet_meta(&slug) else {
                continue;
            };
            if lower_contains(&meta.title, &q) || lower_contains(&slug, &q) {
                snippets.push(item(&slug, Value::String(meta.title), None));
            }
        }
        push("snippets", snippets);

        ok_json(&json!({ "groups": groups }))
    }
}

/// Counts per linked object, plus one per VP round (each note counted once per round).
fn link_counts(
    index: &NotesIndex,
    sessions_by_contest: &HashMap<String, HashSet<String>>,
) -> BTreeMap<String, usize> {
    let mut out: BTreeMap<String, usize> = index
        .link_counts()
        .map(|(k, t, n)| (link_key(k, t), n))
        .collect();
    let contest_of_session: HashMap<&str, &str> = sessions_by_contest
        .iter()
        .flat_map(|(c, ss)| ss.iter().map(move |s| (s.as_str(), c.as_str())))
        .collect();
    for note in &index.notes {
        let mut rounds: HashSet<&str> = HashSet::new();
        rounds.extend(
            note.links
                .vps
                .iter()
                .filter_map(|s| contest_of_session.get(s.as_str()).copied()),
        );
        rounds.extend(note.links.problems.iter().filter_map(|p| board_contest(p)));
        for c in rounds {
            *out.entry(link_key("contest", c)).or_default() += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, links: NoteLinks) -> Note {
        Note {
            id: id.to_owned(),
            created: "2026-12-04T14:30:00+08:00".to_owned(),
            updated: "2026-12-04T14:30:00+08:00".to_owned(),
            pinned: false,
            links,
            tags: Vec::new(),
            body: "x".to_owned(),
        }
    }

    #[test]
    fn contest_context_covers_vps_and_board_problems() {
        let sessions: HashSet<String> = ["s1".to_owned()].into();
        let by_vp = note(
            "a",
            NoteLinks {
                vps: vec!["s1".into()],
                ..Default::default()
            },
        );
        let by_problem = note(
            "b",
            NoteLinks {
                problems: vec!["board:c1/F".into()],
                ..Default::default()
            },
        );
        let other = note(
            "c",
            NoteLinks {
                problems: vec!["board:c2/F".into(), "codeforces:1a".into()],
                ..Default::default()
            },
        );
        assert!(matches_link(&by_vp, "contest:c1", &sessions));
        assert!(matches_link(&by_problem, "contest:c1", &sessions));
        assert!(!matches_link(&other, "contest:c1", &sessions));
        assert!(matches_link(&other, "problems:codeforces:1a", &sessions));
        assert!(matches_link(&other, "codeforces:1a", &sessions));
        assert!(matches_link(&other, "board:c2/F", &sessions));

        let index = NotesIndex::new(vec![by_vp, by_problem, other]);
        let counts = link_counts(&index, &HashMap::from([("c1".to_owned(), sessions)]));
        assert_eq!(counts["contest:c1"], 2);
        assert_eq!(counts["contest:c2"], 1);
        assert_eq!(counts["problems:board:c1/F"], 1);
        assert_eq!(counts["vps:s1"], 1);
    }

    #[test]
    fn select_notes_filtered_supports_pinned_multi_word_and_link_kind() {
        let mut pinned_old = note(
            "a",
            NoteLinks {
                problems: vec!["board:c1/F".into()],
                ..Default::default()
            },
        );
        pinned_old.created = "2026-12-01T10:00:00+08:00".to_owned();
        pinned_old.pinned = true;
        pinned_old.tags = vec!["dp".to_owned()];
        pinned_old.body = "树形 DP 复盘 #dp".to_owned();

        let mut unpinned_new = note(
            "b",
            NoteLinks {
                wikis: vec!["oi-wiki/graph/dsu".into()],
                ..Default::default()
            },
        );
        unpinned_new.created = "2026-12-05T10:00:00+08:00".to_owned();
        unpinned_new.tags = vec!["graph".to_owned()];
        unpinned_new.body = "并查集按秩合并 #graph".to_owned();

        let index = NotesIndex::new(vec![unpinned_new, pinned_old]);
        let empty = HashSet::new();

        // Pinned note is ordered first despite older timestamp.
        let all = select_notes(&index, "", None, None, &empty);
        assert_eq!(
            all.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b"]
        );

        // Multi-word AND across body + tag + link.
        let hits = select_notes(&index, "#dp board:c1", None, None, &empty);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "a");

        // Link-kind prefix in `link` and `link_kind`.
        assert_eq!(
            select_notes(&index, "", None, Some("wiki:"), &empty)[0].id,
            "b"
        );
        let only_pinned = select_notes_filtered(
            &index,
            &NotesFilter {
                pinned: Some(true),
                ..Default::default()
            },
            &empty,
        );
        assert_eq!(only_pinned.len(), 1);
        assert_eq!(only_pinned[0].id, "a");
        let by_kind = select_notes_filtered(
            &index,
            &NotesFilter {
                link_kind: Some("board"),
                ..Default::default()
            },
            &empty,
        );
        assert_eq!(by_kind.len(), 1);
        assert_eq!(by_kind[0].id, "a");
    }

    fn temp_state_with_workspace() -> (tempfile::TempDir, State, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws_dir = dir.path().join("ws");
        let data_dir = dir.path().join("data");
        std::fs::create_dir_all(ws_dir.join("notes")).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        let state = State::new_with_sources(Some(data_dir), Some(&ws_dir), &ws_dir);
        let ws = state.notes_workspace().unwrap();
        (dir, state, ws)
    }

    fn parse_list_payload(res: JsonReportResultJs) -> Value {
        assert!(res.ok, "notes_list failed: {:?}", res.error);
        serde_json::from_str(res.report_json.as_deref().unwrap()).unwrap()
    }

    #[test]
    fn notes_list_supports_offset_id_and_projection_flags() {
        let (dir, state, ws) = temp_state_with_workspace();
        let notes_dir = dir.path().join("ws/notes");
        // Write 5 notes: n1 (pinned, oldest), n2..n5 (unpinned, increasing created timestamps).
        let specs = [
            ("n1", "2025-01-01T00:00:00Z", true, "pinned #alpha"),
            ("n2", "2025-01-02T00:00:00Z", false, "second #beta"),
            ("n3", "2025-01-03T00:00:00Z", false, "third #alpha"),
            ("n4", "2025-01-04T00:00:00Z", false, "fourth #gamma"),
            ("n5", "2025-01-05T00:00:00Z", false, "fifth #alpha"),
        ];
        for (id, created, pinned, body) in specs {
            let pin_line = if pinned { "pinned: true\n" } else { "" };
            std::fs::write(
                notes_dir.join(format!("{id}.md")),
                format!("---\ncreated: {created}\n{pin_line}---\n{body}\n"),
            )
            .unwrap();
        }

        // Verify expected ordering from select_notes_filtered: pinned first, then newest first.
        let index = ws.notes_index_shared().unwrap();
        let expected_ids: Vec<&str> =
            select_notes_filtered(&index, &NotesFilter::default(), &HashSet::new())
                .into_iter()
                .map(|n| n.id.as_str())
                .collect();
        assert_eq!(expected_ids, vec!["n1", "n5", "n4", "n3", "n2"]);

        // Page 1: offset 0, limit 2.
        let page1 = parse_list_payload(state.notes_list(r#"{"offset":0,"limit":2}"#));
        assert_eq!(page1["total"], 5);
        assert_eq!(page1["all"], 5);
        assert_eq!(page1["pinned"], 1);
        let p1_ids: Vec<&str> = page1["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap())
            .collect();
        assert_eq!(p1_ids, vec!["n1", "n5"]);
        assert!(page1["notes"][0].get("render").is_some());
        assert!(!page1["tags"].as_array().unwrap().is_empty());

        // Page 2: offset 2, limit 2.
        let page2 = parse_list_payload(state.notes_list(r#"{"offset":2,"limit":2}"#));
        assert_eq!(page2["total"], 5);
        let p2_ids: Vec<&str> = page2["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap())
            .collect();
        assert_eq!(p2_ids, vec!["n4", "n3"]);

        // Page 3: offset 4, limit 2 -> 1 remaining note.
        let page3 = parse_list_payload(state.notes_list(r#"{"offset":4,"limit":2}"#));
        assert_eq!(page3["total"], 5);
        let p3_ids: Vec<&str> = page3["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap())
            .collect();
        assert_eq!(p3_ids, vec!["n2"]);

        // Exact `id` lookup with `include_tags: false` and `include_render: false`.
        NOTE_RENDER_COUNT.with(|c| c.set(0));
        let single = parse_list_payload(
            state
                .notes_list(r#"{"id":"n3","limit":1,"include_tags":false,"include_render":false}"#),
        );
        assert_eq!(single["total"], 1);
        assert_eq!(single["all"], 5);
        assert_eq!(single["pinned"], 1);
        assert_eq!(single["notes"].as_array().unwrap().len(), 1);
        assert_eq!(single["notes"][0]["id"], "n3");
        assert!(single["notes"][0].get("render").is_none());
        assert!(single["tags"].as_array().unwrap().is_empty());
        assert_eq!(NOTE_RENDER_COUNT.with(|c| c.get()), 0);
    }

    #[test]
    fn notes_list_300_notes_avoids_clones_sqlite_opens_and_redundant_renders() {
        let (dir, state, ws) = temp_state_with_workspace();
        let notes_dir = dir.path().join("ws/notes");
        for i in 0..300usize {
            let id = format!("note-{i:04}");
            let day = (i % 28) + 1;
            let hour = (i / 28) % 24;
            let sec = i % 60;
            let created = format!("2025-01-{day:02}T{hour:02}:00:{sec:02}Z");
            let mut links_yaml = String::new();
            let mut has_links = false;
            if i % 3 == 0 {
                links_yaml.push_str("  problems:\n    - board:c1/A\n");
                has_links = true;
            }
            if i % 5 == 0 {
                links_yaml.push_str("  vps:\n    - vp-1\n");
                has_links = true;
            }
            if i % 7 == 0 {
                links_yaml.push_str("  wikis:\n    - doc-1\n");
                has_links = true;
            }
            if i % 11 == 0 {
                links_yaml.push_str("  skills:\n    - dp\n");
                has_links = true;
            }
            if i % 13 == 0 {
                links_yaml.push_str("  snippets:\n    - segtree\n");
                has_links = true;
            }
            let links_block = if has_links {
                format!("links:\n{links_yaml}")
            } else {
                String::new()
            };
            let tag = if i % 2 == 0 { "#dp" } else { "#graph" };
            let body = format!("Note body {i} with **markdown** and $x^2$ {tag}");
            std::fs::write(
                notes_dir.join(format!("{id}.md")),
                format!("---\ncreated: {created}\n{links_block}---\n{body}\n"),
            )
            .unwrap();
        }

        // 1. Warm `notes_index_shared` returns the same Arc without cloning NotesIndex.
        let idx1 = ws.notes_index_shared().unwrap();
        let idx2 = ws.notes_index_shared().unwrap();
        assert_eq!(idx1.notes.len(), 300);
        assert!(std::sync::Arc::ptr_eq(&idx1, &idx2));

        // 2. `limit: 0` with `include_kind_counts: true` opens 0 SQLite databases and renders 0 notes.
        crate::info::INFO_SERVICE_OPEN_COUNT.with(|c| c.set(0));
        NOTE_RENDER_COUNT.with(|c| c.set(0));
        let counts_payload =
            parse_list_payload(state.notes_list(r#"{"limit":0,"include_kind_counts":true}"#));
        assert_eq!(
            crate::info::INFO_SERVICE_OPEN_COUNT.with(|c| c.get()),
            0,
            "limit: 0 must not open InfoService SQLite databases"
        );
        assert_eq!(NOTE_RENDER_COUNT.with(|c| c.get()), 0);

        // Verify `kind_counts` matches 5 separate `link_kind` queries exactly.
        let kc = counts_payload["kind_counts"].as_object().unwrap();
        for kind in xcpc_storage::NOTE_LINK_KINDS {
            let separate = parse_list_payload(
                state.notes_list(&format!(r#"{{"link_kind":"{kind}","limit":0}}"#)),
            );
            assert_eq!(
                kc[kind].as_u64().unwrap(),
                separate["total"].as_u64().unwrap(),
                "kind_counts mismatch for {kind}"
            );
        }
        assert_eq!(
            crate::info::INFO_SERVICE_OPEN_COUNT.with(|c| c.get()),
            0,
            "link_kind limit:0 queries must not open InfoService SQLite databases"
        );

        // 3. Linkless note lookup with `include_render: false` and `include_tags: false` opens 0 SQLite DBs and renders 0 notes.
        // Note `note-0001` has no links (1 is not divisible by 3, 5, 7, 11, or 13).
        crate::info::INFO_SERVICE_OPEN_COUNT.with(|c| c.set(0));
        NOTE_RENDER_COUNT.with(|c| c.set(0));
        let linkless = parse_list_payload(state.notes_list(
            r#"{"id":"note-0001","limit":1,"include_render":false,"include_tags":false}"#,
        ));
        assert_eq!(linkless["notes"].as_array().unwrap().len(), 1);
        assert!(linkless["notes"][0].get("render").is_none());
        assert!(linkless["tags"].as_array().unwrap().is_empty());
        assert_eq!(
            crate::info::INFO_SERVICE_OPEN_COUNT.with(|c| c.get()),
            0,
            "linkless query must not open InfoService SQLite databases"
        );
        assert_eq!(
            NOTE_RENDER_COUNT.with(|c| c.get()),
            0,
            "include_render: false must skip render_note_markdown"
        );

        // 4. Paginated query with `offset: 30, limit: 30` renders exactly 30 notes (not 60).
        NOTE_RENDER_COUNT.with(|c| c.set(0));
        let page2 = parse_list_payload(
            state.notes_list(r#"{"offset":30,"limit":30,"include_tags":false}"#),
        );
        assert_eq!(page2["notes"].as_array().unwrap().len(), 30);
        assert_eq!(page2["total"], 300);
        assert_eq!(NOTE_RENDER_COUNT.with(|c| c.get()), 30);
    }

    fn temp_test_dir(prefix: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "xcpc-notes-{prefix}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn notes_link_candidates_and_labels_use_lightweight_loaders() {
        let base = temp_test_dir("lightweight");
        let ws_dir = base.join("ws");
        let data_dir = base.join("data");
        std::fs::create_dir_all(ws_dir.join("snippets/meta-only")).unwrap();
        std::fs::create_dir_all(ws_dir.join("snippets/full-snip")).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(ws_dir.join("workspace.toml"), "name = \"test\"\n").unwrap();
        // Snippet with only snippet.toml (no code.hpp).
        std::fs::write(
            ws_dir.join("snippets/meta-only/snippet.toml"),
            "title = \"Segment Tree Meta Only\"\n",
        )
        .unwrap();
        // Snippet with both snippet.toml and code.hpp.
        std::fs::write(
            ws_dir.join("snippets/full-snip/snippet.toml"),
            "title = \"Fenwick Tree Full\"\n",
        )
        .unwrap();
        std::fs::write(
            ws_dir.join("snippets/full-snip/code.hpp"),
            "#pragma once\nstruct Fenwick {};\n",
        )
        .unwrap();

        let state =
            crate::state::State::new_with_sources(Some(data_dir.clone()), Some(&ws_dir), &ws_dir);

        // Query snippets: both meta-only (without code.hpp) and full-snip match.
        let res = state.notes_link_candidates("tree");
        assert!(res.ok, "notes_link_candidates failed: {:?}", res.error);
        let report: Value = serde_json::from_str(res.report_json.as_deref().unwrap()).unwrap();
        let groups = report["groups"].as_array().unwrap();
        let snippet_group = groups
            .iter()
            .find(|g| g["kind"] == "snippets")
            .expect("expected snippets group");
        let snippet_targets: Vec<&str> = snippet_group["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it["target"].as_str().unwrap())
            .collect();
        assert!(snippet_targets.contains(&"meta-only"));
        assert!(snippet_targets.contains(&"full-snip"));

        // Query skills: matches built-in default skill tree without requiring SyncDb data.
        let skill_res = state.notes_link_candidates("dp");
        assert!(skill_res.ok);
        let skill_report: Value =
            serde_json::from_str(skill_res.report_json.as_deref().unwrap()).unwrap();
        let skill_group = skill_report["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["kind"] == "skills")
            .expect("expected skills group");
        let skill_items = skill_group["items"].as_array().unwrap();
        assert!(!skill_items.is_empty());
        let first_skill_id = skill_items[0]["target"].as_str().unwrap().to_owned();

        // Exact parity with compute_current_progression node ids and names.
        let ws = state.notes_workspace().unwrap();
        let lightweight_skills = state.resolve_skill_node_names(Some(&ws)).unwrap();
        let full_prog = state.compute_current_progression(None).unwrap();
        let full_skills: Vec<_> = full_prog
            .nodes
            .into_iter()
            .map(|n| (n.id, n.name))
            .collect();
        assert_eq!(lightweight_skills, full_skills);

        // Names::label resolves both meta-only snippet and skill via notes_list.
        let write_res = state.notes_write(
            &json!({
                "body": "Testing lightweight labels",
                "links": {
                    "snippets": ["meta-only"],
                    "skills": [first_skill_id],
                }
            })
            .to_string(),
        );
        assert!(write_res.ok, "notes_write failed: {:?}", write_res.error);
        let list_res = state.notes_list("{}");
        assert!(list_res.ok, "notes_list failed: {:?}", list_res.error);
        let list_report: Value =
            serde_json::from_str(list_res.report_json.as_deref().unwrap()).unwrap();
        assert_eq!(
            list_report["labels"]["snippets:meta-only"]["label"],
            Value::String("Segment Tree Meta Only".to_owned())
        );
        assert!(
            list_report["labels"][format!("skills:{first_skill_id}")]["missing"].is_null(),
            "expected skill label to resolve cleanly"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn notes_link_candidates_handles_invalid_progression_toml_cleanly() {
        let base = temp_test_dir("invalid-prog");
        let ws_dir = base.join("ws");
        let data_dir = base.join("data");
        std::fs::create_dir_all(ws_dir.join("training")).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(ws_dir.join("workspace.toml"), "name = \"test\"\n").unwrap();
        std::fs::write(
            ws_dir.join("training/progression.toml"),
            "this is = [not valid toml",
        )
        .unwrap();

        let state = crate::state::State::new_with_sources(Some(data_dir), Some(&ws_dir), &ws_dir);
        let res = state.notes_link_candidates("dp");
        assert!(res.ok, "notes_link_candidates failed: {:?}", res.error);
        let report: Value = serde_json::from_str(res.report_json.as_deref().unwrap()).unwrap();
        let groups = report["groups"].as_array().unwrap();
        assert!(
            !groups.iter().any(|g| g["kind"] == "skills"),
            "invalid progression.toml should fall back to empty skill list"
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
