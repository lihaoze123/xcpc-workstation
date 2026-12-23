use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::credentials::{CredentialStore, SystemKeyringStore};
use crate::error::{PluginError, Result};
use crate::http::{HttpClient, UreqHttpClient};
use crate::kv::KvStore;
use crate::manager::PluginManager;
use crate::manifest::{BoardSourceDecl, PluginCapability, PluginManifest};
use crate::runtime::{HostContext, PluginRuntime, SandboxLimits};

/// Maximum total byte size of all declarative `[[nav_packs]]` files in a single plugin (2 MiB).
pub const MAX_NAV_PACKS_TOTAL_BYTES: usize = 2 * 1024 * 1024;
/// Maximum byte size of a single `[[declarative_feeds]]` descriptor file (256 KiB).
pub const MAX_DECLARATIVE_FEED_BYTES: usize = 256 * 1024;
/// Maximum number of categories allowed in a single nav pack.
pub const MAX_NAV_PACK_CATEGORIES: usize = 64;
/// Maximum number of entries allowed in a single nav pack.
pub const MAX_NAV_PACK_ENTRIES: usize = 1000;
/// Maximum character length of a navigation entry's `copy_value`.
pub const MAX_NAV_COPY_VALUE_CHARS: usize = 256;
/// Maximum character length of a navigation entry's `detail` (per locale).
pub const MAX_NAV_DETAIL_CHARS: usize = 4096;

// ---- Static Declarative Nav Pack DTOs (§5.1 B) ----

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavColumnLabels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<xcpc_domain::LocalizedText>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavPackCategory {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    #[serde(default)]
    pub order: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_labels: Option<NavColumnLabels>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavPackEntry {
    pub id: String,
    pub category: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub description: xcpc_domain::LocalizedText,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_label: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<xcpc_domain::LocalizedText>,
    /// Optional icon: `https://` image URL, or (nav packs only) a path relative to the plugin root
    /// (`.png` / `.svg` / `.ico` / `.jpg` / `.webp` / `.gif`, at most 256 KiB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavPackDocument {
    pub schema_version: u32,
    #[serde(default)]
    pub name: xcpc_domain::LocalizedText,
    #[serde(default)]
    pub categories: Vec<NavPackCategory>,
    #[serde(default)]
    pub entries: Vec<NavPackEntry>,
}

// ---- Static Tier-2 Declarative Feed Descriptor DTOs (§5.1 C) ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeclarativeFeedMode {
    Html,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeFeedExtract {
    pub item_selector: String,
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeFeedDescriptor {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub name: xcpc_domain::LocalizedText,
    pub url: String,
    pub mode: DeclarativeFeedMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u64>,
    pub extract: DeclarativeFeedExtract,
}

// ---- Loaded Info Pack Results ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedNavPack {
    pub plugin_id: String,
    pub pack_id: String,
    pub name: xcpc_domain::LocalizedText,
    pub document: NavPackDocument,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedDeclarativeFeed {
    pub plugin_id: String,
    pub feed_id: String,
    pub name: xcpc_domain::LocalizedText,
    pub descriptor: DeclarativeFeedDescriptor,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedSingleInfoPack {
    pub nav_packs: Vec<LoadedNavPack>,
    pub declarative_feeds: Vec<LoadedDeclarativeFeed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPackLoadError {
    pub plugin_id: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedInfoPacks {
    pub nav_packs: Vec<LoadedNavPack>,
    pub declarative_feeds: Vec<LoadedDeclarativeFeed>,
    pub errors: Vec<InfoPackLoadError>,
}

// ---- QuickJS Dynamic Info Source DTOs (§5.2) ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoFeedItemInput {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Unix timestamp in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// `"markdown"`, `"html"`, or `"text"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_format: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoFeedFetchContext {
    #[serde(rename = "feedId")]
    pub feed_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoFeedFetchResult {
    #[serde(default)]
    pub items: Vec<InfoFeedItemInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoNavCategoryInput {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    #[serde(default)]
    pub order: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_labels: Option<NavColumnLabels>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoNavEntryInput {
    pub id: String,
    pub category: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub description: xcpc_domain::LocalizedText,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_label: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<xcpc_domain::LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<xcpc_domain::LocalizedText>,
    /// Optional icon: `https://` image URL, or (nav packs only) a path relative to the plugin root
    /// (`.png` / `.svg` / `.ico` / `.jpg` / `.webp` / `.gif`, at most 256 KiB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoNavFetchResult {
    #[serde(default)]
    pub categories: Vec<InfoNavCategoryInput>,
    #[serde(default)]
    pub entries: Vec<InfoNavEntryInput>,
}

// ---- QuickJS Board Source DTOs (Phase 9B, §3.1 & §3.3) ----

fn default_board_duration_seconds() -> u64 {
    18_000
}

fn default_board_frozen_seconds() -> u64 {
    3_600
}

fn default_board_penalty_minutes() -> u32 {
    20
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBoardIndexContext {
    #[serde(rename = "boardSourceId")]
    pub board_source_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBoardContestContext {
    #[serde(rename = "boardSourceId")]
    pub board_source_id: String,
    #[serde(rename = "contestId")]
    pub contest_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBoardIndexEntry {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// Browse path, at most two levels (type, then season / province / school), e.g.
    /// `["ICPC", "ICPC 2026 (51st)"]`. Absent: the host files it under 「其他 › 开赛年份」.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<String>,
    /// Short name inside its group (e.g. 「西安站」); absent: the full title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_title: Option<String>,
    /// Unix timestamp in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_time: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_count: Option<usize>,
    /// Optional open-protocol hint (`"srk"`, `"xcpcio"`, `"clics"`, or `"plugin"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// Optional direct HTTPS data URL (e.g. `.srk.json` or XCPCIO contest base URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    /// Optional human-readable standings web page URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBoardIndexResult {
    #[serde(default)]
    pub contests: Vec<PluginBoardIndexEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginBoardMedals {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silver: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bronze: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silver_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bronze_ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBoardGroup {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginBoardContestMeta {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// Unix timestamp in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_time: Option<i64>,
    #[serde(default = "default_board_duration_seconds")]
    pub duration_seconds: u64,
    #[serde(default = "default_board_frozen_seconds")]
    pub frozen_seconds: u64,
    #[serde(default)]
    pub problem_count: usize,
    #[serde(default)]
    pub problem_labels: Vec<String>,
    #[serde(default = "default_board_penalty_minutes")]
    pub penalty_minutes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medals: Option<PluginBoardMedals>,
    #[serde(default)]
    pub groups: Vec<PluginBoardGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBoardTeam {
    pub team_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBoardRun {
    pub run_id: String,
    pub team_id: String,
    pub problem_index: usize,
    /// Seconds elapsed since contest start.
    pub timestamp_seconds: u64,
    /// `AC | WA | TLE | MLE | RE | CE | PENDING | REJECTED`.
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginBoardContestData {
    pub meta: PluginBoardContestMeta,
    #[serde(default)]
    pub teams: Vec<PluginBoardTeam>,
    #[serde(default)]
    pub runs: Vec<PluginBoardRun>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredBoardSource {
    pub plugin_id: String,
    pub plugin_name: String,
    pub source: BoardSourceDecl,
}

// ---- Validation Helpers ----

fn validate_http_or_https_url(raw: &str, context: &str) -> Result<()> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed).map_err(|e| {
        PluginError::InvalidPackage(format!("{context} invalid URL '{trimmed}': {e}"))
    })?;
    match parsed.scheme() {
        "http" | "https" => Ok(()),
        other => Err(PluginError::InvalidPackage(format!(
            "{context} URL '{trimmed}' has unsupported scheme '{other}' (only http:// and https:// are allowed)"
        ))),
    }
}

fn validate_https_or_loopback_url(raw: &str, context: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PluginError::InvalidPackage(format!(
            "{context} URL cannot be empty"
        )));
    }
    let parsed = url::Url::parse(trimmed).map_err(|e| {
        PluginError::InvalidPackage(format!("{context} invalid URL '{trimmed}': {e}"))
    })?;
    match parsed.scheme() {
        "https" => Ok(()),
        "http" => {
            let is_loopback = match parsed.host() {
                Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
                Some(url::Host::Ipv4(ip)) => ip == std::net::Ipv4Addr::LOCALHOST,
                Some(url::Host::Ipv6(ip)) => ip == std::net::Ipv6Addr::LOCALHOST,
                None => false,
            };
            if is_loopback {
                Ok(())
            } else {
                Err(PluginError::HttpNotAllowed(trimmed.to_string()))
            }
        }
        other => Err(PluginError::InvalidPackage(format!(
            "{context} URL '{trimmed}' has unsupported scheme '{other}' (expected https://)"
        ))),
    }
}

fn validate_nav_layout(layout: Option<&str>, context: &str) -> Result<()> {
    if let Some(raw) = layout
        && raw != "grid"
        && raw != "table"
    {
        return Err(PluginError::InvalidPackage(format!(
            "{context} layout '{raw}' must be 'grid' or 'table'"
        )));
    }
    Ok(())
}

fn validate_localized_max_chars(
    text: &xcpc_domain::LocalizedText,
    max_chars: usize,
    context: &str,
) -> Result<()> {
    match text {
        xcpc_domain::LocalizedText::Plain(s) => {
            if s.chars().count() > max_chars {
                return Err(PluginError::InvalidPackage(format!(
                    "{context} exceeds {max_chars} characters"
                )));
            }
        }
        xcpc_domain::LocalizedText::Map(map) => {
            for (locale, s) in map {
                if s.chars().count() > max_chars {
                    return Err(PluginError::InvalidPackage(format!(
                        "{context} ({locale}) exceeds {max_chars} characters"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_nav_entry_fields(
    url: Option<&str>,
    copy_value: Option<&str>,
    detail: Option<&xcpc_domain::LocalizedText>,
    context: &str,
) -> Result<()> {
    let url_trimmed = url.map(str::trim).filter(|s| !s.is_empty());
    let copy_trimmed = copy_value.map(str::trim).filter(|s| !s.is_empty());

    if url_trimmed.is_none() && copy_trimmed.is_none() {
        return Err(PluginError::InvalidPackage(format!(
            "{context} must provide at least one non-empty 'url' or 'copy_value'"
        )));
    }
    if let Some(u) = url_trimmed {
        validate_http_or_https_url(u, context)?;
    }
    if let Some(copy) = copy_value
        && copy.chars().count() > MAX_NAV_COPY_VALUE_CHARS
    {
        return Err(PluginError::InvalidPackage(format!(
            "{context} copy_value exceeds {MAX_NAV_COPY_VALUE_CHARS} characters"
        )));
    }
    if let Some(detail_text) = detail {
        validate_localized_max_chars(
            detail_text,
            MAX_NAV_DETAIL_CHARS,
            &format!("{context} detail"),
        )?;
    }
    Ok(())
}

/// Validates a parsed [`NavPackDocument`] against schema version, count, uniqueness, layout, and URL/copy rules.
pub fn validate_nav_pack_document(doc: &NavPackDocument) -> Result<()> {
    if doc.schema_version != 1 {
        return Err(PluginError::InvalidPackage(format!(
            "nav_pack schema_version must be 1, got {}",
            doc.schema_version
        )));
    }
    if doc.categories.len() > MAX_NAV_PACK_CATEGORIES {
        return Err(PluginError::InvalidPackage(format!(
            "nav_pack has {} categories, exceeding limit of {MAX_NAV_PACK_CATEGORIES}",
            doc.categories.len()
        )));
    }
    if doc.entries.len() > MAX_NAV_PACK_ENTRIES {
        return Err(PluginError::InvalidPackage(format!(
            "nav_pack has {} entries, exceeding limit of {MAX_NAV_PACK_ENTRIES}",
            doc.entries.len()
        )));
    }

    let mut seen_categories = HashSet::new();
    for (idx, cat) in doc.categories.iter().enumerate() {
        let id = cat.id.trim();
        if id.is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "nav_pack categories[{idx}].id cannot be empty"
            )));
        }
        if !seen_categories.insert(id) {
            return Err(PluginError::InvalidPackage(format!(
                "nav_pack has duplicate category id '{id}'"
            )));
        }
        if cat.name.resolve("en").trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "nav_pack category '{id}' name cannot be empty"
            )));
        }
        validate_nav_layout(cat.layout.as_deref(), &format!("nav_pack category '{id}'"))?;
    }

    let mut seen_entries = HashSet::new();
    for (idx, entry) in doc.entries.iter().enumerate() {
        let id = entry.id.trim();
        if id.is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "nav_pack entries[{idx}].id cannot be empty"
            )));
        }
        if !seen_entries.insert(id) {
            return Err(PluginError::InvalidPackage(format!(
                "nav_pack has duplicate entry id '{id}'"
            )));
        }
        if entry.category.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "nav_pack entry '{id}' category cannot be empty"
            )));
        }
        if entry.title.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "nav_pack entry '{id}' title cannot be empty"
            )));
        }
        validate_nav_entry_fields(
            entry.url.as_deref(),
            entry.copy_value.as_deref(),
            entry.detail.as_ref(),
            &format!("nav_pack entry '{id}'"),
        )?;
    }

    Ok(())
}

/// Validates a dynamic [`InfoNavFetchResult`] returned by QuickJS `fetchInfoNav()`.
pub fn validate_info_nav_result(result: &InfoNavFetchResult) -> Result<()> {
    if result.categories.len() > MAX_NAV_PACK_CATEGORIES {
        return Err(PluginError::InvalidPackage(format!(
            "fetchInfoNav returned {} categories, exceeding limit of {MAX_NAV_PACK_CATEGORIES}",
            result.categories.len()
        )));
    }
    if result.entries.len() > MAX_NAV_PACK_ENTRIES {
        return Err(PluginError::InvalidPackage(format!(
            "fetchInfoNav returned {} entries, exceeding limit of {MAX_NAV_PACK_ENTRIES}",
            result.entries.len()
        )));
    }

    let mut seen_categories = HashSet::new();
    for (idx, cat) in result.categories.iter().enumerate() {
        let id = cat.id.trim();
        if id.is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchInfoNav categories[{idx}].id cannot be empty"
            )));
        }
        if !seen_categories.insert(id) {
            return Err(PluginError::InvalidPackage(format!(
                "fetchInfoNav has duplicate category id '{id}'"
            )));
        }
        validate_nav_layout(
            cat.layout.as_deref(),
            &format!("fetchInfoNav category '{id}'"),
        )?;
    }

    let mut seen_entries = HashSet::new();
    for (idx, entry) in result.entries.iter().enumerate() {
        let id = entry.id.trim();
        if id.is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchInfoNav entries[{idx}].id cannot be empty"
            )));
        }
        if !seen_entries.insert(id) {
            return Err(PluginError::InvalidPackage(format!(
                "fetchInfoNav has duplicate entry id '{id}'"
            )));
        }
        if entry.category.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchInfoNav entry '{id}' category cannot be empty"
            )));
        }
        if entry.title.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchInfoNav entry '{id}' title cannot be empty"
            )));
        }
        validate_nav_entry_fields(
            entry.url.as_deref(),
            entry.copy_value.as_deref(),
            entry.detail.as_ref(),
            &format!("fetchInfoNav entry '{id}'"),
        )?;
    }

    Ok(())
}

/// At most two non-empty levels in `group`; `short_title` (when present) non-empty.
fn validate_board_group(group: &[String], short_title: Option<&str>, id: &str) -> Result<()> {
    if group.len() > 2 {
        return Err(PluginError::InvalidPackage(format!(
            "fetchBoardIndex contest '{id}' group has {} levels (at most 2)",
            group.len()
        )));
    }
    if group.iter().any(|g| g.trim().is_empty()) {
        return Err(PluginError::InvalidPackage(format!(
            "fetchBoardIndex contest '{id}' group levels cannot be empty"
        )));
    }
    if short_title.is_some_and(|t| t.trim().is_empty()) {
        return Err(PluginError::InvalidPackage(format!(
            "fetchBoardIndex contest '{id}' short_title cannot be empty"
        )));
    }
    Ok(())
}

/// Validates a [`PluginBoardIndexResult`] returned by QuickJS `fetchBoardIndex(ctx)`.
pub fn validate_board_index_result(result: &PluginBoardIndexResult) -> Result<()> {
    let mut seen_ids = HashSet::new();
    for (idx, entry) in result.contests.iter().enumerate() {
        let id = entry.id.trim();
        if id.is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardIndex contests[{idx}].id cannot be empty"
            )));
        }
        if !seen_ids.insert(id) {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardIndex has duplicate contest id '{id}'"
            )));
        }
        if entry.title.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardIndex contest '{id}' title cannot be empty"
            )));
        }
        if let Some(ref proto) = entry.protocol
            && !matches!(proto.as_str(), "srk" | "xcpcio" | "clics" | "plugin")
        {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardIndex contest '{id}' has unsupported protocol '{proto}' (expected 'srk', 'xcpcio', 'clics', or 'plugin')"
            )));
        }
        if let Some(ref data_url) = entry.data_url {
            validate_https_or_loopback_url(
                data_url,
                &format!("fetchBoardIndex contest '{id}' data_url"),
            )?;
        }
        if let Some(ref url) = entry.url {
            validate_http_or_https_url(url, &format!("fetchBoardIndex contest '{id}' url"))?;
        }
        validate_board_group(&entry.group, entry.short_title.as_deref(), id)?;
    }
    Ok(())
}

/// Validates a [`PluginBoardContestData`] returned by QuickJS `fetchBoardContest(ctx)`.
pub fn validate_board_contest_data(data: &PluginBoardContestData) -> Result<()> {
    if data.meta.id.trim().is_empty() {
        return Err(PluginError::InvalidPackage(
            "fetchBoardContest meta.id cannot be empty".into(),
        ));
    }
    if data.meta.title.trim().is_empty() {
        return Err(PluginError::InvalidPackage(
            "fetchBoardContest meta.title cannot be empty".into(),
        ));
    }
    if let Some(ref url) = data.meta.url {
        validate_http_or_https_url(url, "fetchBoardContest meta.url")?;
    }
    for (idx, team) in data.teams.iter().enumerate() {
        if team.team_id.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardContest teams[{idx}].team_id cannot be empty"
            )));
        }
        if team.name.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardContest team '{}' name cannot be empty",
                team.team_id
            )));
        }
    }
    for (idx, run) in data.runs.iter().enumerate() {
        if run.run_id.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardContest runs[{idx}].run_id cannot be empty"
            )));
        }
        if run.team_id.trim().is_empty() {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardContest run '{}' team_id cannot be empty",
                run.run_id
            )));
        }
        if !matches!(
            run.status.as_str(),
            "AC" | "WA" | "TLE" | "MLE" | "RE" | "CE" | "PENDING" | "REJECTED"
        ) {
            return Err(PluginError::InvalidPackage(format!(
                "fetchBoardContest run '{}' has unsupported status '{}' (expected AC|WA|TLE|MLE|RE|CE|PENDING|REJECTED)",
                run.run_id, run.status
            )));
        }
    }
    Ok(())
}

/// Validates a parsed [`DeclarativeFeedDescriptor`] against schema version, URL, and extractor rules.
pub fn validate_declarative_feed_descriptor(desc: &DeclarativeFeedDescriptor) -> Result<()> {
    if desc.schema_version != 1 {
        return Err(PluginError::InvalidPackage(format!(
            "declarative_feed schema_version must be 1, got {}",
            desc.schema_version
        )));
    }
    validate_https_or_loopback_url(&desc.url, "declarative_feed")?;
    if desc.ttl_seconds == Some(0) {
        return Err(PluginError::InvalidPackage(
            "declarative_feed ttl_seconds must be greater than 0".into(),
        ));
    }
    if desc.extract.item_selector.trim().is_empty() {
        return Err(PluginError::InvalidPackage(
            "declarative_feed extract.item_selector cannot be empty".into(),
        ));
    }
    if desc.extract.title.trim().is_empty() {
        return Err(PluginError::InvalidPackage(
            "declarative_feed extract.title cannot be empty".into(),
        ));
    }
    if desc.extract.url.trim().is_empty() {
        return Err(PluginError::InvalidPackage(
            "declarative_feed extract.url cannot be empty".into(),
        ));
    }
    Ok(())
}

// ---- Safe File Loading ----

enum StructuredFormat {
    Toml,
    Json,
}

impl StructuredFormat {
    fn from_rel_path(rel_path: &str) -> Self {
        if rel_path.to_ascii_lowercase().ends_with(".toml") {
            Self::Toml
        } else {
            Self::Json
        }
    }
}

/// Safely reads, parses, and validates a single nav pack file (`.toml` or `.json`) inside `dir`.
/// Returns the parsed [`NavPackDocument`] together with its UTF-8 byte length.
pub fn load_nav_pack_file(dir: &Path, rel_path: &str) -> Result<(NavPackDocument, usize)> {
    let raw = crate::safe_fs::read_plugin_text_file_safe(
        dir,
        rel_path,
        "nav_packs[].entry",
        &[".toml", ".json"],
        Some(MAX_NAV_PACKS_TOTAL_BYTES),
    )?;
    let format = StructuredFormat::from_rel_path(rel_path);
    let byte_len = raw.len();
    let doc: NavPackDocument = match format {
        StructuredFormat::Toml => toml::from_str(&raw).map_err(|e| {
            PluginError::InvalidPackage(format!("nav_pack '{rel_path}' invalid TOML: {e}"))
        })?,
        StructuredFormat::Json => serde_json::from_str(&raw).map_err(|e| {
            PluginError::InvalidPackage(format!("nav_pack '{rel_path}' invalid JSON: {e}"))
        })?,
    };
    validate_nav_pack_document(&doc)?;
    Ok((doc, byte_len))
}

/// Safely reads, parses, and validates a single declarative feed descriptor file (`.toml` or `.json`) inside `dir`.
pub fn load_declarative_feed_file(dir: &Path, rel_path: &str) -> Result<DeclarativeFeedDescriptor> {
    let raw = crate::safe_fs::read_plugin_text_file_safe(
        dir,
        rel_path,
        "declarative_feeds[].entry",
        &[".toml", ".json"],
        Some(MAX_DECLARATIVE_FEED_BYTES),
    )?;
    let format = StructuredFormat::from_rel_path(rel_path);
    let desc: DeclarativeFeedDescriptor = match format {
        StructuredFormat::Toml => toml::from_str(&raw).map_err(|e| {
            PluginError::InvalidPackage(format!("declarative_feed '{rel_path}' invalid TOML: {e}"))
        })?,
        StructuredFormat::Json => serde_json::from_str(&raw).map_err(|e| {
            PluginError::InvalidPackage(format!("declarative_feed '{rel_path}' invalid JSON: {e}"))
        })?,
    };
    validate_declarative_feed_descriptor(&desc)?;
    Ok(desc)
}

/// Loads and validates all declarative `[[nav_packs]]` and `[[declarative_feeds]]` declared by
/// `manifest` inside `dir`, enforcing path safety, symlink rejection, size limits, and schema guardrails.
pub fn load_info_pack_from_dir(
    dir: &Path,
    manifest: &PluginManifest,
) -> Result<LoadedSingleInfoPack> {
    let mut total_nav_bytes: usize = 0;
    let mut nav_packs = Vec::with_capacity(manifest.nav_packs.len());
    for np in &manifest.nav_packs {
        let (mut doc, bytes) = load_nav_pack_file(dir, &np.entry)?;
        total_nav_bytes = total_nav_bytes.saturating_add(bytes);
        if total_nav_bytes > MAX_NAV_PACKS_TOTAL_BYTES {
            return Err(PluginError::InvalidPackage(format!(
                "info_source plugin '{}' nav_packs total size ({total_nav_bytes} bytes) exceeds 2 MiB limit ({MAX_NAV_PACKS_TOTAL_BYTES} bytes)",
                manifest.id
            )));
        }
        if doc.name.resolve("en").trim().is_empty() {
            doc.name = np.name.clone();
        }
        for entry in &doc.entries {
            if let Some(icon) = entry.icon.as_deref() {
                validate_bundled_icon(dir, icon, &format!("nav_pack entry '{}'", entry.id))?;
            }
        }
        nav_packs.push(LoadedNavPack {
            plugin_id: manifest.id.clone(),
            pack_id: np.id.clone(),
            name: np.name.clone(),
            document: doc,
        });
    }

    let mut declarative_feeds = Vec::with_capacity(manifest.declarative_feeds.len());
    for df in &manifest.declarative_feeds {
        let mut desc = load_declarative_feed_file(dir, &df.entry)?;
        if let Some(ref inner_id) = desc.id {
            if inner_id != &df.id {
                return Err(PluginError::InvalidPackage(format!(
                    "declarative_feed '{}' ('{}') id mismatch: manifest declares '{}' but file defines '{}'",
                    df.id, df.entry, df.id, inner_id
                )));
            }
        } else {
            desc.id = Some(df.id.clone());
        }
        if desc.name.resolve("en").trim().is_empty() {
            desc.name = df.name.clone();
        }
        declarative_feeds.push(LoadedDeclarativeFeed {
            plugin_id: manifest.id.clone(),
            feed_id: df.id.clone(),
            name: df.name.clone(),
            descriptor: desc,
        });
    }

    Ok(LoadedSingleInfoPack {
        nav_packs,
        declarative_feeds,
    })
}

/// Largest bundled nav icon accepted (bytes).
pub const MAX_NAV_ICON_BYTES: u64 = 256 * 1024;

/// A nav entry `icon` is an `https://` URL or a file inside the plugin package.
fn validate_bundled_icon(root: &Path, icon: &str, context: &str) -> Result<()> {
    let icon = icon.trim();
    if icon.is_empty() || icon.starts_with("https://") {
        return Ok(());
    }
    let rel = Path::new(icon);
    let ext = rel
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if rel.is_absolute()
        || icon.contains("://")
        || !matches!(
            ext.as_str(),
            "png" | "svg" | "ico" | "jpg" | "jpeg" | "webp" | "gif"
        )
    {
        return Err(PluginError::InvalidPackage(format!(
            "{context} icon '{icon}' must be an https:// URL or a .png/.svg/.ico/.jpg/.webp/.gif file in the package"
        )));
    }
    let base = root.canonicalize()?;
    let path = base.join(rel).canonicalize().map_err(|_| {
        PluginError::InvalidPackage(format!("{context} icon '{icon}' not found in the package"))
    })?;
    if !path.starts_with(&base) {
        return Err(PluginError::InvalidPackage(format!(
            "{context} icon '{icon}' escapes the plugin package"
        )));
    }
    if std::fs::metadata(&path)?.len() > MAX_NAV_ICON_BYTES {
        return Err(PluginError::InvalidPackage(format!(
            "{context} icon '{icon}' exceeds 256 KiB"
        )));
    }
    Ok(())
}

// ---- QuickJS Runtime Client (§5.2) ----

/// Typed wrapper around an `info_source` plugin script running in the QuickJS sandbox.
pub struct InfoPluginClient<'a> {
    source: &'a str,
    host_ctx: &'a HostContext,
}

impl<'a> InfoPluginClient<'a> {
    pub fn new(source: &'a str, host_ctx: &'a HostContext) -> Self {
        Self { source, host_ctx }
    }

    pub fn supports(&self, fn_name: &str) -> Result<bool> {
        PluginRuntime::has_export(self.source, fn_name, self.host_ctx)
    }

    pub fn fetch_info_feed(&self, ctx: &InfoFeedFetchContext) -> Result<InfoFeedFetchResult> {
        let arg = serde_json::to_value(ctx)?;
        let res =
            PluginRuntime::call_function(self.source, "fetchInfoFeed", &[arg], self.host_ctx)?;
        Ok(serde_json::from_value(res.value)?)
    }

    pub fn fetch_info_nav(&self) -> Result<InfoNavFetchResult> {
        let res = PluginRuntime::call_function(self.source, "fetchInfoNav", &[], self.host_ctx)?;
        let parsed: InfoNavFetchResult = serde_json::from_value(res.value)?;
        validate_info_nav_result(&parsed)?;
        Ok(parsed)
    }

    pub fn fetch_board_index(
        &self,
        ctx: &PluginBoardIndexContext,
    ) -> Result<PluginBoardIndexResult> {
        let arg = serde_json::to_value(ctx)?;
        let res =
            PluginRuntime::call_function(self.source, "fetchBoardIndex", &[arg], self.host_ctx)?;
        let parsed: PluginBoardIndexResult = serde_json::from_value(res.value)?;
        validate_board_index_result(&parsed)?;
        Ok(parsed)
    }

    pub fn fetch_board_contest(
        &self,
        ctx: &PluginBoardContestContext,
    ) -> Result<PluginBoardContestData> {
        let arg = serde_json::to_value(ctx)?;
        let res =
            PluginRuntime::call_function(self.source, "fetchBoardContest", &[arg], self.host_ctx)?;
        let parsed: PluginBoardContestData = serde_json::from_value(res.value)?;
        validate_board_contest_data(&parsed)?;
        Ok(parsed)
    }
}

// ---- PluginManager Integration ----

impl PluginManager {
    /// Loads and validates declarative `[[nav_packs]]` and `[[declarative_feeds]]` from all
    /// enabled, trusted plugins declaring `info_source`, sorted deterministically by `plugin_id`.
    pub fn load_info_packs(&self) -> LoadedInfoPacks {
        let Ok(mut plugins) = self.list_plugins() else {
            return LoadedInfoPacks::default();
        };
        plugins.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));

        let mut loaded = LoadedInfoPacks::default();
        for plugin in plugins {
            if !plugin.enabled
                || plugin.pending_trust
                || !plugin.manifest.has_capability(PluginCapability::InfoSource)
                || (plugin.manifest.nav_packs.is_empty()
                    && plugin.manifest.declarative_feeds.is_empty())
            {
                continue;
            }
            let Some(root) = plugin.local_dir else {
                continue;
            };
            match load_info_pack_from_dir(&root, &plugin.manifest) {
                Ok(single) => {
                    loaded.nav_packs.extend(single.nav_packs);
                    loaded.declarative_feeds.extend(single.declarative_feeds);
                }
                Err(e) => {
                    loaded.errors.push(InfoPackLoadError {
                        plugin_id: plugin.manifest.id,
                        code: e.code().to_string(),
                        message: e.detail(),
                    });
                }
            }
        }
        loaded
    }

    /// Invokes `fetchInfoFeed(ctx)` on an enabled, trusted `info_source` plugin using the default
    /// HTTP client and system keyring credential store.
    pub fn fetch_info_feed(
        &self,
        plugin_id: &str,
        ctx: &InfoFeedFetchContext,
    ) -> Result<InfoFeedFetchResult> {
        self.fetch_info_feed_with_host(
            plugin_id,
            ctx,
            Arc::new(UreqHttpClient::new()),
            Arc::new(SystemKeyringStore::new()),
        )
    }

    /// Invokes `fetchInfoFeed(ctx)` on an enabled, trusted `info_source` plugin with custom
    /// host HTTP client and credential store (useful for testing or custom proxies).
    pub fn fetch_info_feed_with_host(
        &self,
        plugin_id: &str,
        ctx: &InfoFeedFetchContext,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<InfoFeedFetchResult> {
        let loaded = self.load_plugin(plugin_id)?;
        if !loaded.info.enabled {
            return Err(PluginError::Disabled(plugin_id.to_string()));
        }
        if !loaded
            .info
            .manifest
            .has_capability(PluginCapability::InfoSource)
        {
            return Err(PluginError::PermissionDenied {
                plugin_id: plugin_id.to_string(),
                permission: "info_source".to_string(),
            });
        }
        if loaded.info.manifest.info_feeds.is_empty() {
            return Err(PluginError::InvalidArgument(format!(
                "plugin '{plugin_id}' does not declare any [[info_feeds]]"
            )));
        }

        let kv = self
            .kv_store(plugin_id)
            .unwrap_or_else(|_| KvStore::in_memory());
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client,
            credentials,
            kv: Arc::new(kv),
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };

        let client = InfoPluginClient::new(&loaded.entry_source, &host_ctx);
        match client.fetch_info_feed(ctx) {
            Ok(result) => {
                let _ = self.clear_error(plugin_id);
                Ok(result)
            }
            Err(err) => {
                let _ = self.record_error(plugin_id, err.to_string());
                Err(err)
            }
        }
    }

    /// Invokes `fetchInfoNav()` on an enabled, trusted `info_source` plugin using the default
    /// HTTP client and system keyring credential store.
    pub fn fetch_info_nav(&self, plugin_id: &str) -> Result<InfoNavFetchResult> {
        self.fetch_info_nav_with_host(
            plugin_id,
            Arc::new(UreqHttpClient::new()),
            Arc::new(SystemKeyringStore::new()),
        )
    }

    /// Invokes `fetchInfoNav()` on an enabled, trusted `info_source` plugin with custom
    /// host HTTP client and credential store.
    pub fn fetch_info_nav_with_host(
        &self,
        plugin_id: &str,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<InfoNavFetchResult> {
        let loaded = self.load_plugin(plugin_id)?;
        if !loaded.info.enabled {
            return Err(PluginError::Disabled(plugin_id.to_string()));
        }
        if !loaded
            .info
            .manifest
            .has_capability(PluginCapability::InfoSource)
        {
            return Err(PluginError::PermissionDenied {
                plugin_id: plugin_id.to_string(),
                permission: "info_source".to_string(),
            });
        }
        if !loaded.info.manifest.nav_dynamic.unwrap_or(false) {
            return Err(PluginError::InvalidArgument(format!(
                "plugin '{plugin_id}' does not declare nav_dynamic = true"
            )));
        }

        let kv = self
            .kv_store(plugin_id)
            .unwrap_or_else(|_| KvStore::in_memory());
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client,
            credentials,
            kv: Arc::new(kv),
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };

        let client = InfoPluginClient::new(&loaded.entry_source, &host_ctx);
        match client.fetch_info_nav() {
            Ok(result) => {
                let _ = self.clear_error(plugin_id);
                Ok(result)
            }
            Err(err) => {
                let _ = self.record_error(plugin_id, err.to_string());
                Err(err)
            }
        }
    }

    /// Lists all `[[board_sources]]` declared by enabled, trusted `info_source` plugins,
    /// sorted deterministically by `(plugin_id, board_source.id)`.
    pub fn list_board_sources(&self) -> Vec<RegisteredBoardSource> {
        let Ok(mut plugins) = self.list_plugins() else {
            return Vec::new();
        };
        plugins.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));

        let mut out = Vec::new();
        for plugin in plugins {
            if !plugin.enabled
                || plugin.pending_trust
                || !plugin.manifest.has_capability(PluginCapability::InfoSource)
                || plugin.manifest.board_sources.is_empty()
            {
                continue;
            }
            for source in plugin.manifest.board_sources {
                out.push(RegisteredBoardSource {
                    plugin_id: plugin.manifest.id.clone(),
                    plugin_name: plugin.manifest.name.clone(),
                    source,
                });
            }
        }
        out
    }

    /// Invokes `fetchBoardIndex(ctx)` on an enabled, trusted `info_source` plugin using the default
    /// HTTP client and system keyring credential store.
    pub fn fetch_board_index(
        &self,
        plugin_id: &str,
        ctx: &PluginBoardIndexContext,
    ) -> Result<PluginBoardIndexResult> {
        self.fetch_board_index_with_host(
            plugin_id,
            ctx,
            Arc::new(UreqHttpClient::new()),
            Arc::new(SystemKeyringStore::new()),
        )
    }

    /// Invokes `fetchBoardIndex(ctx)` on an enabled, trusted `info_source` plugin with custom
    /// host HTTP client and credential store (useful for testing or custom proxies).
    pub fn fetch_board_index_with_host(
        &self,
        plugin_id: &str,
        ctx: &PluginBoardIndexContext,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<PluginBoardIndexResult> {
        let loaded = self.load_plugin(plugin_id)?;
        if !loaded.info.enabled {
            return Err(PluginError::Disabled(plugin_id.to_string()));
        }
        if !loaded
            .info
            .manifest
            .has_capability(PluginCapability::InfoSource)
        {
            return Err(PluginError::PermissionDenied {
                plugin_id: plugin_id.to_string(),
                permission: "info_source".to_string(),
            });
        }
        if loaded.info.manifest.board_sources.is_empty() {
            return Err(PluginError::InvalidArgument(format!(
                "plugin '{plugin_id}' does not declare any [[board_sources]]"
            )));
        }
        if !loaded
            .info
            .manifest
            .board_sources
            .iter()
            .any(|bs| bs.id == ctx.board_source_id)
        {
            return Err(PluginError::InvalidArgument(format!(
                "plugin '{plugin_id}' does not declare board_source '{}'",
                ctx.board_source_id
            )));
        }

        let kv = self
            .kv_store(plugin_id)
            .unwrap_or_else(|_| KvStore::in_memory());
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client,
            credentials,
            kv: Arc::new(kv),
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };

        let client = InfoPluginClient::new(&loaded.entry_source, &host_ctx);
        match client.fetch_board_index(ctx) {
            Ok(result) => {
                let _ = self.clear_error(plugin_id);
                Ok(result)
            }
            Err(err) => {
                let _ = self.record_error(plugin_id, err.to_string());
                Err(err)
            }
        }
    }

    /// Invokes `fetchBoardContest(ctx)` on an enabled, trusted `info_source` plugin using the default
    /// HTTP client and system keyring credential store.
    pub fn fetch_board_contest(
        &self,
        plugin_id: &str,
        ctx: &PluginBoardContestContext,
    ) -> Result<PluginBoardContestData> {
        self.fetch_board_contest_with_host(
            plugin_id,
            ctx,
            Arc::new(UreqHttpClient::new()),
            Arc::new(SystemKeyringStore::new()),
        )
    }

    /// Invokes `fetchBoardContest(ctx)` on an enabled, trusted `info_source` plugin with custom
    /// host HTTP client and credential store.
    pub fn fetch_board_contest_with_host(
        &self,
        plugin_id: &str,
        ctx: &PluginBoardContestContext,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<PluginBoardContestData> {
        let loaded = self.load_plugin(plugin_id)?;
        if !loaded.info.enabled {
            return Err(PluginError::Disabled(plugin_id.to_string()));
        }
        if !loaded
            .info
            .manifest
            .has_capability(PluginCapability::InfoSource)
        {
            return Err(PluginError::PermissionDenied {
                plugin_id: plugin_id.to_string(),
                permission: "info_source".to_string(),
            });
        }
        if loaded.info.manifest.board_sources.is_empty() {
            return Err(PluginError::InvalidArgument(format!(
                "plugin '{plugin_id}' does not declare any [[board_sources]]"
            )));
        }
        if !loaded
            .info
            .manifest
            .board_sources
            .iter()
            .any(|bs| bs.id == ctx.board_source_id)
        {
            return Err(PluginError::InvalidArgument(format!(
                "plugin '{plugin_id}' does not declare board_source '{}'",
                ctx.board_source_id
            )));
        }

        let kv = self
            .kv_store(plugin_id)
            .unwrap_or_else(|_| KvStore::in_memory());
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client,
            credentials,
            kv: Arc::new(kv),
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };

        let client = InfoPluginClient::new(&loaded.entry_source, &host_ctx);
        match client.fetch_board_contest(ctx) {
            Ok(result) => {
                let _ = self.clear_error(plugin_id);
                Ok(result)
            }
            Err(err) => {
                let _ = self.record_error(plugin_id, err.to_string());
                Err(err)
            }
        }
    }
}
