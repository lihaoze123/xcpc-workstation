use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{PluginError, Result};

fn default_entry() -> String {
    "index.js".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginCapability {
    OjSource,
    Tool,
    Commands,
    Importer,
    Exporter,
    Credentials,
    Template,
    TrainingPack,
    InfoSource,
    KnowledgePack,
}

/// Which「信息」segment an `info_source` plugin fills (Phase 9D §5.2). Derived from the manifest,
/// never declared by hand: `nav` ← `[[nav_packs]]` / `nav_dynamic`, `feed` ← `[[info_feeds]]` /
/// `[[declarative_feeds]]`, `board` ← `[[board_sources]]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InfoProvides {
    Nav,
    Feed,
    Board,
}

impl InfoProvides {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nav => "nav",
            Self::Feed => "feed",
            Self::Board => "board",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgePackSpec {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_repo: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavPackSpec {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeFeedSpec {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoFeedSpec {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_exclude_keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardSourceDecl {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillTreeMode {
    #[default]
    Preset,
    Overlay,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillTreeSpec {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    #[serde(default)]
    pub mode: SkillTreeMode,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementPackSpec {
    pub id: String,
    pub name: xcpc_domain::LocalizedText,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemSheetSpec {
    pub id: String,
    #[serde(default)]
    pub name: xcpc_domain::LocalizedText,
    #[serde(alias = "file")]
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSpec {
    pub id: String,
    pub entry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<xcpc_domain::TemplateKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPermissions {
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default)]
    pub workspace_read: bool,
    #[serde(default)]
    pub workspace_write: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CredentialFieldSpec {
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "default_true")]
    pub secret: bool,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInputSpec {
    pub name: String,
    pub label: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub inputs: Vec<ToolInputSpec>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandContext {
    #[default]
    Global,
    Problem,
    Contest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub context: CommandContext,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImporterSpec {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DifficultyKind {
    Rating,
    Tiers,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DifficultyTierSpec {
    /// Minimum inclusive threshold for `kind = "rating"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    /// Discrete integer tier key for `kind = "tiers"` (matches `raw_rating`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<i64>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DifficultySpec {
    pub kind: DifficultyKind,
    #[serde(default)]
    pub tiers: Vec<DifficultyTierSpec>,
}

impl DifficultySpec {
    /// Matches the native tier for a problem's `raw_rating`.
    ///
    /// - For `kind = "rating"`: returns the highest tier with `min <= raw_rating`
    ///   (falling back to the first tier when `raw_rating` is below the lowest `min`).
    /// - For `kind = "tiers"`: returns the tier whose `value == Some(raw_rating)`.
    pub fn match_tier(&self, raw_rating: i64) -> Option<&DifficultyTierSpec> {
        match self.kind {
            DifficultyKind::Rating => {
                let mut matched = self.tiers.first()?;
                for tier in &self.tiers {
                    if let Some(min) = tier.min
                        && raw_rating >= min
                    {
                        matched = tier;
                    }
                }
                Some(matched)
            }
            DifficultyKind::Tiers => self.tiers.iter().find(|t| t.value == Some(raw_rating)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RatingTierSpec {
    pub min: i64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RatingSpec {
    #[serde(default)]
    pub tiers: Vec<RatingTierSpec>,
}

impl RatingSpec {
    /// Matches the native account/contest rating tier for `rating`.
    /// Returns the highest tier with `min <= rating` (falling back to the first tier if below).
    pub fn match_tier(&self, rating: i64) -> Option<&RatingTierSpec> {
        let mut matched = self.tiers.first()?;
        for tier in &self.tiers {
            if rating >= tier.min {
                matched = tier;
            }
        }
        Some(matched)
    }
}

/// Declarative WebView login configuration for OJ plugins that require browser-managed
/// session / HttpOnly / anti-bot cookies (`[oj.web_login]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OjWebLoginSpec {
    /// Sign-in page URL loaded inside the desktop WebView login window.
    pub login_url: String,
    /// Optional origin URL (`https://host[:port]`) used for the hidden same-origin fetch proxy.
    /// Defaults to the origin of `login_url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Optional JS expression evaluated in the login WebView that returns truthy once logged in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_js: Option<String>,
    /// Optional JS expression evaluated in the login WebView that returns the logged-in handle/UID string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract_handle_js: Option<String>,
}

impl OjWebLoginSpec {
    /// Returns the normalized `scheme://host[:port]` origin for this WebView login spec.
    pub fn effective_origin(&self) -> Option<String> {
        let raw = self.origin.as_deref().unwrap_or(&self.login_url);
        let parsed = url::Url::parse(raw).ok()?;
        let scheme = parsed.scheme();
        if scheme != "http" && scheme != "https" {
            return None;
        }
        let host = parsed.host_str()?;
        match parsed.port() {
            Some(port) => Some(format!("{scheme}://{host}:{port}")),
            None => Some(format!("{scheme}://{host}")),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OjMetaSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_placeholder_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_login: Option<OjWebLoginSpec>,
}

/// Exported OJ plugin metadata projection for `xcpc-sync`, `xcpc-app`, CLI, MCP, and desktop UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OjPluginMetadata {
    pub plugin_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<DifficultySpec>,
    /// Effective account/contest rating scale (explicit `[rating]`, or projected from `[difficulty]`
    /// when `[difficulty].kind == "rating"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<RatingSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oj: Option<OjMetaSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExporterSpec {
    pub id: String,
    pub name: String,
    pub extension: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_entry: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<PluginCapability>,
    #[serde(default)]
    pub permissions: PluginPermissions,
    #[serde(default)]
    pub credentials: Vec<CredentialFieldSpec>,
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    #[serde(default)]
    pub commands: Vec<CommandSpec>,
    #[serde(default)]
    pub importers: Vec<ImporterSpec>,
    #[serde(default)]
    pub exporters: Vec<ExporterSpec>,
    #[serde(default)]
    pub templates: Vec<TemplateSpec>,
    #[serde(default)]
    pub font_dirs: Vec<String>,
    #[serde(default)]
    pub skill_trees: Vec<SkillTreeSpec>,
    #[serde(default)]
    pub achievement_packs: Vec<AchievementPackSpec>,
    #[serde(default)]
    pub problem_sheets: Vec<ProblemSheetSpec>,
    #[serde(default)]
    pub nav_packs: Vec<NavPackSpec>,
    #[serde(default)]
    pub declarative_feeds: Vec<DeclarativeFeedSpec>,
    #[serde(default)]
    pub info_feeds: Vec<InfoFeedSpec>,
    #[serde(default)]
    pub board_sources: Vec<BoardSourceDecl>,
    #[serde(default)]
    pub knowledge_packs: Vec<KnowledgePackSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nav_dynamic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<DifficultySpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<RatingSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oj: Option<OjMetaSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPermissionSummary {
    pub plugin_id: String,
    pub domains: Vec<String>,
    pub credentials: Vec<String>,
    pub workspace_read: bool,
    #[serde(default)]
    pub workspace_write: bool,
}

impl PluginManifest {
    pub fn from_toml_str(src: &str) -> Result<Self> {
        let manifest: Self = toml::from_str(src)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn from_file(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        Self::from_toml_str(&raw)
    }

    /// Returns `true` when the plugin declares any QuickJS-backed capability and therefore
    /// requires a script `entry` file on disk. Pure declarative `template`, `training_pack`,
    /// `knowledge_pack`, and declarative-only `info_source` (`[[nav_packs]]` / `[[declarative_feeds]]`)
    /// plugins do not need `index.js`.
    pub fn requires_script_entry(&self) -> bool {
        if self.capabilities.is_empty() {
            return true;
        }
        self.capabilities.iter().any(|c| {
            !matches!(
                c,
                PluginCapability::Template
                    | PluginCapability::TrainingPack
                    | PluginCapability::InfoSource
                    | PluginCapability::KnowledgePack
            )
        }) || !self.tools.is_empty()
            || !self.commands.is_empty()
            || !self.importers.is_empty()
            || !self.exporters.is_empty()
            || !self.info_feeds.is_empty()
            || !self.board_sources.is_empty()
            || self.nav_dynamic.unwrap_or(false)
            || self.ui_entry.is_some()
    }

    pub fn validate(&self) -> Result<()> {
        validate_plugin_id(&self.id)?;
        if self.name.trim().is_empty() {
            return Err(PluginError::ManifestInvalid(
                "manifest.name cannot be empty".into(),
            ));
        }
        if self.version.trim().is_empty() {
            return Err(PluginError::ManifestInvalid(
                "manifest.version cannot be empty".into(),
            ));
        }
        if self.requires_script_entry() || !self.entry.trim().is_empty() {
            validate_relative_entry(&self.entry, "entry")?;
        }
        if let Some(ref ui) = self.ui_entry {
            validate_relative_entry(ui, "ui_entry")?;
        }
        for domain in &self.permissions.domains {
            let trimmed = domain.trim();
            if trimmed.is_empty() || trimmed == "*" || trimmed == "*." {
                return Err(PluginError::ManifestInvalid(format!(
                    "invalid domain rule '{domain}'"
                )));
            }
        }
        if self.has_capability(PluginCapability::Template) && self.templates.is_empty() {
            return Err(PluginError::ManifestInvalid(
                "template capability requires at least one [[templates]] entry".into(),
            ));
        }
        let mut seen_tpl_ids = std::collections::HashSet::new();
        for tpl in &self.templates {
            validate_plugin_id(&tpl.id)?;
            if !seen_tpl_ids.insert(tpl.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate template id '{}' in plugin '{}'",
                    tpl.id, self.id
                )));
            }
            validate_relative_entry(&tpl.entry, "templates[].entry")?;
            if !tpl.entry.to_ascii_lowercase().ends_with(".typ") {
                return Err(PluginError::ManifestInvalid(format!(
                    "template '{}' entry '{}' must end with '.typ'",
                    tpl.id, tpl.entry
                )));
            }
        }
        for font_dir in &self.font_dirs {
            validate_relative_entry(font_dir, "font_dirs")?;
        }
        if self.has_capability(PluginCapability::TrainingPack)
            && self.skill_trees.is_empty()
            && self.achievement_packs.is_empty()
            && self.problem_sheets.is_empty()
        {
            return Err(PluginError::ManifestInvalid(
                "training_pack capability requires at least one [[skill_trees]], [[achievement_packs]], or [[problem_sheets]] entry".into(),
            ));
        }
        let mut seen_tree_ids = std::collections::HashSet::new();
        for st in &self.skill_trees {
            validate_plugin_id(&st.id)?;
            if !seen_tree_ids.insert(st.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate skill tree id '{}' in plugin '{}'",
                    st.id, self.id
                )));
            }
            if st.name.resolve("en").trim().is_empty() {
                return Err(PluginError::ManifestInvalid(format!(
                    "skill tree '{}' name cannot be empty",
                    st.id
                )));
            }
            validate_relative_entry(&st.entry, "skill_trees[].entry")?;
            if !st.entry.to_ascii_lowercase().ends_with(".toml") {
                return Err(PluginError::ManifestInvalid(format!(
                    "skill tree '{}' entry '{}' must end with '.toml'",
                    st.id, st.entry
                )));
            }
        }
        let mut seen_pack_ids = std::collections::HashSet::new();
        for ap in &self.achievement_packs {
            validate_plugin_id(&ap.id)?;
            if !seen_pack_ids.insert(ap.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate achievement pack id '{}' in plugin '{}'",
                    ap.id, self.id
                )));
            }
            if ap.name.resolve("en").trim().is_empty() {
                return Err(PluginError::ManifestInvalid(format!(
                    "achievement pack '{}' name cannot be empty",
                    ap.id
                )));
            }
            validate_relative_entry(&ap.entry, "achievement_packs[].entry")?;
            if !ap.entry.to_ascii_lowercase().ends_with(".toml") {
                return Err(PluginError::ManifestInvalid(format!(
                    "achievement pack '{}' entry '{}' must end with '.toml'",
                    ap.id, ap.entry
                )));
            }
        }
        let mut seen_sheet_ids = std::collections::HashSet::new();
        for ps in &self.problem_sheets {
            if !xcpc_domain::is_valid_sheet_id(&ps.id) {
                return Err(PluginError::ManifestInvalid(format!(
                    "problem sheet id '{}' must match ^[a-z0-9][a-z0-9:_-]{{0,63}}$",
                    ps.id
                )));
            }
            if !seen_sheet_ids.insert(ps.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate problem sheet id '{}' in plugin '{}'",
                    ps.id, self.id
                )));
            }
            validate_relative_entry(&ps.entry, "problem_sheets[].entry")?;
            if !ps.entry.to_ascii_lowercase().ends_with(".toml") {
                return Err(PluginError::ManifestInvalid(format!(
                    "problem sheet '{}' entry '{}' must end with '.toml'",
                    ps.id, ps.entry
                )));
            }
        }
        if self.has_capability(PluginCapability::InfoSource)
            && self.nav_packs.is_empty()
            && self.declarative_feeds.is_empty()
            && self.info_feeds.is_empty()
            && self.board_sources.is_empty()
            && !self.nav_dynamic.unwrap_or(false)
        {
            return Err(PluginError::ManifestInvalid(
                "info_source capability requires at least one [[nav_packs]], [[declarative_feeds]], [[info_feeds]], [[board_sources]], or nav_dynamic = true".into(),
            ));
        }
        if !self.board_sources.is_empty() && !self.has_capability(PluginCapability::InfoSource) {
            return Err(PluginError::ManifestInvalid(
                "[[board_sources]] requires the 'info_source' capability".into(),
            ));
        }
        if self.has_capability(PluginCapability::KnowledgePack) && self.knowledge_packs.is_empty() {
            return Err(PluginError::ManifestInvalid(
                "knowledge_pack capability requires at least one [[knowledge_packs]] entry".into(),
            ));
        }
        if !self.knowledge_packs.is_empty() && !self.has_capability(PluginCapability::KnowledgePack)
        {
            return Err(PluginError::ManifestInvalid(
                "[[knowledge_packs]] requires the 'knowledge_pack' capability".into(),
            ));
        }
        let mut seen_kp_ids = std::collections::HashSet::new();
        for kp in &self.knowledge_packs {
            validate_plugin_id(&kp.id)?;
            if !seen_kp_ids.insert(kp.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate knowledge_pack id '{}' in plugin '{}'",
                    kp.id, self.id
                )));
            }
            if kp.name.resolve("en").trim().is_empty() {
                return Err(PluginError::ManifestInvalid(format!(
                    "knowledge_pack '{}' name cannot be empty",
                    kp.id
                )));
            }
            if kp.path.contains('\\') {
                return Err(PluginError::ManifestInvalid(format!(
                    "manifest.knowledge_packs[].path '{}' cannot contain backslashes",
                    kp.path
                )));
            }
            validate_relative_entry(&kp.path, "knowledge_packs[].path")?;
            if let Some(ref license) = kp.license {
                crate::knowledge::validate_knowledge_pack_license(
                    license,
                    &format!("knowledge_packs['{}'].license", kp.id),
                )?;
            }
            if let Some(ref repo) = kp.upstream_repo {
                let trimmed = repo.trim();
                let parsed = url::Url::parse(trimmed).map_err(|e| {
                    PluginError::ManifestInvalid(format!(
                        "invalid knowledge_packs['{}'].upstream_repo URL '{repo}': {e}",
                        kp.id
                    ))
                })?;
                if !matches!(parsed.scheme(), "http" | "https") {
                    return Err(PluginError::ManifestInvalid(format!(
                        "knowledge_packs['{}'].upstream_repo '{repo}' must use http or https",
                        kp.id
                    )));
                }
            }
        }
        let mut seen_nav_pack_ids = std::collections::HashSet::new();
        for np in &self.nav_packs {
            validate_plugin_id(&np.id)?;
            if !seen_nav_pack_ids.insert(np.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate nav_pack id '{}' in plugin '{}'",
                    np.id, self.id
                )));
            }
            if np.name.resolve("en").trim().is_empty() {
                return Err(PluginError::ManifestInvalid(format!(
                    "nav_pack '{}' name cannot be empty",
                    np.id
                )));
            }
            validate_relative_entry(&np.entry, "nav_packs[].entry")?;
            let lower = np.entry.to_ascii_lowercase();
            if !lower.ends_with(".toml") && !lower.ends_with(".json") {
                return Err(PluginError::ManifestInvalid(format!(
                    "nav_pack '{}' entry '{}' must end with '.toml' or '.json'",
                    np.id, np.entry
                )));
            }
        }
        let mut seen_decl_feed_ids = std::collections::HashSet::new();
        for df in &self.declarative_feeds {
            validate_plugin_id(&df.id)?;
            if !seen_decl_feed_ids.insert(df.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate declarative_feed id '{}' in plugin '{}'",
                    df.id, self.id
                )));
            }
            if df.name.resolve("en").trim().is_empty() {
                return Err(PluginError::ManifestInvalid(format!(
                    "declarative_feed '{}' name cannot be empty",
                    df.id
                )));
            }
            validate_relative_entry(&df.entry, "declarative_feeds[].entry")?;
            let lower = df.entry.to_ascii_lowercase();
            if !lower.ends_with(".toml") && !lower.ends_with(".json") {
                return Err(PluginError::ManifestInvalid(format!(
                    "declarative_feed '{}' entry '{}' must end with '.toml' or '.json'",
                    df.id, df.entry
                )));
            }
        }
        let mut seen_info_feed_ids = std::collections::HashSet::new();
        for feed in &self.info_feeds {
            validate_plugin_id(&feed.id)?;
            if !seen_info_feed_ids.insert(feed.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate info_feed id '{}' in plugin '{}'",
                    feed.id, self.id
                )));
            }
            if feed.name.resolve("en").trim().is_empty() {
                return Err(PluginError::ManifestInvalid(format!(
                    "info_feed '{}' name cannot be empty",
                    feed.id
                )));
            }
            if feed.ttl_seconds == Some(0) {
                return Err(PluginError::ManifestInvalid(format!(
                    "info_feed '{}' ttl_seconds must be greater than 0",
                    feed.id
                )));
            }
        }
        let mut seen_board_source_ids = std::collections::HashSet::new();
        for bs in &self.board_sources {
            validate_plugin_id(&bs.id)?;
            if !seen_board_source_ids.insert(bs.id.as_str()) {
                return Err(PluginError::ManifestInvalid(format!(
                    "duplicate board_source id '{}' in plugin '{}'",
                    bs.id, self.id
                )));
            }
            if bs.name.resolve("en").trim().is_empty() {
                return Err(PluginError::ManifestInvalid(format!(
                    "board_source '{}' name cannot be empty",
                    bs.id
                )));
            }
        }
        if let Some(ref diff) = self.difficulty {
            validate_difficulty_spec(diff)?;
        }
        if let Some(ref rating) = self.rating {
            validate_rating_spec(rating)?;
        }
        if let Some(ref oj) = self.oj {
            if let Some(ref prefix) = oj.slug_prefix {
                validate_slug_prefix(prefix)?;
            }
            if let Some(ref wl) = oj.web_login {
                let parsed = url::Url::parse(&wl.login_url).map_err(|e| {
                    PluginError::ManifestInvalid(format!("invalid oj.web_login.login_url: {e}"))
                })?;
                if parsed.scheme() != "http" && parsed.scheme() != "https" {
                    return Err(PluginError::ManifestInvalid(
                        "oj.web_login.login_url must use http or https".into(),
                    ));
                }
                let host = parsed.host_str().unwrap_or("");
                if !self.is_domain_allowed(host) {
                    return Err(PluginError::ManifestInvalid(format!(
                        "oj.web_login.login_url host '{host}' is not allowed by permissions.domains"
                    )));
                }
                if let Some(ref origin) = wl.origin {
                    let op = url::Url::parse(origin).map_err(|e| {
                        PluginError::ManifestInvalid(format!("invalid oj.web_login.origin: {e}"))
                    })?;
                    if op.scheme() != "http" && op.scheme() != "https" {
                        return Err(PluginError::ManifestInvalid(
                            "oj.web_login.origin must use http or https".into(),
                        ));
                    }
                    let ohost = op.host_str().unwrap_or("");
                    if !self.is_domain_allowed(ohost) {
                        return Err(PluginError::ManifestInvalid(format!(
                            "oj.web_login.origin host '{ohost}' is not allowed by permissions.domains"
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// Returns the effective account/contest rating color scale for this plugin:
    /// explicit `[rating]` when declared, otherwise projected from `[difficulty]`
    /// when `[difficulty].kind == "rating"`.
    pub fn effective_rating_spec(&self) -> Option<RatingSpec> {
        if let Some(ref rating) = self.rating {
            return Some(rating.clone());
        }
        let diff = self.difficulty.as_ref()?;
        if diff.kind != DifficultyKind::Rating {
            return None;
        }
        let tiers = diff
            .tiers
            .iter()
            .filter_map(|t| {
                Some(RatingTierSpec {
                    min: t.min?,
                    label: t.label.clone(),
                    label_en: t.label_en.clone(),
                    color: t.color.clone(),
                })
            })
            .collect();
        Some(RatingSpec { tiers })
    }

    /// Returns the exported OJ metadata projection for downstream consumers (`xcpc-sync`,
    /// `xcpc-app`, desktop UI).
    pub fn oj_metadata(&self) -> OjPluginMetadata {
        OjPluginMetadata {
            plugin_id: self.id.clone(),
            name: self.name.clone(),
            difficulty: self.difficulty.clone(),
            rating: self.effective_rating_spec(),
            oj: self.oj.clone(),
        }
    }

    pub fn has_capability(&self, cap: PluginCapability) -> bool {
        self.capabilities.contains(&cap)
    }

    /// Info segments this plugin fills, in `nav` / `feed` / `board` order (empty unless it
    /// declares the `info_source` capability).
    pub fn provides(&self) -> Vec<InfoProvides> {
        if !self.has_capability(PluginCapability::InfoSource) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if !self.nav_packs.is_empty() || self.nav_dynamic.unwrap_or(false) {
            out.push(InfoProvides::Nav);
        }
        if !self.info_feeds.is_empty() || !self.declarative_feeds.is_empty() {
            out.push(InfoProvides::Feed);
        }
        if !self.board_sources.is_empty() {
            out.push(InfoProvides::Board);
        }
        out
    }

    pub fn permission_summary(&self) -> PluginPermissionSummary {
        PluginPermissionSummary {
            plugin_id: self.id.clone(),
            domains: self.permissions.domains.clone(),
            credentials: self.credentials.iter().map(|c| c.key.clone()).collect(),
            workspace_read: self.permissions.workspace_read,
            workspace_write: self.permissions.workspace_write,
        }
    }

    pub fn requires_trust(&self) -> bool {
        requires_trust(self)
    }

    pub fn is_domain_allowed(&self, host: &str) -> bool {
        is_domain_allowed(&self.permissions.domains, host)
    }
}

/// Returns `true` if a non-builtin plugin with this manifest declares any sensitive permission
/// (network domains, credentials, workspace read, or workspace write access) and therefore
/// requires explicit user trust.
pub fn requires_trust(manifest: &PluginManifest) -> bool {
    !manifest.permissions.domains.is_empty()
        || !manifest.credentials.is_empty()
        || manifest.permissions.workspace_read
        || manifest.permissions.workspace_write
}

pub fn validate_plugin_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 64 {
        return Err(PluginError::ManifestInvalid(format!(
            "plugin id '{id}' must be 1..=64 chars"
        )));
    }
    let mut chars = id.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(PluginError::ManifestInvalid(format!(
            "plugin id '{id}' must start with lowercase ascii letter or digit"
        )));
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
        return Err(PluginError::ManifestInvalid(format!(
            "plugin id '{id}' may only contain lowercase ascii letters, digits, '-' or '_'"
        )));
    }
    Ok(())
}

fn validate_color_hex(color: &str, field: &str) -> Result<()> {
    let trimmed = color.trim();
    let hex = trimmed.strip_prefix('#').ok_or_else(|| {
        PluginError::ManifestInvalid(format!(
            "manifest.{field} color '{color}' must be a hex color like '#3498db'"
        ))
    })?;
    if !matches!(hex.len(), 3 | 6 | 8) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(PluginError::ManifestInvalid(format!(
            "manifest.{field} color '{color}' must be a 3, 6, or 8 digit hex color"
        )));
    }
    Ok(())
}

fn validate_difficulty_spec(diff: &DifficultySpec) -> Result<()> {
    if diff.tiers.is_empty() {
        return Err(PluginError::ManifestInvalid(
            "manifest.difficulty.tiers cannot be empty".into(),
        ));
    }
    match diff.kind {
        DifficultyKind::Rating => {
            let mut prev_min: Option<i64> = None;
            for (idx, tier) in diff.tiers.iter().enumerate() {
                let Some(min) = tier.min else {
                    return Err(PluginError::ManifestInvalid(format!(
                        "manifest.difficulty.tiers[{idx}] requires 'min' when kind = \"rating\""
                    )));
                };
                if let Some(prev) = prev_min
                    && min <= prev
                {
                    return Err(PluginError::ManifestInvalid(format!(
                        "manifest.difficulty.tiers[{idx}].min ({min}) must be strictly greater than previous min ({prev})"
                    )));
                }
                prev_min = Some(min);
                if tier.label.trim().is_empty() {
                    return Err(PluginError::ManifestInvalid(format!(
                        "manifest.difficulty.tiers[{idx}].label cannot be empty"
                    )));
                }
                validate_color_hex(&tier.color, &format!("difficulty.tiers[{idx}]"))?;
            }
        }
        DifficultyKind::Tiers => {
            let mut seen_values = std::collections::HashSet::new();
            for (idx, tier) in diff.tiers.iter().enumerate() {
                let Some(value) = tier.value else {
                    return Err(PluginError::ManifestInvalid(format!(
                        "manifest.difficulty.tiers[{idx}] requires 'value' when kind = \"tiers\""
                    )));
                };
                if !seen_values.insert(value) {
                    return Err(PluginError::ManifestInvalid(format!(
                        "manifest.difficulty.tiers[{idx}] has duplicate value '{value}'"
                    )));
                }
                if tier.label.trim().is_empty() {
                    return Err(PluginError::ManifestInvalid(format!(
                        "manifest.difficulty.tiers[{idx}].label cannot be empty"
                    )));
                }
                validate_color_hex(&tier.color, &format!("difficulty.tiers[{idx}]"))?;
            }
        }
    }
    Ok(())
}

fn validate_rating_spec(rating: &RatingSpec) -> Result<()> {
    if rating.tiers.is_empty() {
        return Err(PluginError::ManifestInvalid(
            "manifest.rating.tiers cannot be empty".into(),
        ));
    }
    let mut prev_min: Option<i64> = None;
    for (idx, tier) in rating.tiers.iter().enumerate() {
        if let Some(prev) = prev_min
            && tier.min <= prev
        {
            return Err(PluginError::ManifestInvalid(format!(
                "manifest.rating.tiers[{idx}].min ({}) must be strictly greater than previous min ({prev})",
                tier.min
            )));
        }
        prev_min = Some(tier.min);
        if tier.label.trim().is_empty() {
            return Err(PluginError::ManifestInvalid(format!(
                "manifest.rating.tiers[{idx}].label cannot be empty"
            )));
        }
        validate_color_hex(&tier.color, &format!("rating.tiers[{idx}]"))?;
    }
    Ok(())
}

fn validate_slug_prefix(prefix: &str) -> Result<()> {
    let trimmed = prefix.trim();
    if trimmed.is_empty() || trimmed.len() > 16 {
        return Err(PluginError::ManifestInvalid(format!(
            "manifest.oj.slug_prefix '{prefix}' must be 1..=16 chars"
        )));
    }
    let mut chars = trimmed.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(PluginError::ManifestInvalid(format!(
            "manifest.oj.slug_prefix '{prefix}' must start with lowercase ascii letter or digit"
        )));
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err(PluginError::ManifestInvalid(format!(
            "manifest.oj.slug_prefix '{prefix}' may only contain lowercase ascii letters, digits, or '-'"
        )));
    }
    Ok(())
}

fn validate_relative_entry(entry: &str, field: &str) -> Result<()> {
    let p = Path::new(entry);
    if entry.trim().is_empty() || p.is_absolute() {
        return Err(PluginError::ManifestInvalid(format!(
            "manifest.{field} must be a non-empty relative path"
        )));
    }
    for comp in p.components() {
        if matches!(
            comp,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return Err(PluginError::ManifestInvalid(format!(
                "manifest.{field} '{entry}' cannot escape plugin directory"
            )));
        }
    }
    Ok(())
}

/// Checks whether `host` matches any rule in `allowed_domains`.
/// Supports exact host match (case-insensitive) and wildcard prefix `*.example.com`.
pub fn is_domain_allowed(allowed_domains: &[String], host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    for rule in allowed_domains {
        let rule = rule.trim().trim_end_matches('.').to_ascii_lowercase();
        if rule.is_empty() || rule == "*" || rule == "*." {
            continue;
        }
        if let Some(suffix) = rule.strip_prefix("*.") {
            if !suffix.is_empty()
                && host.len() > suffix.len() + 1
                && host.ends_with(suffix)
                && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
            {
                return true;
            }
        } else if host == rule {
            return true;
        }
    }
    false
}
