//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]` / `JsValue`) for the Info Hub
//! (`xcpc-info`): feeds, navigation directory, site icons, OPML, scoreboards, Virtual
//! Participation (VP), and offline algorithm wiki packs.

use std::collections::BTreeMap;

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};
use xcpc_info::wiki_render::{WikiRenderDoc, WikiRenderSection};
use xcpc_info::{
    BoardContestMeta, BoardContestSummary, BoardMedal, BoardMedalConfig, BoardMedalLine,
    BoardMedalLines, BoardProblemCell, BoardProblemCellStatus, BoardProblemStat, BoardRow,
    BoardRuleSet, BoardRunStatus, BoardStandings, CustomNavEntry, CustomNavInput, CustomNavPatch,
    InfoItem, InfoItemSummary, InfoSource, LocalizedText as InfoLocalizedText, NavCategoryGroup,
    NavColumnLabels, NavEntry, NavLayout, NavListResult, OpmlImportReport, SkillWikiLink,
    SourceFilter, SourceKind, SyncResult, SyncStatus, TaslAttribution, TeamTimelineEntry,
    UpsolveRecommendation, VirtualMedalDelta, VpFinishSummary, VpRun, VpSession, WikiCodeBlock,
    WikiDoc, WikiDocToc, WikiLayoutFlavor, WikiMathDiagnostic, WikiMathFormula, WikiNavNode,
    WikiPack, WikiPackKind, WikiSearchHit, WikiSectionMeta, WikiSyncReport,
};

use crate::info::{VpAddRunInput, VpSettingsPatch, VpStartInput, VpUpdateRunPatch};
use crate::render_doc_types::{FeedRenderDocJs, RenderBlockJs, RenderFootnoteJs};
use crate::training_types::LocalizedTextJs;
#[cfg(feature = "nsh")]
use crate::types::{read_opt_field, read_patch_field, write_opt_field, write_patch_field};
use xcpc_domain::Patch;

fn u32_sat(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

fn u32_sat_i64(v: i64) -> u32 {
    u32::try_from(v).unwrap_or(if v < 0 { 0 } else { u32::MAX })
}

fn opt_localized(lt: Option<InfoLocalizedText>) -> Option<LocalizedTextJs> {
    lt.map(LocalizedTextJs::from)
}

// ---- String Enum Helpers ---------------------------------------------------------------

macro_rules! define_string_enum_js {
    (
        $(#[$meta:meta])*
        pub struct $name:ident ($ts_union:literal);
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct $name(pub String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        #[cfg(feature = "nsh")]
        impl JsValue for $name {
            fn ts_type(types: &mut TsTypes) -> String {
                types.declare(stringify!($name), |_| {
                    format!("export type {} = {};", stringify!($name), $ts_union)
                })
            }

            fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
                String::from_js(value).map(Self)
            }

            fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
                self.0.to_js(host)
            }
        }
    };
}

define_string_enum_js! {
    /// Kind of information source stored in `info_sources`.
    pub struct SourceKindJs(
        "\"feed_url\" | \"nav_url\" | \"declarative_feed\" | \"plugin_feed\" | \"plugin_nav\" | \"xcpcio_board\" | \"clics_board\" | \"srk_board\" | \"local_board\" | \"plugin_board\""
    );
}

impl From<SourceKind> for SourceKindJs {
    fn from(k: SourceKind) -> Self {
        Self(k.as_str().to_owned())
    }
}

define_string_enum_js! {
    /// Display layout mode for a navigation/directory category.
    pub struct NavLayoutJs("\"grid\" | \"table\"");
}

impl From<NavLayout> for NavLayoutJs {
    fn from(l: NavLayout) -> Self {
        Self(l.as_str().to_owned())
    }
}

define_string_enum_js! {
    /// Outcome of syncing a single info source.
    pub struct SyncStatusJs(
        "\"updated\" | \"not_modified\" | \"unchanged_hash\" | \"skipped_cooldown\" | \"error\""
    );
}

impl From<SyncStatus> for SyncStatusJs {
    fn from(s: SyncStatus) -> Self {
        let raw = match s {
            SyncStatus::Updated => "updated",
            SyncStatus::NotModified => "not_modified",
            SyncStatus::UnchangedHash => "unchanged_hash",
            SyncStatus::SkippedCooldown => "skipped_cooldown",
            SyncStatus::Error => "error",
        };
        Self(raw.to_owned())
    }
}

define_string_enum_js! {
    /// Scoring / ranking ruleset variant for board standings and VP playback.
    pub struct BoardRuleSetJs("\"original\" | \"icpc\" | \"ccpc2026\"");
}

impl From<BoardRuleSet> for BoardRuleSetJs {
    fn from(r: BoardRuleSet) -> Self {
        Self(r.as_str().to_owned())
    }
}

define_string_enum_js! {
    /// Medal tier awarded to a team on a scoreboard.
    pub struct BoardMedalJs("\"gold\" | \"silver\" | \"bronze\" | \"honorable\"");
}

impl From<BoardMedal> for BoardMedalJs {
    fn from(m: BoardMedal) -> Self {
        Self(m.as_str().to_owned())
    }
}

define_string_enum_js! {
    /// Normalized submission verdict across board protocols and VP runs.
    pub struct BoardRunStatusJs(
        "\"AC\" | \"WA\" | \"TLE\" | \"MLE\" | \"RE\" | \"CE\" | \"PENDING\" | \"REJECTED\""
    );
}

impl From<BoardRunStatus> for BoardRunStatusJs {
    fn from(s: BoardRunStatus) -> Self {
        Self(s.as_str().to_owned())
    }
}

define_string_enum_js! {
    /// Display status of a single problem cell on the scoreboard.
    pub struct BoardProblemCellStatusJs(
        "\"untried\" | \"accepted\" | \"first_blood\" | \"attempted\" | \"frozen\""
    );
}

impl From<BoardProblemCellStatus> for BoardProblemCellStatusJs {
    fn from(s: BoardProblemCellStatus) -> Self {
        let raw = match s {
            BoardProblemCellStatus::Untried => "untried",
            BoardProblemCellStatus::Accepted => "accepted",
            BoardProblemCellStatus::FirstBlood => "first_blood",
            BoardProblemCellStatus::Attempted => "attempted",
            BoardProblemCellStatus::Frozen => "frozen",
        };
        Self(raw.to_owned())
    }
}

define_string_enum_js! {
    /// Origin kind of a mounted or installed wiki knowledge pack.
    pub struct WikiPackKindJs("\"local_dir\" | \"kpack\" | \"plugin_pack\"");
}

impl From<WikiPackKind> for WikiPackKindJs {
    fn from(k: WikiPackKind) -> Self {
        Self(k.as_str().to_owned())
    }
}

define_string_enum_js! {
    /// Directory & navigation layout flavor of a wiki pack.
    pub struct WikiLayoutFlavorJs("\"mkdocs\" | \"literate_nav\" | \"flat_dir\"");
}

impl From<WikiLayoutFlavor> for WikiLayoutFlavorJs {
    fn from(f: WikiLayoutFlavor) -> Self {
        Self(f.as_str().to_owned())
    }
}

// ---- Phase 9A: Sources, Feeds, Navigation & OPML ---------------------------------------

/// Per-source query-time keyword filter for dynamic feed items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SourceFilterJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub exclude_keywords: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub include_keywords: Vec<String>,
}

impl From<SourceFilter> for SourceFilterJs {
    fn from(f: SourceFilter) -> Self {
        Self {
            exclude_keywords: f.exclude_keywords,
            include_keywords: f.include_keywords,
        }
    }
}

/// Configured native or plugin information source.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoSourceJs {
    pub id: String,
    pub kind: SourceKindJs,
    pub name: LocalizedTextJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub plugin_id: Option<String>,
    pub enabled: bool,
    pub ttl_seconds: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub etag: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_modified: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub body_hash: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_synced_at: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_error: Option<String>,
    pub consecutive_failures: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub next_retry_at: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub config_json: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub filter: Option<SourceFilterJs>,
    pub created_at: f64,
}

impl From<InfoSource> for InfoSourceJs {
    fn from(s: InfoSource) -> Self {
        let filter = if s.filter.is_empty() {
            None
        } else {
            Some(SourceFilterJs::from(s.filter))
        };
        Self {
            id: s.id,
            kind: SourceKindJs::from(s.kind),
            name: LocalizedTextJs::from(s.name),
            url: s.url,
            plugin_id: s.plugin_id,
            enabled: s.enabled,
            ttl_seconds: s.ttl_seconds as f64,
            etag: s.etag,
            last_modified: s.last_modified,
            body_hash: s.body_hash,
            last_synced_at: s.last_synced_at.map(|v| v as f64),
            last_error: s.last_error,
            consecutive_failures: u32_sat_i64(s.consecutive_failures),
            next_retry_at: s.next_retry_at.map(|v| v as f64),
            config_json: s.config_json,
            filter,
            created_at: s.created_at as f64,
        }
    }
}

/// Result of `info_list_sources`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoSourcesResultJs {
    pub ok: bool,
    pub sources: Vec<InfoSourceJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoSourcesResultJs {
    pub fn ok(sources: Vec<InfoSourceJs>) -> Self {
        Self {
            ok: true,
            sources,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            sources: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of single-source mutations (`info_add_feed_source`, `info_add_nav_source`,
/// `info_add_board_source`, `info_update_source`, `info_set_source_filter`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoSourceResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source: Option<InfoSourceJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoSourceResultJs {
    pub fn ok(source: InfoSourceJs) -> Self {
        Self {
            ok: true,
            source: Some(source),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            source: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Outcome of syncing one info source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoSyncResultJs {
    pub source_id: String,
    pub status: SyncStatusJs,
    pub items_upserted: u32,
    pub items_pruned: u32,
    pub warnings: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

impl From<SyncResult> for InfoSyncResultJs {
    fn from(r: SyncResult) -> Self {
        Self {
            source_id: r.source_id,
            status: SyncStatusJs::from(r.status),
            items_upserted: u32_sat(r.items_upserted),
            items_pruned: u32_sat(r.items_pruned),
            warnings: r.warnings,
            error: r.error,
        }
    }
}

/// Result of `info_sync` / `info_sync_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoSyncResultsJs {
    pub ok: bool,
    pub results: Vec<InfoSyncResultJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoSyncResultsJs {
    pub fn ok(results: Vec<InfoSyncResultJs>) -> Self {
        Self {
            ok: true,
            results,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            results: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Lightweight feed item summary without full Markdown body.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoItemSummaryJs {
    pub id: String,
    pub source_id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_name: Option<LocalizedTextJs>,
    pub external_id: String,
    pub title: String,
    pub url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub author: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub published_at: Option<f64>,
    pub fetched_at: f64,
    pub summary_md: String,
    pub tags: Vec<String>,
    pub is_read: bool,
    pub is_starred: bool,
}

impl From<InfoItemSummary> for InfoItemSummaryJs {
    fn from(it: InfoItemSummary) -> Self {
        Self {
            id: it.id,
            source_id: it.source_id,
            source_name: opt_localized(it.source_name),
            external_id: it.external_id,
            title: it.title,
            url: it.url,
            author: it.author,
            published_at: it.published_at.map(|v| v as f64),
            fetched_at: it.fetched_at as f64,
            summary_md: it.summary_md,
            tags: it.tags,
            is_read: it.is_read,
            is_starred: it.is_starred,
        }
    }
}

/// Full dynamic feed item including sanitized Markdown content.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoItemJs {
    pub id: String,
    pub source_id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_name: Option<LocalizedTextJs>,
    pub external_id: String,
    pub title: String,
    pub url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub author: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub published_at: Option<f64>,
    pub fetched_at: f64,
    pub summary_md: String,
    pub content_md: String,
    pub tags: Vec<String>,
    pub is_read: bool,
    pub is_starred: bool,
}

impl From<InfoItem> for InfoItemJs {
    fn from(it: InfoItem) -> Self {
        Self {
            id: it.id,
            source_id: it.source_id,
            source_name: opt_localized(it.source_name),
            external_id: it.external_id,
            title: it.title,
            url: it.url,
            author: it.author,
            published_at: it.published_at.map(|v| v as f64),
            fetched_at: it.fetched_at as f64,
            summary_md: it.summary_md,
            content_md: it.content_md,
            tags: it.tags,
            is_read: it.is_read,
            is_starred: it.is_starred,
        }
    }
}

/// Result of `info_list_items`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoItemsResultJs {
    pub ok: bool,
    pub items: Vec<InfoItemSummaryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoItemsResultJs {
    pub fn ok(items: Vec<InfoItemSummaryJs>) -> Self {
        Self {
            ok: true,
            items,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            items: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_render_item` / `info_render_item_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoRenderedItemResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub item: Option<InfoItemJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub render: Option<FeedRenderDocJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoRenderedItemResultJs {
    pub fn ok(item: InfoItemJs, render: FeedRenderDocJs) -> Self {
        Self {
            ok: true,
            item: Some(item),
            render: Some(render),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            item: None,
            render: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_mark_all_read`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoMarkAllReadResultJs {
    pub ok: bool,
    pub updated: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoMarkAllReadResultJs {
    pub fn ok(updated: usize) -> Self {
        Self {
            ok: true,
            updated: u32_sat(updated),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            updated: 0,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Optional localized column headers for `table` navigation categories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NavColumnLabelsJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copy: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub meta: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<LocalizedTextJs>,
}

impl From<NavColumnLabels> for NavColumnLabelsJs {
    fn from(l: NavColumnLabels) -> Self {
        Self {
            copy: opt_localized(l.copy),
            meta: opt_localized(l.meta),
            note: opt_localized(l.note),
        }
    }
}

/// Aggregated navigation entry (remote manifest, plugin nav, or custom nav).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NavEntryJs {
    pub id: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_name: Option<LocalizedTextJs>,
    pub category: String,
    pub category_label: LocalizedTextJs,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    pub description: LocalizedTextJs,
    pub tags: Vec<String>,
    pub sort_order: f64,
    pub is_pinned: bool,
    pub is_custom: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copy_value: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copy_label: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub meta: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub icon: Option<String>,
}

impl From<NavEntry> for NavEntryJs {
    fn from(e: NavEntry) -> Self {
        Self {
            id: e.id,
            source_id: e.source_id,
            source_name: opt_localized(e.source_name),
            category: e.category,
            category_label: LocalizedTextJs::from(e.category_label),
            title: e.title,
            url: e.url,
            description: LocalizedTextJs::from(e.description),
            tags: e.tags,
            sort_order: e.sort_order as f64,
            is_pinned: e.is_pinned,
            is_custom: e.is_custom,
            copy_value: e.copy_value,
            copy_label: opt_localized(e.copy_label),
            meta: opt_localized(e.meta),
            note: opt_localized(e.note),
            detail: opt_localized(e.detail),
            icon: e.icon,
        }
    }
}

/// User-created custom navigation link or directory item.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CustomNavEntryJs {
    pub id: String,
    pub category: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copy_value: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copy_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub meta: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
    pub created_at: f64,
    pub updated_at: f64,
}

impl From<CustomNavEntry> for CustomNavEntryJs {
    fn from(e: CustomNavEntry) -> Self {
        Self {
            id: e.id,
            category: e.category,
            title: e.title,
            url: e.url,
            description: e.description,
            tags: e.tags,
            copy_value: e.copy_value,
            copy_label: e.copy_label,
            meta: e.meta,
            note: e.note,
            detail: e.detail,
            created_at: e.created_at as f64,
            updated_at: e.updated_at as f64,
        }
    }
}

/// Input payload for `info_add_custom_nav`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CustomNavInputJs {
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub category: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copy_value: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copy_label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub meta: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub note: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<String>,
}

impl From<&CustomNavInputJs> for CustomNavInput {
    fn from(input: &CustomNavInputJs) -> Self {
        Self {
            title: input.title.clone(),
            url: input.url.clone(),
            category: input.category.clone(),
            description: input.description.clone(),
            tags: input.tags.clone(),
            copy_value: input.copy_value.clone(),
            copy_label: input.copy_label.clone(),
            meta: input.meta.clone(),
            note: input.note.clone(),
            detail: input.detail.clone(),
        }
    }
}

/// Patch payload for `info_update_custom_nav`.
///
/// Optional nullable fields distinguish `undefined` (`Patch::Keep`), `null` (`Patch::Clear`),
/// and a string value (`Patch::Set`; blank strings also clear).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomNavPatchJs {
    pub title: Option<String>,
    pub url: Patch<String>,
    pub category: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    pub copy_value: Patch<String>,
    pub copy_label: Patch<String>,
    pub meta: Patch<String>,
    pub note: Patch<String>,
    pub detail: Patch<String>,
}

fn patch_str_to_opt_opt(p: &Patch<String>) -> Option<Option<String>> {
    match p {
        Patch::Keep => None,
        Patch::Clear => Some(None),
        Patch::Set(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Some(None)
            } else {
                Some(Some(trimmed.to_owned()))
            }
        }
    }
}

impl From<&CustomNavPatchJs> for CustomNavPatch {
    fn from(p: &CustomNavPatchJs) -> Self {
        Self {
            title: p.title.clone(),
            url: patch_str_to_opt_opt(&p.url),
            category: p.category.clone(),
            description: p.description.clone(),
            tags: p.tags.clone(),
            copy_value: patch_str_to_opt_opt(&p.copy_value),
            copy_label: patch_str_to_opt_opt(&p.copy_label),
            meta: patch_str_to_opt_opt(&p.meta),
            note: patch_str_to_opt_opt(&p.note),
            detail: patch_str_to_opt_opt(&p.detail),
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for CustomNavPatchJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("CustomNavPatchJs", |_| {
            "export interface CustomNavPatchJs {\n  \
               title?: string;\n  \
               url?: string | null;\n  \
               category?: string;\n  \
               description?: string;\n  \
               tags?: string[];\n  \
               copyValue?: string | null;\n  \
               copyLabel?: string | null;\n  \
               meta?: string | null;\n  \
               note?: string | null;\n  \
               detail?: string | null;\n\
             }"
            .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("a CustomNavPatchJs object"));
        }
        Ok(Self {
            title: read_opt_field(value, "title")?,
            url: read_patch_field(value, "url")?,
            category: read_opt_field(value, "category")?,
            description: read_opt_field(value, "description")?,
            tags: read_opt_field(value, "tags")?,
            copy_value: read_patch_field(value, "copyValue")?,
            copy_label: read_patch_field(value, "copyLabel")?,
            meta: read_patch_field(value, "meta")?,
            note: read_patch_field(value, "note")?,
            detail: read_patch_field(value, "detail")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        write_opt_field(host, obj, "title", &self.title)?;
        write_patch_field(host, obj, "url", &self.url)?;
        write_opt_field(host, obj, "category", &self.category)?;
        write_opt_field(host, obj, "description", &self.description)?;
        write_opt_field(host, obj, "tags", &self.tags)?;
        write_patch_field(host, obj, "copyValue", &self.copy_value)?;
        write_patch_field(host, obj, "copyLabel", &self.copy_label)?;
        write_patch_field(host, obj, "meta", &self.meta)?;
        write_patch_field(host, obj, "note", &self.note)?;
        write_patch_field(host, obj, "detail", &self.detail)?;
        Ok(owned)
    }
}

/// Result of `info_add_custom_nav` and `info_update_custom_nav`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CustomNavEntryResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub entry: Option<CustomNavEntryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl CustomNavEntryResultJs {
    pub fn ok(entry: CustomNavEntryJs) -> Self {
        Self {
            ok: true,
            entry: Some(entry),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            entry: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Navigation category group for UI presentation.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NavCategoryGroupJs {
    pub id: String,
    pub label: LocalizedTextJs,
    pub order: f64,
    pub layout: NavLayoutJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub column_labels: Option<NavColumnLabelsJs>,
    pub entries: Vec<NavEntryJs>,
}

impl From<NavCategoryGroup> for NavCategoryGroupJs {
    fn from(g: NavCategoryGroup) -> Self {
        Self {
            id: g.id,
            label: LocalizedTextJs::from(g.label),
            order: g.order as f64,
            layout: NavLayoutJs::from(g.layout),
            column_labels: g.column_labels.map(NavColumnLabelsJs::from),
            entries: g.entries.into_iter().map(NavEntryJs::from).collect(),
        }
    }
}

/// Aggregated navigation view containing pinned entries and categorized groups.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct NavListJs {
    pub pinned: Vec<NavEntryJs>,
    pub categories: Vec<NavCategoryGroupJs>,
}

impl From<NavListResult> for NavListJs {
    fn from(r: NavListResult) -> Self {
        Self {
            pinned: r.pinned.into_iter().map(NavEntryJs::from).collect(),
            categories: r
                .categories
                .into_iter()
                .map(NavCategoryGroupJs::from)
                .collect(),
        }
    }
}

/// Result of `info_list_nav`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoNavListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub nav: Option<NavListJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoNavListResultJs {
    pub fn ok(nav: NavListJs) -> Self {
        Self {
            ok: true,
            nav: Some(nav),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            nav: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_icons_cached` and `info_icons_resolve_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoIconsResultJs {
    pub ok: bool,
    pub icons: BTreeMap<String, String>,
    pub pending: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoIconsResultJs {
    pub fn ok(icons: BTreeMap<String, String>, pending: Vec<String>) -> Self {
        Self {
            ok: true,
            icons,
            pending,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            icons: BTreeMap::new(),
            pending: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Report returned by OPML import.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct OpmlImportReportJs {
    pub added: Vec<InfoSourceJs>,
    pub skipped_duplicates: u32,
    pub warnings: Vec<String>,
}

impl From<OpmlImportReport> for OpmlImportReportJs {
    fn from(r: OpmlImportReport) -> Self {
        Self {
            added: r.added.into_iter().map(InfoSourceJs::from).collect(),
            skipped_duplicates: u32_sat(r.skipped_duplicates),
            warnings: r.warnings,
        }
    }
}

/// Result of `info_import_opml` / `info_import_opml_dialog`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoOpmlImportResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<OpmlImportReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoOpmlImportResultJs {
    pub fn ok(report: OpmlImportReportJs) -> Self {
        Self {
            ok: true,
            report: Some(report),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_export_opml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct InfoOpmlExportResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub opml: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl InfoOpmlExportResultJs {
    pub fn ok(opml: String) -> Self {
        Self {
            ok: true,
            opml: Some(opml),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            opml: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- Phase 9B: Boards & Virtual Participation (VP) -------------------------------------

/// Medal allocation rule for a contest (`mode`: `"count"` or `"ratio"`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardMedalConfigJs {
    pub mode: String,
    pub gold: f64,
    pub silver: f64,
    pub bronze: f64,
}

impl From<BoardMedalConfig> for BoardMedalConfigJs {
    fn from(c: BoardMedalConfig) -> Self {
        match c {
            BoardMedalConfig::Count {
                gold,
                silver,
                bronze,
            } => Self {
                mode: "count".to_owned(),
                gold: gold as f64,
                silver: silver as f64,
                bronze: bronze as f64,
            },
            BoardMedalConfig::Ratio {
                gold,
                silver,
                bronze,
            } => Self {
                mode: "ratio".to_owned(),
                gold,
                silver,
                bronze,
            },
        }
    }
}

/// Unified contest metadata across SRK, XCPCIO, CLICS, and `info_source` plugins.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardContestMetaJs {
    pub id: String,
    pub source_id: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub year: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub group: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub short_title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub index_order: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub start_time: Option<f64>,
    pub duration_seconds: f64,
    pub frozen_seconds: f64,
    pub problem_count: u32,
    pub problem_labels: Vec<String>,
    pub penalty_minutes: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub medals: Option<BoardMedalConfigJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub groups: BTreeMap<String, String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data_url: Option<String>,
}

impl From<BoardContestMeta> for BoardContestMetaJs {
    fn from(m: BoardContestMeta) -> Self {
        Self {
            id: m.id,
            source_id: m.source_id,
            title: m.title,
            year: m.year,
            group: m.group,
            short_title: m.short_title,
            index_order: m.index_order,
            start_time: m.start_time.map(|v| v as f64),
            duration_seconds: m.duration_seconds as f64,
            frozen_seconds: m.frozen_seconds as f64,
            problem_count: u32_sat(m.problem_count),
            problem_labels: m.problem_labels,
            penalty_minutes: m.penalty_minutes as f64,
            medals: m.medals.map(BoardMedalConfigJs::from),
            groups: m.groups,
            data_url: m.data_url,
        }
    }
}

/// Lightweight indexed board contest summary.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardContestSummaryJs {
    pub id: String,
    pub source_id: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub year: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub start_time: Option<f64>,
    pub duration_seconds: f64,
    pub frozen_seconds: f64,
    pub problem_count: u32,
    pub meta: BoardContestMetaJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data_cached_at: Option<f64>,
    pub is_cached: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub solved_counts: Option<Vec<u32>>,
}

impl From<BoardContestSummary> for BoardContestSummaryJs {
    fn from(s: BoardContestSummary) -> Self {
        Self {
            id: s.id,
            source_id: s.source_id,
            title: s.title,
            year: s.year,
            start_time: s.start_time.map(|v| v as f64),
            duration_seconds: s.duration_seconds as f64,
            frozen_seconds: s.frozen_seconds as f64,
            problem_count: u32_sat(s.problem_count),
            meta: BoardContestMetaJs::from(s.meta),
            data_cached_at: s.data_cached_at.map(|v| v as f64),
            is_cached: s.is_cached,
            solved_counts: s
                .solved_counts
                .map(|v| v.into_iter().map(u32_sat).collect()),
        }
    }
}

/// Result of `info_import_local_board` / `info_import_local_board_dialog`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardContestSummaryResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest: Option<BoardContestSummaryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BoardContestSummaryResultJs {
    pub fn ok(contest: BoardContestSummaryJs) -> Self {
        Self {
            ok: true,
            contest: Some(contest),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            contest: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_clear_board_cache`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardCacheClearResultJs {
    pub ok: bool,
    pub removed: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BoardCacheClearResultJs {
    pub fn ok(removed: usize) -> Self {
        Self {
            ok: true,
            removed: u32_sat(removed),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            removed: 0,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_list_boards`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardContestsResultJs {
    pub ok: bool,
    pub contests: Vec<BoardContestSummaryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BoardContestsResultJs {
    pub fn ok(contests: Vec<BoardContestSummaryJs>) -> Self {
        Self {
            ok: true,
            contests,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            contests: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One row of the grouped contest directory: a formal contest and its paired warmup, if any.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardListEntryJs {
    pub contest: BoardContestSummaryJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub warmup: Option<BoardContestSummaryJs>,
}

impl From<xcpc_info::BoardListEntry> for BoardListEntryJs {
    fn from(e: xcpc_info::BoardListEntry) -> Self {
        Self {
            contest: BoardContestSummaryJs::from(e.contest),
            warmup: e.warmup.map(BoardContestSummaryJs::from),
        }
    }
}

/// One section under a board type tab (e.g. a season, province, or year).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardSectionJs {
    pub key: String,
    pub board_type: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub label: Option<String>,
    pub entries: Vec<BoardListEntryJs>,
}

impl From<xcpc_info::BoardSection> for BoardSectionJs {
    fn from(s: xcpc_info::BoardSection) -> Self {
        Self {
            key: s.key,
            board_type: s.board_type,
            label: s.label,
            entries: s.entries.into_iter().map(BoardListEntryJs::from).collect(),
        }
    }
}

/// Top-level browse tab in the grouped contest directory.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardTypeTabJs {
    pub key: String,
    pub sections: Vec<BoardSectionJs>,
    pub count: u32,
}

impl From<xcpc_info::BoardTypeTab> for BoardTypeTabJs {
    fn from(t: xcpc_info::BoardTypeTab) -> Self {
        Self {
            key: t.key,
            sections: t.sections.into_iter().map(BoardSectionJs::from).collect(),
            count: u32_sat(t.count),
        }
    }
}

/// Result of `info_list_board_directory`: flat contests plus Rust-grouped tabs with paired warmups.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardDirectoryResultJs {
    pub ok: bool,
    pub contests: Vec<BoardContestSummaryJs>,
    pub tabs: Vec<BoardTypeTabJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BoardDirectoryResultJs {
    pub fn ok(contests: Vec<BoardContestSummaryJs>, tabs: Vec<BoardTypeTabJs>) -> Self {
        Self {
            ok: true,
            contests,
            tabs,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            contests: Vec::new(),
            tabs: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Per-team, per-problem cell in computed standings.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardProblemCellJs {
    pub problem_index: u32,
    pub status: BoardProblemCellStatusJs,
    pub attempts: u32,
    pub pending_attempts: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ac_time_seconds: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ac_time_minutes: Option<f64>,
    pub is_first_blood: bool,
}

impl From<BoardProblemCell> for BoardProblemCellJs {
    fn from(c: BoardProblemCell) -> Self {
        Self {
            problem_index: u32_sat(c.problem_index),
            status: BoardProblemCellStatusJs::from(c.status),
            attempts: c.attempts,
            pending_attempts: c.pending_attempts,
            ac_time_seconds: c.ac_time_seconds.map(|v| v as f64),
            ac_time_minutes: c.ac_time_minutes.map(|v| v as f64),
            is_first_blood: c.is_first_blood,
        }
    }
}

/// Single team row in computed standings.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardRowJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rank: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub official_rank: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub school_rank: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub is_unofficial: bool,
    pub team_id: String,
    pub team_name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub organization: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub groups: Vec<String>,
    pub is_virtual: bool,
    pub solved: u32,
    pub penalty_minutes: f64,
    pub last_ac_seconds: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub medal: Option<BoardMedalJs>,
    pub cells: Vec<BoardProblemCellJs>,
}

impl From<BoardRow> for BoardRowJs {
    fn from(r: BoardRow) -> Self {
        Self {
            rank: r.rank.map(u32_sat),
            official_rank: r.official_rank.map(u32_sat),
            school_rank: r.school_rank.map(u32_sat),
            is_unofficial: r.is_unofficial,
            team_id: r.team_id,
            team_name: r.team_name,
            organization: r.organization,
            groups: r.groups,
            is_virtual: r.is_virtual,
            solved: r.solved,
            penalty_minutes: r.penalty_minutes as f64,
            last_ac_seconds: r.last_ac_seconds as f64,
            medal: r.medal.map(BoardMedalJs::from),
            cells: r.cells.into_iter().map(BoardProblemCellJs::from).collect(),
        }
    }
}

/// Per-problem aggregate statistics across the contest.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardProblemStatJs {
    pub problem_index: u32,
    pub label: String,
    pub solved_count: u32,
    pub attempted_teams: u32,
    pub total_submissions: u32,
    pub solve_rate: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub first_blood_team_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub first_blood_time_seconds: Option<f64>,
}

impl From<BoardProblemStat> for BoardProblemStatJs {
    fn from(s: BoardProblemStat) -> Self {
        Self {
            problem_index: u32_sat(s.problem_index),
            label: s.label,
            solved_count: u32_sat(s.solved_count),
            attempted_teams: u32_sat(s.attempted_teams),
            total_submissions: u32_sat(s.total_submissions),
            solve_rate: s.solve_rate,
            first_blood_team_id: s.first_blood_team_id,
            first_blood_time_seconds: s.first_blood_time_seconds.map(|v| v as f64),
        }
    }
}

/// Cutoff threshold for a single medal tier.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardMedalLineJs {
    pub medal: BoardMedalJs,
    pub cutoff_rank: u32,
    pub solved: u32,
    pub penalty_minutes: f64,
}

impl From<BoardMedalLine> for BoardMedalLineJs {
    fn from(l: BoardMedalLine) -> Self {
        Self {
            medal: BoardMedalJs::from(l.medal),
            cutoff_rank: u32_sat(l.cutoff_rank),
            solved: l.solved,
            penalty_minutes: l.penalty_minutes as f64,
        }
    }
}

/// Gold / Silver / Bronze cutoff lines.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardMedalLinesJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub gold: Option<BoardMedalLineJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub silver: Option<BoardMedalLineJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub bronze: Option<BoardMedalLineJs>,
}

impl From<BoardMedalLines> for BoardMedalLinesJs {
    fn from(l: BoardMedalLines) -> Self {
        Self {
            gold: l.gold.map(BoardMedalLineJs::from),
            silver: l.silver.map(BoardMedalLineJs::from),
            bronze: l.bronze.map(BoardMedalLineJs::from),
        }
    }
}

/// Distance from the virtual team's current standing to the next higher medal line.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VirtualMedalDeltaJs {
    pub target_medal: BoardMedalJs,
    pub solved_gap: i32,
    pub penalty_gap_minutes: f64,
}

impl From<VirtualMedalDelta> for VirtualMedalDeltaJs {
    fn from(d: VirtualMedalDelta) -> Self {
        Self {
            target_medal: BoardMedalJs::from(d.target_medal),
            solved_gap: d.solved_gap,
            penalty_gap_minutes: d.penalty_gap_minutes as f64,
        }
    }
}

/// Chronological submission event for a single team's timeline drawer.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TeamTimelineEntryJs {
    pub run_id: String,
    pub problem_index: u32,
    pub problem_label: String,
    pub timestamp_seconds: f64,
    pub status: BoardRunStatusJs,
    pub is_first_blood: bool,
}

impl From<TeamTimelineEntry> for TeamTimelineEntryJs {
    fn from(e: TeamTimelineEntry) -> Self {
        Self {
            run_id: e.run_id,
            problem_index: u32_sat(e.problem_index),
            problem_label: e.problem_label,
            timestamp_seconds: e.timestamp_seconds as f64,
            status: BoardRunStatusJs::from(e.status),
            is_first_blood: e.is_first_blood,
        }
    }
}

/// Result of `info_get_board_team_timeline` / `info_get_board_team_timeline_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardTeamTimelineResultJs {
    pub ok: bool,
    pub entries: Vec<TeamTimelineEntryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BoardTeamTimelineResultJs {
    pub fn ok(entries: Vec<TeamTimelineEntryJs>) -> Self {
        Self {
            ok: true,
            entries,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            entries: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Recommended upsolve problem ordered by real contest solve rate descending.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct UpsolveRecommendationJs {
    pub problem_index: u32,
    pub problem_label: String,
    pub solved_count: u32,
    pub solve_rate: f64,
    pub virtual_attempts: u32,
}

impl From<UpsolveRecommendation> for UpsolveRecommendationJs {
    fn from(u: UpsolveRecommendation) -> Self {
        Self {
            problem_index: u32_sat(u.problem_index),
            problem_label: u.problem_label,
            solved_count: u32_sat(u.solved_count),
            solve_rate: u.solve_rate,
            virtual_attempts: u.virtual_attempts,
        }
    }
}

/// Complete recomputed standings snapshot.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardStandingsJs {
    pub contest_id: String,
    pub title: String,
    pub cutoff_seconds: f64,
    pub duration_seconds: f64,
    pub frozen_seconds: f64,
    pub is_frozen: bool,
    pub rule_set: BoardRuleSetJs,
    pub total_teams: u32,
    pub official_teams: u32,
    pub unofficial_teams: u32,
    pub organization_count: u32,
    pub rows: Vec<BoardRowJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub virtual_row: Option<BoardRowJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub virtual_next_medal: Option<VirtualMedalDeltaJs>,
    pub problem_stats: Vec<BoardProblemStatJs>,
    pub medal_lines: BoardMedalLinesJs,
    pub upsolve_recommendations: Vec<UpsolveRecommendationJs>,
}

impl From<BoardStandings> for BoardStandingsJs {
    fn from(s: BoardStandings) -> Self {
        Self {
            contest_id: s.contest_id,
            title: s.title,
            cutoff_seconds: s.cutoff_seconds as f64,
            duration_seconds: s.duration_seconds as f64,
            frozen_seconds: s.frozen_seconds as f64,
            is_frozen: s.is_frozen,
            rule_set: BoardRuleSetJs::from(s.rule_set),
            total_teams: u32_sat(s.total_teams),
            official_teams: u32_sat(s.official_teams),
            unofficial_teams: u32_sat(s.unofficial_teams),
            organization_count: u32_sat(s.organization_count),
            rows: s.rows.into_iter().map(BoardRowJs::from).collect(),
            virtual_row: s.virtual_row.map(BoardRowJs::from),
            virtual_next_medal: s.virtual_next_medal.map(VirtualMedalDeltaJs::from),
            problem_stats: s
                .problem_stats
                .into_iter()
                .map(BoardProblemStatJs::from)
                .collect(),
            medal_lines: BoardMedalLinesJs::from(s.medal_lines),
            upsolve_recommendations: s
                .upsolve_recommendations
                .into_iter()
                .map(UpsolveRecommendationJs::from)
                .collect(),
        }
    }
}

/// Result of `info_get_board_standings` and `info_compute_vp_standings`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BoardStandingsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub standings: Option<BoardStandingsJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BoardStandingsResultJs {
    pub fn ok(standings: BoardStandingsJs) -> Self {
        Self {
            ok: true,
            standings: Some(standings),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            standings: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Unified persisted local Virtual Participation (VP) session shared across Info Hub and Practice.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpSessionJs {
    pub id: String,
    pub contest_id: String,
    pub contest_title: String,
    pub team_name: String,
    pub started_at: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub ended_at: Option<f64>,
    pub elapsed_seconds: f64,
    pub apply_freeze: bool,
    pub rule_set: BoardRuleSetJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub final_rank: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub final_medal: Option<BoardMedalJs>,
    pub solved_count: u32,
    pub penalty_minutes: f64,
}

impl From<VpSession> for VpSessionJs {
    fn from(s: VpSession) -> Self {
        Self {
            id: s.id,
            contest_id: s.contest_id,
            contest_title: s.contest_title,
            team_name: s.team_name,
            started_at: s.started_at as f64,
            ended_at: s.ended_at.map(|v| v as f64),
            elapsed_seconds: s.elapsed_seconds as f64,
            apply_freeze: s.apply_freeze,
            rule_set: BoardRuleSetJs::from(s.rule_set),
            final_rank: s.final_rank.map(u32_sat),
            final_medal: s.final_medal.map(BoardMedalJs::from),
            solved_count: s.solved_count,
            penalty_minutes: s.penalty_minutes as f64,
        }
    }
}

/// Single submission recorded for a VP virtual team.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpRunJs {
    pub id: String,
    pub session_id: String,
    pub problem_index: u32,
    pub timestamp_seconds: f64,
    pub status: BoardRunStatusJs,
    pub source: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub external_run_id: Option<String>,
}

impl From<VpRun> for VpRunJs {
    fn from(r: VpRun) -> Self {
        Self {
            id: r.id,
            session_id: r.session_id,
            problem_index: u32_sat(r.problem_index),
            timestamp_seconds: r.timestamp_seconds as f64,
            status: BoardRunStatusJs::from(r.status),
            source: r.source,
            external_run_id: r.external_run_id,
        }
    }
}

/// Summary returned when finishing a VP session.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpFinishSummaryJs {
    pub session: VpSessionJs,
    pub standings: BoardStandingsJs,
    pub upsolve_recommendations: Vec<UpsolveRecommendationJs>,
}

impl From<VpFinishSummary> for VpFinishSummaryJs {
    fn from(s: VpFinishSummary) -> Self {
        Self {
            session: VpSessionJs::from(s.session),
            standings: BoardStandingsJs::from(s.standings),
            upsolve_recommendations: s
                .upsolve_recommendations
                .into_iter()
                .map(UpsolveRecommendationJs::from)
                .collect(),
        }
    }
}

/// Input DTO for `info_start_vp`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpStartInputJs {
    pub contest_id: String,
    pub team_name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub apply_freeze: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rule_set: Option<String>,
}

impl From<&VpStartInputJs> for VpStartInput {
    fn from(input: &VpStartInputJs) -> Self {
        Self {
            contest_id: input.contest_id.clone(),
            team_name: input.team_name.clone(),
            apply_freeze: input.apply_freeze.unwrap_or(true),
            rule_set: input.rule_set.clone(),
        }
    }
}

/// Patch DTO for `info_update_vp_settings`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpSettingsPatchJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub apply_freeze: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub rule_set: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub team_name: Option<String>,
}

impl From<&VpSettingsPatchJs> for VpSettingsPatch {
    fn from(p: &VpSettingsPatchJs) -> Self {
        Self {
            apply_freeze: p.apply_freeze,
            rule_set: p.rule_set.clone(),
            team_name: p.team_name.clone(),
        }
    }
}

/// Input DTO for `info_add_vp_run`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpAddRunInputJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_index: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_label: Option<String>,
    pub timestamp_seconds: f64,
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub external_run_id: Option<String>,
}

impl From<&VpAddRunInputJs> for VpAddRunInput {
    fn from(input: &VpAddRunInputJs) -> Self {
        Self {
            problem_index: input.problem_index.map(|v| v as usize),
            problem_label: input.problem_label.clone(),
            timestamp_seconds: input.timestamp_seconds.max(0.0).round() as u64,
            status: input.status.clone(),
            source: input.source.clone(),
            external_run_id: input.external_run_id.clone(),
        }
    }
}

/// Patch DTO for `info_update_vp_run`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpUpdateRunPatchJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub problem_index: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub timestamp_seconds: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub status: Option<String>,
}

impl From<&VpUpdateRunPatchJs> for VpUpdateRunPatch {
    fn from(p: &VpUpdateRunPatchJs) -> Self {
        Self {
            problem_index: p.problem_index.map(|v| v as usize),
            timestamp_seconds: p.timestamp_seconds.map(|v| v.max(0.0).round() as u64),
            status: p.status.clone(),
        }
    }
}

/// Result of single-session VP operations (`info_start_vp`, `info_get_vp_session`,
/// `info_update_vp_elapsed`, `info_update_vp_settings`).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpSessionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub session: Option<VpSessionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl VpSessionResultJs {
    pub fn ok(session: VpSessionJs) -> Self {
        Self {
            ok: true,
            session: Some(session),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            session: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_list_vp_sessions`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpSessionsResultJs {
    pub ok: bool,
    pub sessions: Vec<VpSessionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl VpSessionsResultJs {
    pub fn ok(sessions: Vec<VpSessionJs>) -> Self {
        Self {
            ok: true,
            sessions,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            sessions: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_list_vp_runs`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpRunsResultJs {
    pub ok: bool,
    pub runs: Vec<VpRunJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl VpRunsResultJs {
    pub fn ok(runs: Vec<VpRunJs>) -> Self {
        Self {
            ok: true,
            runs,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            runs: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_add_vp_run` and `info_update_vp_run`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpRunResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub run: Option<VpRunJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl VpRunResultJs {
    pub fn ok(run: VpRunJs) -> Self {
        Self {
            ok: true,
            run: Some(run),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            run: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_finish_vp` / `info_finish_vp_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct VpFinishSummaryResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub summary: Option<VpFinishSummaryJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl VpFinishSummaryResultJs {
    pub fn ok(summary: VpFinishSummaryJs) -> Self {
        Self {
            ok: true,
            summary: Some(summary),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            summary: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- Phase 9C: Offline Algorithm Wiki & Knowledge Packs --------------------------------

/// Creative Commons TASL 4-element attribution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TaslAttributionJs {
    pub title: String,
    pub author: String,
    pub source: String,
    pub license_url: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub sata_notice: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub extra_credits: Vec<String>,
}

impl From<TaslAttribution> for TaslAttributionJs {
    fn from(a: TaslAttribution) -> Self {
        Self {
            title: a.title,
            author: a.author,
            source: a.source,
            license_url: a.license_url,
            sata_notice: a.sata_notice,
            extra_credits: a.extra_credits,
        }
    }
}

/// Mounted / installed wiki pack record.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiPackJs {
    pub pack_id: String,
    pub name: String,
    pub kind: WikiPackKindJs,
    pub layout_flavor: WikiLayoutFlavorJs,
    pub root_path: String,
    pub docs_dir: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub snippets_base_paths: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub plugin_id: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub version: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub upstream_repo: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub license: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub attribution: Option<TaslAttributionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub copyright: Option<String>,
    pub doc_count: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub last_synced_at: Option<f64>,
    pub created_at: f64,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub root_missing: bool,
}

impl From<WikiPack> for WikiPackJs {
    fn from(p: WikiPack) -> Self {
        Self {
            pack_id: p.pack_id,
            name: p.name,
            kind: WikiPackKindJs::from(p.kind),
            layout_flavor: WikiLayoutFlavorJs::from(p.layout_flavor),
            root_path: p.root_path,
            docs_dir: p.docs_dir,
            snippets_base_paths: p.snippets_base_paths,
            plugin_id: p.plugin_id,
            version: p.version,
            upstream_repo: p.upstream_repo,
            license: p.license,
            attribution: p.attribution.map(TaslAttributionJs::from),
            copyright: p.copyright,
            doc_count: u32_sat(p.doc_count),
            last_synced_at: p.last_synced_at.map(|v| v as f64),
            created_at: p.created_at as f64,
            root_missing: p.root_missing,
        }
    }
}

/// Tree node for left-pane wiki navigation (recursive).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WikiNavNodeJs {
    pub title: String,
    pub rel_path: Option<String>,
    pub doc_uid: Option<String>,
    pub children: Vec<WikiNavNodeJs>,
}

impl From<WikiNavNode> for WikiNavNodeJs {
    fn from(n: WikiNavNode) -> Self {
        Self {
            title: n.title,
            rel_path: n.rel_path,
            doc_uid: n.doc_uid,
            children: n.children.into_iter().map(WikiNavNodeJs::from).collect(),
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for WikiNavNodeJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("WikiNavNodeJs", |_| {
            "export interface WikiNavNodeJs {\n  \
               title: string;\n  \
               relPath?: string;\n  \
               docUid?: string;\n  \
               children?: WikiNavNodeJs[];\n\
             }"
            .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("a WikiNavNodeJs object"));
        }
        let title_field = value.field("title")?;
        let title =
            String::from_js(title_field.get()).map_err(|e| PropError(format!("`title`: {e}")))?;
        let rel_path = read_opt_field(value, "relPath")?;
        let doc_uid = read_opt_field(value, "docUid")?;
        let children: Option<Vec<WikiNavNodeJs>> = read_opt_field(value, "children")?;
        Ok(Self {
            title,
            rel_path,
            doc_uid,
            children: children.unwrap_or_default(),
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        host.set_field(obj, "title", self.title.to_js(host)?.into_raw())?;
        write_opt_field(host, obj, "relPath", &self.rel_path)?;
        write_opt_field(host, obj, "docUid", &self.doc_uid)?;
        if !self.children.is_empty() {
            host.set_field(obj, "children", self.children.to_js(host)?.into_raw())?;
        }
        Ok(owned)
    }
}

/// Extracted code block inside a wiki document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiCodeBlockJs {
    pub id: String,
    pub language: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub label: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_file: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub section_id: Option<String>,
    pub code: String,
}

impl From<WikiCodeBlock> for WikiCodeBlockJs {
    fn from(b: WikiCodeBlock) -> Self {
        Self {
            id: b.id,
            language: b.language,
            label: b.label,
            source_file: b.source_file,
            section_id: b.section_id,
            code: b.code,
        }
    }
}

/// Non-fatal math conversion diagnostic.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiMathDiagnosticJs {
    pub latex: String,
    pub display: bool,
    pub error: String,
}

impl From<WikiMathDiagnostic> for WikiMathDiagnosticJs {
    fn from(d: WikiMathDiagnostic) -> Self {
        Self {
            latex: d.latex,
            display: d.display,
            error: d.error,
        }
    }
}

/// Converted math formula entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiMathFormulaJs {
    pub index: u32,
    pub latex: String,
    pub display: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub typst: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

impl From<WikiMathFormula> for WikiMathFormulaJs {
    fn from(f: WikiMathFormula) -> Self {
        Self {
            index: u32_sat(f.index),
            latex: f.latex,
            display: f.display,
            typst: f.typst,
            error: f.error,
        }
    }
}

/// Lightweight metadata for a document section.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSectionMetaJs {
    pub section_id: String,
    pub heading: String,
    pub level: u32,
    pub heading_path: String,
    pub anchor: String,
    pub est_tokens: u32,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub code_languages: Vec<String>,
}

impl From<WikiSectionMeta> for WikiSectionMetaJs {
    fn from(s: WikiSectionMeta) -> Self {
        Self {
            section_id: s.section_id,
            heading: s.heading,
            level: u32::from(s.level),
            heading_path: s.heading_path,
            anchor: s.anchor,
            est_tokens: u32_sat(s.est_tokens),
            code_languages: s.code_languages,
        }
    }
}

/// N:M bidirectional link between a skill tree node and a wiki doc (optionally enriched
/// with workspace proficiency when queried for a doc).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SkillWikiLinkJs {
    pub skill_node_id: String,
    pub pack_id: String,
    pub target_doc_uid: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub fallback_path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub anchor_hint: Option<String>,
    pub link_kind: String,
    pub origin: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub proficiency: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub level: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub skill_name: Option<LocalizedTextJs>,
}

impl From<SkillWikiLink> for SkillWikiLinkJs {
    fn from(l: SkillWikiLink) -> Self {
        Self {
            skill_node_id: l.skill_node_id,
            pack_id: l.pack_id,
            target_doc_uid: l.target_doc_uid,
            fallback_path: l.fallback_path,
            anchor_hint: l.anchor_hint,
            link_kind: l.link_kind,
            origin: l.origin,
            proficiency: None,
            level: None,
            skill_name: None,
        }
    }
}

/// Document outline & metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiDocTocJs {
    pub doc_uid: String,
    pub pack_id: String,
    pub rel_path: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub prerequisites: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub license: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub attribution: Option<TaslAttributionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub upstream_url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub skill_links: Vec<SkillWikiLinkJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub sections: Vec<WikiSectionMetaJs>,
}

impl From<WikiDocToc> for WikiDocTocJs {
    fn from(t: WikiDocToc) -> Self {
        Self {
            doc_uid: t.doc_uid,
            pack_id: t.pack_id,
            rel_path: t.rel_path,
            title: t.title,
            tags: t.tags,
            prerequisites: t.prerequisites,
            license: t.license,
            attribution: t.attribution.map(TaslAttributionJs::from),
            upstream_url: t.upstream_url,
            skill_links: t
                .skill_links
                .into_iter()
                .map(SkillWikiLinkJs::from)
                .collect(),
            sections: t
                .sections
                .into_iter()
                .map(WikiSectionMetaJs::from)
                .collect(),
        }
    }
}

/// One H2/H3 section of a rendered wiki document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiRenderSectionJs {
    pub anchor: String,
    pub level: u32,
    pub heading: String,
    pub blocks: Vec<RenderBlockJs>,
}

impl From<WikiRenderSection> for WikiRenderSectionJs {
    fn from(s: WikiRenderSection) -> Self {
        Self {
            anchor: s.anchor,
            level: u32::from(s.level),
            heading: s.heading,
            blocks: s.blocks.into_iter().map(RenderBlockJs::from).collect(),
        }
    }
}

/// Rendered wiki document block tree for the desktop reader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiRenderDocJs {
    pub sections: Vec<WikiRenderSectionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub footnotes: Option<Vec<RenderFootnoteJs>>,
}

impl From<WikiRenderDoc> for WikiRenderDocJs {
    fn from(d: WikiRenderDoc) -> Self {
        let footnotes = if d.footnotes.is_empty() {
            None
        } else {
            Some(
                d.footnotes
                    .into_iter()
                    .map(RenderFootnoteJs::from)
                    .collect(),
            )
        };
        Self {
            sections: d
                .sections
                .into_iter()
                .map(WikiRenderSectionJs::from)
                .collect(),
            footnotes,
        }
    }
}

/// Full rendered wiki document returned by `info_wiki_get_doc`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiDocJs {
    pub doc_uid: String,
    pub pack_id: String,
    pub rel_path: String,
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub prerequisites: Vec<String>,
    pub body_md: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub sections: Vec<WikiSectionMetaJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub code_blocks: Vec<WikiCodeBlockJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub math_formulas: Vec<WikiMathFormulaJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub math_diagnostics: Vec<WikiMathDiagnosticJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub license: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub attribution: Option<TaslAttributionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub upstream_url: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub skill_links: Vec<SkillWikiLinkJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub render: Option<WikiRenderDocJs>,
}

impl From<WikiDoc> for WikiDocJs {
    fn from(d: WikiDoc) -> Self {
        Self {
            doc_uid: d.doc_uid,
            pack_id: d.pack_id,
            rel_path: d.rel_path,
            title: d.title,
            tags: d.tags,
            prerequisites: d.prerequisites,
            body_md: d.body_md,
            sections: d
                .sections
                .into_iter()
                .map(WikiSectionMetaJs::from)
                .collect(),
            code_blocks: d
                .code_blocks
                .into_iter()
                .map(WikiCodeBlockJs::from)
                .collect(),
            math_formulas: d
                .math_formulas
                .into_iter()
                .map(WikiMathFormulaJs::from)
                .collect(),
            math_diagnostics: d
                .math_diagnostics
                .into_iter()
                .map(WikiMathDiagnosticJs::from)
                .collect(),
            license: d.license,
            attribution: d.attribution.map(TaslAttributionJs::from),
            upstream_url: d.upstream_url,
            skill_links: d
                .skill_links
                .into_iter()
                .map(SkillWikiLinkJs::from)
                .collect(),
            render: Some(WikiRenderDocJs::from(d.render)),
        }
    }
}

/// Lightweight search result hit returned by `info_wiki_search`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSearchHitJs {
    pub doc_uid: String,
    pub pack_id: String,
    pub pack_name: String,
    pub rel_path: String,
    pub title: String,
    pub heading_path: String,
    pub section_id: String,
    pub excerpt: String,
    pub est_tokens: u32,
    pub score: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub match_kind: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub more_matches: u32,
}

impl From<WikiSearchHit> for WikiSearchHitJs {
    fn from(h: WikiSearchHit) -> Self {
        let match_kind = if h.match_kind.is_empty() {
            None
        } else {
            Some(h.match_kind)
        };
        Self {
            doc_uid: h.doc_uid,
            pack_id: h.pack_id,
            pack_name: h.pack_name,
            rel_path: h.rel_path,
            title: h.title,
            heading_path: h.heading_path,
            section_id: h.section_id,
            excerpt: h.excerpt,
            est_tokens: u32_sat(h.est_tokens),
            score: h.score,
            match_kind,
            more_matches: u32_sat(h.more_matches),
        }
    }
}

/// Workspace snippet matched to a skill node inside `WikiSkillResolutionJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSkillSnippetJs {
    pub slug: String,
    pub title: String,
    pub path: String,
    pub verified: bool,
}

/// Result payload of `info_wiki_resolve_skill`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSkillResolutionJs {
    pub skill_node_id: String,
    pub docs: Vec<WikiDocTocJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub proficiency: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub level: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub skill_name: Option<LocalizedTextJs>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub snippets: Vec<WikiSkillSnippetJs>,
}

/// Summary report returned after incremental wiki sync.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSyncReportJs {
    pub pack_id: String,
    pub files_scanned: u32,
    pub files_skipped_stat: u32,
    pub files_skipped_hash: u32,
    pub files_parsed: u32,
    pub files_invalidated_by_snippet: u32,
    pub docs_removed_or_orphaned: u32,
    pub docs_migrated_uid: u32,
    pub chunks_indexed: u32,
    pub redirects_loaded: u32,
    pub math_fallbacks: u32,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub warnings: Vec<String>,
    pub elapsed_ms: f64,
}

impl From<WikiSyncReport> for WikiSyncReportJs {
    fn from(r: WikiSyncReport) -> Self {
        Self {
            pack_id: r.pack_id,
            files_scanned: u32_sat(r.files_scanned),
            files_skipped_stat: u32_sat(r.files_skipped_stat),
            files_skipped_hash: u32_sat(r.files_skipped_hash),
            files_parsed: u32_sat(r.files_parsed),
            files_invalidated_by_snippet: u32_sat(r.files_invalidated_by_snippet),
            docs_removed_or_orphaned: u32_sat(r.docs_removed_or_orphaned),
            docs_migrated_uid: u32_sat(r.docs_migrated_uid),
            chunks_indexed: u32_sat(r.chunks_indexed),
            redirects_loaded: u32_sat(r.redirects_loaded),
            math_fallbacks: u32_sat(r.math_fallbacks),
            warnings: r.warnings,
            elapsed_ms: r.elapsed_ms as f64,
        }
    }
}

/// Local image/asset payload returned by `info_wiki_read_asset`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiAssetPayloadJs {
    pub pack_id: String,
    pub rel_path: String,
    pub mime_type: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data_uri: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub base64: Option<String>,
}

/// Live wiki sync progress polled by the progress toast (`info_wiki_progress`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiProgressJs {
    pub active: bool,
    pub done: u32,
    pub total: u32,
}

/// Result of `info_wiki_list_packs`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiPacksResultJs {
    pub ok: bool,
    pub packs: Vec<WikiPackJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiPacksResultJs {
    pub fn ok(packs: Vec<WikiPackJs>) -> Self {
        Self {
            ok: true,
            packs,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            packs: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of mount / relocate / import wiki pack operations and dialogs.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiPackActionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub cancelled: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub pack: Option<WikiPackJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<WikiSyncReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiPackActionResultJs {
    pub fn ok(pack: WikiPackJs, report: WikiSyncReportJs) -> Self {
        Self {
            ok: true,
            cancelled: false,
            pack: Some(pack),
            report: Some(report),
            error: None,
            code: None,
        }
    }

    pub fn cancelled() -> Self {
        Self {
            ok: false,
            cancelled: true,
            pack: None,
            report: None,
            error: None,
            code: Some("cancelled".to_owned()),
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            cancelled: false,
            pack: None,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_sync` / `info_wiki_sync_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSyncResultJs {
    pub ok: bool,
    pub reports: Vec<WikiSyncReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiSyncResultJs {
    pub fn ok(reports: Vec<WikiSyncReportJs>) -> Self {
        Self {
            ok: true,
            reports,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            reports: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_get_nav`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiNavResultJs {
    pub ok: bool,
    pub nodes: Vec<WikiNavNodeJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiNavResultJs {
    pub fn ok(nodes: Vec<WikiNavNodeJs>) -> Self {
        Self {
            ok: true,
            nodes,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            nodes: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_get_doc`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiDocResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub doc: Option<WikiDocJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiDocResultJs {
    pub fn ok(doc: WikiDocJs) -> Self {
        Self {
            ok: true,
            doc: Some(doc),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            doc: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_resolve_path`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiResolvePathResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub doc_uid: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiResolvePathResultJs {
    pub fn ok(doc_uid: Option<String>) -> Self {
        Self {
            ok: true,
            doc_uid,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            doc_uid: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_read_asset`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiAssetResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub asset: Option<WikiAssetPayloadJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiAssetResultJs {
    pub fn ok(asset: WikiAssetPayloadJs) -> Self {
        Self {
            ok: true,
            asset: Some(asset),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            asset: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_search`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSearchResultJs {
    pub ok: bool,
    pub hits: Vec<WikiSearchHitJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiSearchResultJs {
    pub fn ok(hits: Vec<WikiSearchHitJs>) -> Self {
        Self {
            ok: true,
            hits,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            hits: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_resolve_skill`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSkillResolutionResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub resolution: Option<WikiSkillResolutionJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiSkillResolutionResultJs {
    pub fn ok(resolution: WikiSkillResolutionJs) -> Self {
        Self {
            ok: true,
            resolution: Some(resolution),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            resolution: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_get_skill_links_for_doc`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSkillLinksResultJs {
    pub ok: bool,
    pub links: Vec<SkillWikiLinkJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiSkillLinksResultJs {
    pub fn ok(links: Vec<SkillWikiLinkJs>) -> Self {
        Self {
            ok: true,
            links,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            links: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_link_skill`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiSkillLinkResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub link: Option<SkillWikiLinkJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiSkillLinkResultJs {
    pub fn ok(link: SkillWikiLinkJs) -> Self {
        Self {
            ok: true,
            link: Some(link),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            link: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `info_wiki_unlink_skill`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct WikiUnlinkSkillResultJs {
    pub ok: bool,
    pub deleted: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl WikiUnlinkSkillResultJs {
    pub fn ok(deleted: bool) -> Self {
        Self {
            ok: true,
            deleted,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            deleted: false,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}
