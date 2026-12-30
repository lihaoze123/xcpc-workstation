//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]`) for Notes (`notes/*.md`).

use std::collections::BTreeMap;

use xcpc_storage::{Note, NoteLinks};

use crate::render_doc_types::FeedRenderDocJs;
use crate::training_types::LocalizedTextJs;

fn u32_sat(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

/// Typed links attached to a note (`problems`, `vps`, `wikis`, `skills`, `snippets`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteLinksJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub problems: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub vps: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub wikis: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub skills: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub snippets: Vec<String>,
}

impl From<NoteLinks> for NoteLinksJs {
    fn from(l: NoteLinks) -> Self {
        Self {
            problems: l.problems,
            vps: l.vps,
            wikis: l.wikis,
            skills: l.skills,
            snippets: l.snippets,
        }
    }
}

impl From<NoteLinksJs> for NoteLinks {
    fn from(l: NoteLinksJs) -> Self {
        Self {
            problems: l.problems,
            vps: l.vps,
            wikis: l.wikis,
            skills: l.skills,
            snippets: l.snippets,
        }
    }
}

/// One note in the timeline or returned by write/pin mutations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteViewJs {
    pub id: String,
    pub created: String,
    pub updated: String,
    pub links: NoteLinksJs,
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub pinned: bool,
    pub body: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub render: Option<FeedRenderDocJs>,
}

impl NoteViewJs {
    pub fn from_note(note: Note, render: Option<FeedRenderDocJs>) -> Self {
        Self {
            id: note.id,
            created: note.created,
            updated: note.updated,
            links: NoteLinksJs::from(note.links),
            tags: note.tags,
            pinned: note.pinned,
            body: note.body,
            render,
        }
    }
}

/// Display metadata for a linked object chip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteLinkLabelJs {
    pub label: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub sub: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub session_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub missing: bool,
}

/// Tag count entry in `NotesListPayloadJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteTagCountJs {
    pub tag: String,
    pub count: u32,
}

/// Request payload for `notes_list` and `notes_list_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NotesListRequestJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub query: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub tag: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub link: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub link_kind: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub pinned: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub offset: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub limit: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub include_render: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub include_tags: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub include_kind_counts: Option<bool>,
}

/// Request payload for `notes_write`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteWriteRequestJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub id: Option<String>,
    pub body: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub links: Option<NoteLinksJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub pinned: Option<bool>,
}

/// Timeline payload returned by `notes_list` / `notes_list_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NotesListPayloadJs {
    pub notes: Vec<NoteViewJs>,
    pub total: u32,
    pub all: u32,
    pub pinned: u32,
    pub tags: Vec<NoteTagCountJs>,
    pub labels: BTreeMap<String, NoteLinkLabelJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub kind_counts: Option<BTreeMap<String, u32>>,
}

/// Result of `notes_list` and `notes_list_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NotesListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<NotesListPayloadJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl NotesListResultJs {
    pub fn ok(data: NotesListPayloadJs) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `notes_write` and `notes_set_pinned`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteMutationResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<NoteViewJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl NoteMutationResultJs {
    pub fn ok(note: NoteViewJs) -> Self {
        Self {
            ok: true,
            note: Some(note),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            note: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `notes_link_counts`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteLinkCountsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub counts: BTreeMap<String, u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl NoteLinkCountsResultJs {
    pub fn ok(counts: BTreeMap<String, usize>) -> Self {
        Self {
            ok: true,
            counts: counts.into_iter().map(|(k, v)| (k, u32_sat(v))).collect(),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            counts: BTreeMap::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One candidate item in the `@` mention picker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteLinkCandidateJs {
    pub target: String,
    pub label: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub sub: Option<String>,
}

/// One grouped kind section in the `@` mention picker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteLinkCandidateGroupJs {
    pub kind: String,
    pub items: Vec<NoteLinkCandidateJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub more: u32,
}

/// Result of `notes_link_candidates` and `notes_link_candidates_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteLinkCandidatesResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub groups: Vec<NoteLinkCandidateGroupJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl NoteLinkCandidatesResultJs {
    pub fn ok(groups: Vec<NoteLinkCandidateGroupJs>) -> Self {
        Self {
            ok: true,
            groups,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            groups: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `notes_import_asset_file` and `pick_and_import_note_asset`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NoteAssetImportResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub cancelled: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rel_path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub file_name: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub is_image: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub size: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub markdown: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl NoteAssetImportResultJs {
    pub fn cancelled() -> Self {
        Self {
            ok: true,
            cancelled: true,
            ..Default::default()
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(error.into()),
            code: Some(code.into()),
            ..Default::default()
        }
    }
}
