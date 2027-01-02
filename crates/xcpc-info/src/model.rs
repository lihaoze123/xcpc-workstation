use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{InfoError, Result};

pub const DEFAULT_TTL_SECONDS: i64 = 1800;
pub const DEFAULT_RETENTION_LIMIT: usize = 200;
pub const MAX_NAV_COPY_VALUE_CHARS: usize = 256;
pub const MAX_NAV_DETAIL_CHARS: usize = 4096;

/// Kind of information source stored in `info_sources`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    FeedUrl,
    NavUrl,
    DeclarativeFeed,
    PluginFeed,
    PluginNav,
    XcpcioBoard,
    ClicsBoard,
    SrkBoard,
    LocalBoard,
    PluginBoard,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FeedUrl => "feed_url",
            Self::NavUrl => "nav_url",
            Self::DeclarativeFeed => "declarative_feed",
            Self::PluginFeed => "plugin_feed",
            Self::PluginNav => "plugin_nav",
            Self::XcpcioBoard => "xcpcio_board",
            Self::ClicsBoard => "clics_board",
            Self::SrkBoard => "srk_board",
            Self::LocalBoard => "local_board",
            Self::PluginBoard => "plugin_board",
        }
    }

    pub fn is_feed(self) -> bool {
        matches!(
            self,
            Self::FeedUrl | Self::DeclarativeFeed | Self::PluginFeed
        )
    }

    pub fn is_nav(self) -> bool {
        matches!(self, Self::NavUrl | Self::PluginNav)
    }

    pub fn is_board(self) -> bool {
        matches!(
            self,
            Self::XcpcioBoard
                | Self::ClicsBoard
                | Self::SrkBoard
                | Self::LocalBoard
                | Self::PluginBoard
        )
    }

    pub fn is_native_remote_board(self) -> bool {
        matches!(self, Self::XcpcioBoard | Self::ClicsBoard | Self::SrkBoard)
    }

    pub fn is_plugin(self) -> bool {
        matches!(self, Self::PluginFeed | Self::PluginNav | Self::PluginBoard)
    }
}

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SourceKind {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "feed_url" => Ok(Self::FeedUrl),
            "nav_url" => Ok(Self::NavUrl),
            "declarative_feed" => Ok(Self::DeclarativeFeed),
            "plugin_feed" => Ok(Self::PluginFeed),
            "plugin_nav" => Ok(Self::PluginNav),
            "xcpcio_board" => Ok(Self::XcpcioBoard),
            "clics_board" => Ok(Self::ClicsBoard),
            "srk_board" => Ok(Self::SrkBoard),
            "local_board" => Ok(Self::LocalBoard),
            "plugin_board" => Ok(Self::PluginBoard),
            other => Err(InfoError::InvalidSource(format!(
                "unknown source kind: {other}"
            ))),
        }
    }
}

/// Text that can be represented either as a plain string or a bilingual `{ zh?, en? }` map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LocalizedText {
    Plain(String),
    Map {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zh: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        en: Option<String>,
    },
}

impl Default for LocalizedText {
    fn default() -> Self {
        Self::Plain(String::new())
    }
}

impl LocalizedText {
    pub fn plain(s: impl Into<String>) -> Self {
        Self::Plain(s.into())
    }

    pub fn resolve(&self, locale: &str) -> String {
        match self {
            Self::Plain(s) => s.clone(),
            Self::Map { zh, en } => {
                let prefers_zh = locale.to_ascii_lowercase().starts_with("zh");
                if prefers_zh {
                    zh.clone()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| en.clone().filter(|s| !s.trim().is_empty()))
                        .unwrap_or_default()
                } else {
                    en.clone()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| zh.clone().filter(|s| !s.trim().is_empty()))
                        .unwrap_or_default()
                }
            }
        }
    }

    pub fn default_text(&self) -> String {
        self.resolve("zh")
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Plain(s) => s.trim().is_empty(),
            Self::Map { zh, en } => {
                zh.as_deref().map(str::trim).unwrap_or("").is_empty()
                    && en.as_deref().map(str::trim).unwrap_or("").is_empty()
            }
        }
    }

    /// Maximum character count across all localized variants.
    pub fn max_char_len(&self) -> usize {
        match self {
            Self::Plain(s) => s.trim().chars().count(),
            Self::Map { zh, en } => {
                let z = zh.as_deref().map(|s| s.trim().chars().count()).unwrap_or(0);
                let e = en.as_deref().map(|s| s.trim().chars().count()).unwrap_or(0);
                z.max(e)
            }
        }
    }

    /// Encode into a SQLite TEXT column: plain strings stay plain, bilingual maps serialize as JSON.
    pub fn to_storage_string(&self) -> String {
        match self {
            Self::Plain(s) => s.clone(),
            Self::Map { .. } => serde_json::to_string(self).unwrap_or_default(),
        }
    }

    /// Decode from a SQLite TEXT column.
    pub fn from_storage_string(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.starts_with('{')
            && trimmed.ends_with('}')
            && let Ok(parsed @ Self::Map { .. }) = serde_json::from_str::<Self>(trimmed)
        {
            return parsed;
        }
        Self::Plain(raw.to_string())
    }
}

/// Displays the Chinese-first default variant (CLI human-readable output).
impl std::fmt::Display for LocalizedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.default_text())
    }
}

impl From<String> for LocalizedText {
    fn from(value: String) -> Self {
        Self::Plain(value)
    }
}

impl From<&String> for LocalizedText {
    fn from(value: &String) -> Self {
        Self::Plain(value.clone())
    }
}

impl From<&LocalizedText> for LocalizedText {
    fn from(value: &LocalizedText) -> Self {
        value.clone()
    }
}

impl From<&str> for LocalizedText {
    fn from(value: &str) -> Self {
        Self::Plain(value.to_string())
    }
}

/// Content format for feed items prior to sanitization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentFormat {
    #[default]
    Html,
    Markdown,
    Text,
}

/// Per-source query-time keyword filter for dynamic feed items.
/// Starred items (`is_starred = true`) are always exempt from filtering.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFilter {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_keywords: Vec<String>,
}

impl SourceFilter {
    pub fn is_empty(&self) -> bool {
        self.exclude_keywords.is_empty() && self.include_keywords.is_empty()
    }

    /// Normalize keywords: trim whitespace, drop blanks, deduplicate case-insensitively.
    pub fn normalized(&self) -> Self {
        fn clean(list: &[String]) -> Vec<String> {
            let mut out = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for raw in list {
                let t = raw.trim();
                if t.is_empty() {
                    continue;
                }
                let lower = t.to_lowercase();
                if seen.insert(lower) {
                    out.push(t.to_string());
                }
            }
            out
        }
        Self {
            exclude_keywords: clean(&self.exclude_keywords),
            include_keywords: clean(&self.include_keywords),
        }
    }

    /// Returns `true` if a feed item passes this source filter.
    /// Starred items are always exempt so users never lose bookmarked entries.
    pub fn matches_item(
        &self,
        title: &str,
        summary_md: &str,
        tags: &[String],
        is_starred: bool,
    ) -> bool {
        if is_starred || self.is_empty() {
            return true;
        }
        let mut haystack = String::with_capacity(title.len() + summary_md.len() + 32);
        haystack.push_str(&title.to_lowercase());
        if !summary_md.is_empty() {
            haystack.push(' ');
            haystack.push_str(&summary_md.to_lowercase());
        }
        for tag in tags {
            haystack.push(' ');
            haystack.push_str(&tag.to_lowercase());
        }
        for kw in &self.exclude_keywords {
            let needle = kw.trim().to_lowercase();
            if !needle.is_empty() && haystack.contains(&needle) {
                return false;
            }
        }
        if !self.include_keywords.is_empty() {
            let any_hit = self.include_keywords.iter().any(|kw| {
                let needle = kw.trim().to_lowercase();
                !needle.is_empty() && haystack.contains(&needle)
            });
            if !any_hit {
                return false;
            }
        }
        true
    }
}

/// Configured native or plugin information source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoSource {
    pub id: String,
    pub kind: SourceKind,
    /// Plain string for user-named sources; `{ zh, en }` for plugin packs and manifests that
    /// declare bilingual names (serialized untagged, so plain names stay plain strings in JSON).
    pub name: LocalizedText,
    pub url: Option<String>,
    pub plugin_id: Option<String>,
    pub enabled: bool,
    pub ttl_seconds: i64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body_hash: Option<String>,
    pub last_synced_at: Option<i64>,
    pub last_error: Option<String>,
    pub consecutive_failures: i64,
    pub next_retry_at: Option<i64>,
    pub config_json: Option<String>,
    #[serde(default, skip_serializing_if = "SourceFilter::is_empty")]
    pub filter: SourceFilter,
    pub created_at: i64,
}

impl InfoSource {
    /// Returns a copy with embedded URL credentials, sensitive query parameters,
    /// error URL secrets, and sensitive `config_json` values redacted.
    pub fn redacted(&self) -> Self {
        let mut copy = self.clone();
        copy.url = copy.url.as_deref().map(xcpc_domain::redact_url);
        copy.last_error = copy.last_error.as_deref().map(xcpc_domain::redact_url);
        copy.config_json = copy
            .config_json
            .as_deref()
            .map(xcpc_domain::redact_json_str);
        copy
    }
}

/// Full dynamic feed item including sanitized Markdown content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoItem {
    pub id: String,
    pub source_id: String,
    pub source_name: Option<LocalizedText>,
    pub external_id: String,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub published_at: Option<i64>,
    pub fetched_at: i64,
    pub summary_md: String,
    pub content_md: String,
    pub tags: Vec<String>,
    pub is_read: bool,
    pub is_starred: bool,
}

/// Lightweight feed item summary without full Markdown body (for lists and MCP).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoItemSummary {
    pub id: String,
    pub source_id: String,
    pub source_name: Option<LocalizedText>,
    pub external_id: String,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub published_at: Option<i64>,
    pub fetched_at: i64,
    pub summary_md: String,
    pub tags: Vec<String>,
    pub is_read: bool,
    pub is_starred: bool,
}

/// Query parameters for listing dynamic feed items.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FeedQuery {
    pub source_id: Option<String>,
    pub unread_only: bool,
    pub starred_only: bool,
    pub query: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// Display layout mode for a navigation/directory category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NavLayout {
    #[default]
    Grid,
    Table,
}

impl NavLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Table => "table",
        }
    }
}

impl fmt::Display for NavLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for NavLayout {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "grid" => Ok(Self::Grid),
            "table" => Ok(Self::Table),
            other => Err(InfoError::Validation(format!(
                "invalid nav layout '{other}': expected 'grid' or 'table'"
            ))),
        }
    }
}

/// Optional localized column headers for `NavLayout::Table` categories.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavColumnLabels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<LocalizedText>,
}

impl NavColumnLabels {
    pub fn is_empty(&self) -> bool {
        self.copy.as_ref().is_none_or(LocalizedText::is_empty)
            && self.meta.as_ref().is_none_or(LocalizedText::is_empty)
            && self.note.as_ref().is_none_or(LocalizedText::is_empty)
    }
}

/// Aggregated navigation entry (from remote manifest, plugin nav, or custom nav).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavEntry {
    pub id: String,
    pub source_id: Option<String>,
    pub source_name: Option<LocalizedText>,
    pub category: String,
    pub category_label: LocalizedText,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub description: LocalizedText,
    pub tags: Vec<String>,
    pub sort_order: i64,
    pub is_pinned: bool,
    pub is_custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_label: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<LocalizedText>,
    /// Site icon: a `data:` URI (bundled with a pack or local manifest) or an `https://` image URL.
    /// Absent: the UI resolves the entry URL's favicon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl NavEntry {
    /// Returns a copy with embedded URL credentials and sensitive query parameters redacted.
    pub fn redacted(&self) -> Self {
        let mut copy = self.clone();
        copy.url = copy.url.as_deref().map(xcpc_domain::redact_url);
        copy.icon = copy.icon.as_deref().map(xcpc_domain::redact_url);
        copy
    }
}

/// User-created custom navigation link or directory item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomNavEntry {
    pub id: String,
    pub category: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl CustomNavEntry {
    /// Returns a copy with embedded URL credentials and sensitive query parameters redacted.
    pub fn redacted(&self) -> Self {
        let mut copy = self.clone();
        copy.url = copy.url.as_deref().map(xcpc_domain::redact_url);
        copy
    }
}

/// Input payload for creating a custom navigation entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomNavInput {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Patch payload for updating an existing custom navigation entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomNavPatch {
    pub title: Option<String>,
    pub url: Option<Option<String>>,
    pub category: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    pub copy_value: Option<Option<String>>,
    pub copy_label: Option<Option<String>>,
    pub meta: Option<Option<String>>,
    pub note: Option<Option<String>>,
    pub detail: Option<Option<String>>,
}

/// Query parameters for listing navigation entries.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NavQuery {
    pub category: Option<String>,
    pub query: Option<String>,
    pub pinned_only: bool,
}

/// Navigation category group for UI / CLI / MCP presentation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavCategoryGroup {
    pub id: String,
    pub label: LocalizedText,
    pub order: i64,
    #[serde(default)]
    pub layout: NavLayout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_labels: Option<NavColumnLabels>,
    pub entries: Vec<NavEntry>,
}

impl NavCategoryGroup {
    /// Returns a copy with all entry URLs and icons redacted.
    pub fn redacted(&self) -> Self {
        let mut copy = self.clone();
        copy.entries = copy.entries.iter().map(NavEntry::redacted).collect();
        copy
    }
}

/// Aggregated navigation view containing pinned entries and categorized groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavListResult {
    pub pinned: Vec<NavEntry>,
    pub categories: Vec<NavCategoryGroup>,
}

impl NavListResult {
    /// Returns a copy with all pinned and categorized navigation entries redacted.
    pub fn redacted(&self) -> Self {
        Self {
            pinned: self.pinned.iter().map(NavEntry::redacted).collect(),
            categories: self
                .categories
                .iter()
                .map(NavCategoryGroup::redacted)
                .collect(),
        }
    }
}

/// Outcome of syncing a single source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatus {
    Updated,
    NotModified,
    UnchangedHash,
    SkippedCooldown,
    Error,
}

/// Result of syncing a single source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncResult {
    pub source_id: String,
    pub status: SyncStatus,
    pub items_upserted: usize,
    pub items_pruned: usize,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

/// Normalized feed item ready for storage upsert (internal or from plugin ingestion).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItemInput {
    pub id: Option<String>,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub published_at: Option<i64>,
    pub summary: Option<String>,
    pub content: Option<String>,
    #[serde(default)]
    pub content_format: ContentFormat,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Input category for plugin navigation ingestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavCategoryInput {
    pub id: String,
    pub name: LocalizedText,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub layout: NavLayout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_labels: Option<NavColumnLabels>,
}

/// Input entry for plugin navigation ingestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavEntryInput {
    pub id: String,
    pub category: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub description: LocalizedText,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_label: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<LocalizedText>,
    /// Site icon: a `data:` URI (bundled with a pack or local manifest) or an `https://` image URL.
    /// Absent: the UI resolves the entry URL's favicon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// Input payload for plugin navigation ingestion.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavPayloadInput {
    #[serde(default)]
    pub categories: Vec<NavCategoryInput>,
    #[serde(default)]
    pub entries: Vec<NavEntryInput>,
}

/// Report returned by OPML import.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpmlImportReport {
    pub added: Vec<InfoSource>,
    pub skipped_duplicates: usize,
    pub warnings: Vec<String>,
}
