//! 笔记 MCP tools (Phase 10 §4.6): `list_notes`, `read_note`, `write_note` over the workspace's
//! `notes/*.md`. There is no delete tool.

use std::collections::HashSet;

use serde_json::{Map, Value, json};
use xcpc_info::InfoService;
use xcpc_storage::NoteLinks;

use super::core::{ToolErr, fail, opt_str, reject_unknown_keys, req_str, structured};
use super::info_mcp::{opt_usize, resolve_info_db_path};
use super::{ToolCallOutcome, ToolDispatcher};

/// The VP sessions of a `contest:<id>` link (empty without `info.db`).
pub fn link_sessions(link: Option<&str>) -> HashSet<String> {
    let Ok(path) = resolve_info_db_path() else {
        return HashSet::new();
    };
    if !path.exists() {
        return HashSet::new();
    }
    match InfoService::open(&path) {
        Ok(svc) => xcpc_app::notes::contest_sessions(&svc, link),
        Err(_) => HashSet::new(),
    }
}

impl ToolDispatcher {
    pub(crate) fn tool_list_notes(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["query", "tag", "link", "limit"], "list_notes")
            .map_err(|m| fail("invalid_arguments", m))?;
        let invalid = |m| fail("invalid_arguments", m);
        let query = opt_str(args, "query").map_err(invalid)?.unwrap_or_default();
        let tag = opt_str(args, "tag").map_err(invalid)?;
        let link = opt_str(args, "link").map_err(invalid)?;
        let limit = opt_usize(args, "limit").map_err(invalid)?.unwrap_or(50);
        let index = self
            .ws
            .notes_index()
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let sessions = link_sessions(link.as_deref());
        let matched = xcpc_app::notes::select_notes(
            &index,
            &query,
            tag.as_deref(),
            link.as_deref(),
            &sessions,
        );
        let total = matched.len();
        let notes: Vec<_> = matched.into_iter().take(limit).collect();
        Ok(structured(json!({ "total": total, "notes": notes })))
    }

    pub(crate) fn tool_read_note(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["id"], "read_note")
            .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let note = self
            .ws
            .read_note(id.trim())
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(json!({ "note": note })))
    }

    pub(crate) fn tool_write_note(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["id", "body", "links"], "write_note")
            .map_err(|m| fail("invalid_arguments", m))?;
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        let id = opt_str(args, "id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let body = req_str(args, "body").map_err(|m| fail("invalid_arguments", m))?;
        let links: Option<NoteLinks> = match args.get("links") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                serde_json::from_value(v.clone())
                    .map_err(|e| fail("invalid_arguments", format!("invalid `links`: {e}")))?,
            ),
        };
        let note = self
            .ws
            .write_note(id.as_deref(), &body, links.as_ref())
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(json!({ "ok": true, "note": note })))
    }
}

pub(crate) fn notes_tools() -> Value {
    let links_schema = json!({
        "type": "object",
        "description": "Objects the note is about. Each list is optional.",
        "properties": {
            "problems": { "type": "array", "items": { "type": "string" }, "description": "Problem identities: `board:<contest_id>/<label>` or `<platform>:<key>`." },
            "vps": { "type": "array", "items": { "type": "string" }, "description": "VP session ids." },
            "wikis": { "type": "array", "items": { "type": "string" }, "description": "Wiki document uids." },
            "skills": { "type": "array", "items": { "type": "string" }, "description": "Skill tree node ids." },
            "snippets": { "type": "array", "items": { "type": "string" }, "description": "Snippet slugs." }
        },
        "additionalProperties": false
    });
    json!([
        {
            "name": "list_notes",
            "title": "List notes",
            "description": "List the workspace's notes (`notes/*.md`, Memos style), newest first, with inline `#tags` and links. Filter by body text, tag, or a linked object (`<kind>:<target>` such as `problems:board:<contest>/F`, `contest:<board_contest_id>` for a whole VP round, or a bare target).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Case-insensitive substring of the body." },
                    "tag": { "type": "string", "description": "Tag without `#`." },
                    "link": { "type": "string", "description": "Linked object filter." },
                    "limit": { "type": "integer", "minimum": 1, "description": "Maximum notes to return (default 50)." }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "read_note",
            "title": "Read a note",
            "description": "Read one note by id (its file stem under `notes/`).",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string", "description": "Note id, e.g. `20261204-143000`." } },
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "write_note",
            "title": "Write a note",
            "description": "Create a note (omit `id`) or overwrite the body of an existing one, atomically. Tags are written inline in the body as `#tag`. `links` replaces the note's links when given. Unknown frontmatter fields are preserved. Refused under `--read-only`. There is no delete tool.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Existing note id to overwrite; omit to create." },
                    "body": { "type": "string", "description": "Markdown body (non-empty)." },
                    "links": links_schema
                },
                "required": ["body"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false }
        }
    ])
}
