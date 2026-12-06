use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{InfoError, Result};

/// Maximum single `.kpack.tar.zst` archive size before auto-splitting large media (64 MiB).
pub const KPACK_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum decompressed bytes permitted when importing a `.kpack.tar.zst` archive (512 MiB).
pub const KPACK_MAX_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;

/// Maximum number of archive entries permitted when importing a `.kpack.tar.zst` archive.
pub const KPACK_MAX_ENTRIES: usize = 65_536;

/// Maximum excerpt length (in Unicode scalar values) returned by `wiki_search`.
pub const WIKI_EXCERPT_MAX_CHARS: usize = 180;

/// Maximum snippet `--8<--` include recursion depth.
pub const WIKI_MAX_SNIPPET_DEPTH: usize = 8;

/// Origin kind of a mounted or installed wiki knowledge pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WikiPackKind {
    /// Local Markdown / MkDocs / Git checkout directory mounted directly (zero-copy).
    LocalDir,
    /// Imported `.kpack.tar.zst` standalone archive extracted into `<dataDir>/wiki_packs/<pack_id>`.
    Kpack,
    /// Pure declarative `knowledge_pack` plugin directory or archive.
    PluginPack,
}

impl WikiPackKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalDir => "local_dir",
            Self::Kpack => "kpack",
            Self::PluginPack => "plugin_pack",
        }
    }
}

impl fmt::Display for WikiPackKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WikiPackKind {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "local_dir" => Ok(Self::LocalDir),
            "kpack" => Ok(Self::Kpack),
            "plugin_pack" => Ok(Self::PluginPack),
            other => Err(InfoError::Parse(format!("unknown wiki pack kind: {other}"))),
        }
    }
}

/// Directory & navigation layout flavor of a wiki pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WikiLayoutFlavor {
    /// `mkdocs.yml` or `zensical.toml` with explicit `nav:`.
    Mkdocs,
    /// `navigation.md` / `SUMMARY.md` Markdown unordered-list navigation (CP-Algorithms).
    LiterateNav,
    /// Plain directory tree fallback.
    #[default]
    FlatDir,
}

impl WikiLayoutFlavor {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mkdocs => "mkdocs",
            Self::LiterateNav => "literate_nav",
            Self::FlatDir => "flat_dir",
        }
    }
}

impl fmt::Display for WikiLayoutFlavor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WikiLayoutFlavor {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "mkdocs" => Ok(Self::Mkdocs),
            "literate_nav" => Ok(Self::LiterateNav),
            "flat_dir" => Ok(Self::FlatDir),
            other => Err(InfoError::Parse(format!(
                "unknown wiki layout flavor: {other}"
            ))),
        }
    }
}

/// Creative Commons TASL 4-element attribution (Title, Author, Source, License).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TaslAttribution {
    pub title: String,
    pub author: String,
    pub source: String,
    pub license_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sata_notice: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_credits: Vec<String>,
}

impl TaslAttribution {
    pub fn is_complete(&self) -> bool {
        !self.title.trim().is_empty()
            && !self.author.trim().is_empty()
            && !self.source.trim().is_empty()
            && !self.license_url.trim().is_empty()
    }
}

fn default_docs_dir() -> String {
    "docs".to_string()
}

fn deserialize_string_or_localized<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrMap {
        Plain(String),
        Map(BTreeMap<String, String>),
    }
    match StringOrMap::deserialize(deserializer)? {
        StringOrMap::Plain(s) => Ok(s),
        StringOrMap::Map(map) => Ok(map
            .get("zh")
            .or_else(|| map.get("en"))
            .or_else(|| map.values().next())
            .cloned()
            .unwrap_or_default()),
    }
}

/// Pure declarative `pack.toml` manifest inside a `.kpack.tar.zst` archive or knowledge pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KpackManifest {
    pub pack_id: String,
    #[serde(deserialize_with = "deserialize_string_or_localized")]
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_repo: Option<String>,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<TaslAttribution>,
    #[serde(default)]
    pub layout_flavor: WikiLayoutFlavor,
    #[serde(default = "default_docs_dir")]
    pub docs_dir: String,
    #[serde(default)]
    pub snippets_base_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirects_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_map_file: Option<String>,
    #[serde(
        default,
        alias = "files_sha256",
        alias = "checksums",
        alias = "sha256",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub files: BTreeMap<String, String>,
    #[serde(
        default,
        alias = "media_companion",
        skip_serializing_if = "Option::is_none"
    )]
    pub companion_media_pack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion_media_sha256: Option<String>,
}

/// Declarative `media.toml` manifest inside a companion `*-media.kpack.tar.zst` archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KpackMediaManifest {
    pub pack_id: String,
    pub version: String,
    #[serde(
        default,
        alias = "files_sha256",
        alias = "checksums",
        alias = "sha256",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub files: BTreeMap<String, String>,
}

/// Mounted / installed wiki pack record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiPack {
    pub pack_id: String,
    pub name: String,
    pub kind: WikiPackKind,
    pub layout_flavor: WikiLayoutFlavor,
    pub root_path: String,
    pub docs_dir: String,
    #[serde(default)]
    pub snippets_base_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<TaslAttribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    #[serde(default)]
    pub doc_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<i64>,
    pub created_at: i64,
    /// The pack's folder is gone (computed when listed, never stored).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub root_missing: bool,
}

/// Tree node for left-pane wiki navigation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiNavNode {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_uid: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<WikiNavNode>,
}

/// Extracted code block inside a wiki document (for "Save as Snippet Draft").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiCodeBlock {
    pub id: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
    pub code: String,
}

/// Non-fatal math conversion diagnostic for isolated per-formula fallback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiMathDiagnostic {
    pub latex: String,
    pub display: bool,
    pub error: String,
}

/// Converted math formula entry (LaTeX -> Typst via `mitex`, with isolated fallback).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiMathFormula {
    pub index: usize,
    pub latex: String,
    pub display: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typst: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Lightweight metadata for a document section (H1 intro / H2 / H3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiSectionMeta {
    pub section_id: String,
    pub heading: String,
    pub level: u8,
    pub heading_path: String,
    pub anchor: String,
    pub est_tokens: usize,
    #[serde(default)]
    pub code_languages: Vec<String>,
}

/// Full section payload returned by `wiki_get_section`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiSection {
    pub doc_uid: String,
    pub pack_id: String,
    pub title: String,
    pub section_id: String,
    pub heading: String,
    pub heading_path: String,
    pub anchor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro_md: Option<String>,
    pub body_md: String,
    #[serde(default)]
    pub code_languages: Vec<String>,
    #[serde(default)]
    pub code_blocks: Vec<WikiCodeBlock>,
    pub est_tokens: usize,
    #[serde(default)]
    pub truncated: bool,
}

/// Document outline & metadata returned by `wiki_get_toc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiDocToc {
    pub doc_uid: String,
    pub pack_id: String,
    pub rel_path: String,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub prerequisites: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<TaslAttribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_url: Option<String>,
    #[serde(default)]
    pub skill_links: Vec<SkillWikiLink>,
    #[serde(default)]
    pub sections: Vec<WikiSectionMeta>,
}

/// Full rendered wiki document returned by `wiki_get_doc` for the desktop reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiDoc {
    pub doc_uid: String,
    pub pack_id: String,
    pub rel_path: String,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub prerequisites: Vec<String>,
    pub body_md: String,
    #[serde(default)]
    pub sections: Vec<WikiSectionMeta>,
    #[serde(default)]
    pub code_blocks: Vec<WikiCodeBlock>,
    #[serde(default)]
    pub math_formulas: Vec<WikiMathFormula>,
    #[serde(default)]
    pub math_diagnostics: Vec<WikiMathDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<TaslAttribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_url: Option<String>,
    #[serde(default)]
    pub skill_links: Vec<SkillWikiLink>,
    /// The reader's block tree (`TextViewDocument` sections), built from `body_md`.
    #[serde(default)]
    pub render: crate::wiki_render::WikiRenderDoc,
}

/// Query parameters for 3-layer hybrid wiki search.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiSearchQuery {
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// Lightweight search result hit returned by `wiki_search` (never full document text).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WikiSearchHit {
    pub doc_uid: String,
    pub pack_id: String,
    pub pack_name: String,
    pub rel_path: String,
    pub title: String,
    pub heading_path: String,
    pub section_id: String,
    pub excerpt: String,
    pub est_tokens: usize,
    pub score: f64,
    /// Where the query matched in the best section: `title`, `heading` or `body`.
    #[serde(default)]
    pub match_kind: String,
    /// How many other sections of the same document matched.
    #[serde(default)]
    pub more_matches: usize,
}

/// Lifecycle status of a logical wiki document in `wiki_doc_registry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WikiDocStatus {
    #[default]
    Active,
    Orphaned,
}

impl WikiDocStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Orphaned => "orphaned",
        }
    }
}

impl fmt::Display for WikiDocStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WikiDocStatus {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "active" => Ok(Self::Active),
            "orphaned" => Ok(Self::Orphaned),
            other => Err(InfoError::Parse(format!(
                "unknown wiki doc status: {other}"
            ))),
        }
    }
}

/// Logical document identity stored in `<dataDir>/info.db` to survive upstream path moves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiDocRegistryEntry {
    pub doc_uid: String,
    pub pack_id: String,
    pub current_rel_path: String,
    pub title_norm: String,
    pub first_h1: String,
    pub content_fingerprint: String,
    pub status: WikiDocStatus,
}

/// Source of an upstream redirect rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WikiRedirectSource {
    OiwikiFile,
    CpStub,
    Frontmatter,
}

impl WikiRedirectSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OiwikiFile => "oiwiki_file",
            Self::CpStub => "cp_stub",
            Self::Frontmatter => "frontmatter",
        }
    }
}

impl FromStr for WikiRedirectSource {
    type Err = InfoError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "oiwiki_file" => Ok(Self::OiwikiFile),
            "cp_stub" => Ok(Self::CpStub),
            "frontmatter" => Ok(Self::Frontmatter),
            other => Err(InfoError::Parse(format!(
                "unknown wiki redirect source: {other}"
            ))),
        }
    }
}

/// Upstream path redirect entry stored in `pack_redirects`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiRedirect {
    pub pack_id: String,
    pub old_rel_path: String,
    pub new_rel_path: String,
    pub source: WikiRedirectSource,
}

/// N:M bidirectional link between a skill tree node (`builtin:xcpc-default`) and a wiki doc.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillWikiLink {
    pub skill_node_id: String,
    pub pack_id: String,
    pub target_doc_uid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_hint: Option<String>,
    #[serde(default = "default_link_kind")]
    pub link_kind: String,
    #[serde(default = "default_link_origin")]
    pub origin: String,
}

fn default_link_kind() -> String {
    "primary".to_string()
}

fn default_link_origin() -> String {
    "builtin".to_string()
}

/// Result of `wiki_resolve_skill(skill_node_id)` for one-stop skill inspection / MCP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiSkillResolution {
    pub skill_node_id: String,
    #[serde(default)]
    pub docs: Vec<WikiDocToc>,
}

/// Summary report returned after incremental wiki sync.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiSyncReport {
    pub pack_id: String,
    pub files_scanned: usize,
    pub files_skipped_stat: usize,
    pub files_skipped_hash: usize,
    pub files_parsed: usize,
    pub files_invalidated_by_snippet: usize,
    pub docs_removed_or_orphaned: usize,
    pub docs_migrated_uid: usize,
    pub chunks_indexed: usize,
    pub redirects_loaded: usize,
    pub math_fallbacks: usize,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub elapsed_ms: u64,
}

/// Raw local image/asset payload served via `xcpc-asset://<pack_id>/<rel_path>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiAssetData {
    pub pack_id: String,
    pub rel_path: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// Build report returned by `build_kpack`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KpackBuildReport {
    pub pack_id: String,
    pub main_archive: String,
    pub main_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_archive: Option<String>,
    pub media_bytes: u64,
    pub file_count: usize,
    pub media_file_count: usize,
}

/// Coarse token estimate (~1 token per 4 ASCII chars or 1.5 CJK chars).
pub fn estimate_tokens(text: &str) -> usize {
    let mut ascii_chars = 0usize;
    let mut cjk_chars = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_chars += 1;
        } else {
            cjk_chars += 1;
        }
    }
    let est = ascii_chars.div_ceil(4) + (cjk_chars * 2).div_ceil(3);
    est.max(usize::from(!text.trim().is_empty()))
}

/// Normalize a relative POSIX-style path (forward slashes, no leading `./` or `/`).
pub fn normalize_rel_path(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in replaced.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}
