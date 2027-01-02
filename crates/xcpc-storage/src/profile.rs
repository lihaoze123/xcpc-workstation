//! Portable workspace-level personal configuration under `.xcpc/`:
//!
//! - `.xcpc/profile.toml`: practice layout preferences, appearance/sidebar preferences,
//!   public OJ handles, and declared extensions/repos (strictly excluding machine-local
//!   paths, transient window/session state, and all credentials/API keys).
//! - `.xcpc/info.toml`: user-managed custom info sources (excluding `local_board`) and
//!   custom navigation entries.
//! - `.xcpc/theme.toml`: optional workspace-level theme overrides layered on top of
//!   `<dataDir>/theme.toml`.
//!
//! All write-backs use `toml_edit` so user comments and unknown fields are preserved.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, value};

use crate::{Error, Result, Workspace};

/// Workspace-relative path of the portable personal profile (`.xcpc/profile.toml`).
pub const WORKSPACE_PROFILE_REL_PATH: &str = ".xcpc/profile.toml";

/// Workspace-relative path of portable custom info sources & nav (`.xcpc/info.toml`).
pub const WORKSPACE_INFO_REL_PATH: &str = ".xcpc/info.toml";

/// Workspace-relative path of optional workspace theme overrides (`.xcpc/theme.toml`).
pub const WORKSPACE_THEME_REL_PATH: &str = ".xcpc/theme.toml";

/// Workspace-relative directory for strictly local, gitignored derived caches.
pub const WORKSPACE_CACHE_DIR: &str = ".xcpc/cache";

/// Current schema version for `.xcpc/profile.toml` and `.xcpc/info.toml`.
pub const WORKSPACE_CONFIG_SCHEMA_VERSION: u32 = 1;

/// Starter content written to `.xcpc/profile.toml` for newly created personal/training workspaces.
pub const STARTER_WORKSPACE_PROFILE_TOML: &str = "\
# XCPC Workstation 工作区个人配置（可纳入 Git 跨机同步；不含任何凭据或本机绝对路径）
schema_version = 1
";

/// Starter content written to `.xcpc/info.toml` when first created.
pub const STARTER_WORKSPACE_INFO_TOML: &str = "\
# XCPC Workstation 工作区自定义信息源与个人导航（可纳入 Git 跨机同步）
schema_version = 1
";

fn default_true() -> bool {
    true
}

/// Portable `.xcpc/profile.toml` schema.
///
/// Explicitly excludes machine-local paths (`root_dir`, `editor_command`, `cxx_override`,
/// `library_checker_local_repo_path`, `recent_workspaces`), transient UI state (`window_state`,
/// `split_ratio`, `last_*`, `props_open`, `collapsed_sidebars`, `wiki_recent`, `frecency`,
/// `ai_panel_width`), and all credentials/API keys.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceProfile {
    pub schema_version: Option<u32>,
    pub practice: Option<WorkspacePracticeProfile>,
    pub appearance: Option<WorkspaceAppearanceProfile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub accounts: BTreeMap<String, String>,
    pub extensions: Option<WorkspaceExtensionsProfile>,
}

/// Portable subset of `PracticeConfig` stored under `[practice]` in `.xcpc/profile.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspacePracticeProfile {
    pub path_template_contest: Option<String>,
    pub path_template_single: Option<String>,
    pub path_template_vp: Option<String>,
    pub source_file_template: Option<String>,
    pub companion_enabled: Option<bool>,
    pub companion_ports: Option<Vec<u16>>,
    pub companion_action: Option<String>,
    pub editor_preset: Option<String>,
    pub platform_aliases: Option<BTreeMap<String, String>>,
}

/// Portable appearance & navigation preferences stored under `[appearance]` in `.xcpc/profile.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceAppearanceProfile {
    pub theme_preset: Option<String>,
    pub language: Option<String>,
    pub nav_order: Option<Vec<String>>,
    pub nav_hidden: Option<Vec<String>>,
    pub practice_group_by: Option<String>,
    pub library_group_by: Option<String>,
    pub ai_enabled: Option<bool>,
    pub ai_mode: Option<String>,
}

/// Portable plugin repository & installed extension manifest under `[extensions]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceExtensionsProfile {
    #[serde(default)]
    pub repos: Vec<WorkspaceExtensionRepo>,
    #[serde(default)]
    pub plugins: Vec<WorkspaceExtensionPlugin>,
}

/// One declared plugin repository under `[[extensions.repos]]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceExtensionRepo {
    pub name: String,
    pub url: String,
}

/// One declared extension under `[[extensions.plugins]]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceExtensionPlugin {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Portable `.xcpc/info.toml` schema (user-defined sources + custom navigation).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceInfoConfig {
    pub schema_version: Option<u32>,
    #[serde(default)]
    pub sources: Vec<WorkspaceInfoSource>,
    #[serde(default)]
    pub custom_nav: Vec<WorkspaceCustomNavEntry>,
}

/// One user-declared info source under `[[sources]]` in `.xcpc/info.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceInfoSource {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub ttl_seconds: Option<i64>,
    pub filter: Option<WorkspaceInfoSourceFilter>,
    pub config_json: Option<String>,
}

/// Keyword filter attached to a [`WorkspaceInfoSource`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceInfoSourceFilter {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_keywords: Vec<String>,
}

/// One user-declared navigation item under `[[custom_nav]]` in `.xcpc/info.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceCustomNavEntry {
    pub id: String,
    pub category: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Parses `.xcpc/profile.toml` text into [`WorkspaceProfile`].
pub fn parse_workspace_profile(raw: &str) -> Result<WorkspaceProfile> {
    toml::from_str(raw).map_err(|e| Error::Invalid {
        path: WORKSPACE_PROFILE_REL_PATH.to_owned(),
        message: format!("invalid profile.toml: {e}"),
    })
}

/// Parses `.xcpc/info.toml` text into [`WorkspaceInfoConfig`].
pub fn parse_workspace_info_config(raw: &str) -> Result<WorkspaceInfoConfig> {
    toml::from_str(raw).map_err(|e| Error::Invalid {
        path: WORKSPACE_INFO_REL_PATH.to_owned(),
        message: format!("invalid info.toml: {e}"),
    })
}

/// Renders an updated `.xcpc/profile.toml` using `toml_edit`, preserving existing comments
/// and unknown fields/tables.
pub fn write_workspace_profile_toml(
    existing: Option<&str>,
    profile: &WorkspaceProfile,
) -> Result<String> {
    let base = existing
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(STARTER_WORKSPACE_PROFILE_TOML);
    let mut doc: DocumentMut = base.parse().map_err(|e| Error::Invalid {
        path: WORKSPACE_PROFILE_REL_PATH.to_owned(),
        message: format!("failed to parse existing profile.toml: {e}"),
    })?;

    let version = i64::from(
        profile
            .schema_version
            .filter(|&v| v > 0)
            .unwrap_or(WORKSPACE_CONFIG_SCHEMA_VERSION),
    );
    doc["schema_version"] = value(version);

    if let Some(ref practice) = profile.practice {
        let tbl = ensure_table(doc.as_table_mut(), "practice");
        set_opt_str(
            tbl,
            "path_template_contest",
            practice.path_template_contest.as_deref(),
        );
        set_opt_str(
            tbl,
            "path_template_single",
            practice.path_template_single.as_deref(),
        );
        set_opt_str(
            tbl,
            "path_template_vp",
            practice.path_template_vp.as_deref(),
        );
        set_opt_str(
            tbl,
            "source_file_template",
            practice.source_file_template.as_deref(),
        );
        set_opt_bool(tbl, "companion_enabled", practice.companion_enabled);
        if let Some(ref ports) = practice.companion_ports {
            let mut arr = Array::new();
            for &p in ports {
                arr.push(i64::from(p));
            }
            tbl["companion_ports"] = value(arr);
        }
        set_opt_str(
            tbl,
            "companion_action",
            practice.companion_action.as_deref(),
        );
        set_opt_str(tbl, "editor_preset", practice.editor_preset.as_deref());
        // Strictly remove machine-local keys if they ever appeared in an edited file.
        tbl.remove("root_dir");
        tbl.remove("editor_command");

        if let Some(ref aliases) = practice.platform_aliases {
            let alias_tbl = ensure_table(tbl, "platform_aliases");
            // Replace known entries deterministically while keeping table formatting clean.
            let existing_keys: Vec<String> = alias_tbl.iter().map(|(k, _)| k.to_owned()).collect();
            for k in existing_keys {
                if !aliases.contains_key(&k) {
                    alias_tbl.remove(&k);
                }
            }
            for (k, v) in aliases {
                alias_tbl[k.as_str()] = value(v.as_str());
            }
        }
    }

    if let Some(ref app) = profile.appearance {
        let tbl = ensure_table(doc.as_table_mut(), "appearance");
        set_opt_str(tbl, "theme_preset", app.theme_preset.as_deref());
        set_opt_str(tbl, "language", app.language.as_deref());
        set_opt_str_array(tbl, "nav_order", app.nav_order.as_deref());
        set_opt_str_array(tbl, "nav_hidden", app.nav_hidden.as_deref());
        set_opt_str(tbl, "practice_group_by", app.practice_group_by.as_deref());
        set_opt_str(tbl, "library_group_by", app.library_group_by.as_deref());
        set_opt_bool(tbl, "ai_enabled", app.ai_enabled);
        set_opt_str(tbl, "ai_mode", app.ai_mode.as_deref());
    }

    if !profile.accounts.is_empty() || doc.contains_key("accounts") {
        if profile.accounts.is_empty() {
            doc.remove("accounts");
        } else {
            let tbl = ensure_table(doc.as_table_mut(), "accounts");
            let existing_keys: Vec<String> = tbl.iter().map(|(k, _)| k.to_owned()).collect();
            for k in existing_keys {
                if !profile.accounts.contains_key(&k) {
                    tbl.remove(&k);
                }
            }
            for (k, v) in &profile.accounts {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    tbl[k.as_str()] = value(trimmed);
                }
            }
        }
    }

    if let Some(ref ext) = profile.extensions {
        let tbl = ensure_table(doc.as_table_mut(), "extensions");
        let mut repos_arr = ArrayOfTables::new();
        for repo in &ext.repos {
            let mut item = Table::new();
            item["name"] = value(repo.name.as_str());
            item["url"] = value(repo.url.as_str());
            repos_arr.push(item);
        }
        if repos_arr.is_empty() {
            tbl.remove("repos");
        } else {
            tbl["repos"] = Item::ArrayOfTables(repos_arr);
        }

        let mut plugins_arr = ArrayOfTables::new();
        for plugin in &ext.plugins {
            let mut item = Table::new();
            item["id"] = value(plugin.id.as_str());
            item["enabled"] = value(plugin.enabled);
            plugins_arr.push(item);
        }
        if plugins_arr.is_empty() {
            tbl.remove("plugins");
        } else {
            tbl["plugins"] = Item::ArrayOfTables(plugins_arr);
        }
    }

    let mut out = doc.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// Renders an updated `.xcpc/info.toml` using `toml_edit`, preserving top-level comments
/// and unknown top-level keys/tables.
pub fn write_workspace_info_toml(
    existing: Option<&str>,
    config: &WorkspaceInfoConfig,
) -> Result<String> {
    let base = existing
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(STARTER_WORKSPACE_INFO_TOML);
    let mut doc: DocumentMut = base.parse().map_err(|e| Error::Invalid {
        path: WORKSPACE_INFO_REL_PATH.to_owned(),
        message: format!("failed to parse existing info.toml: {e}"),
    })?;

    let version = i64::from(
        config
            .schema_version
            .filter(|&v| v > 0)
            .unwrap_or(WORKSPACE_CONFIG_SCHEMA_VERSION),
    );
    doc["schema_version"] = value(version);

    let mut sources_arr = ArrayOfTables::new();
    for src in &config.sources {
        // `local_board` points at a machine-local filesystem path and is never portable.
        if src.kind == "local_board" {
            continue;
        }
        let mut item = Table::new();
        item["id"] = value(src.id.as_str());
        item["kind"] = value(src.kind.as_str());
        item["name"] = value(src.name.as_str());
        item["url"] = value(src.url.as_str());
        item["enabled"] = value(src.enabled);
        if let Some(ttl) = src.ttl_seconds {
            item["ttl_seconds"] = value(ttl);
        }
        if let Some(ref filter) = src.filter
            && (!filter.exclude_keywords.is_empty() || !filter.include_keywords.is_empty())
        {
            let mut ft = toml_edit::InlineTable::new();
            if !filter.exclude_keywords.is_empty() {
                ft.insert(
                    "exclude_keywords",
                    string_array(&filter.exclude_keywords).into(),
                );
            }
            if !filter.include_keywords.is_empty() {
                ft.insert(
                    "include_keywords",
                    string_array(&filter.include_keywords).into(),
                );
            }
            item["filter"] = value(ft);
        }
        if let Some(ref cj) = src.config_json
            && !cj.trim().is_empty()
        {
            item["config_json"] = value(cj.as_str());
        }
        sources_arr.push(item);
    }
    if sources_arr.is_empty() {
        doc.remove("sources");
    } else {
        doc["sources"] = Item::ArrayOfTables(sources_arr);
    }

    let mut nav_arr = ArrayOfTables::new();
    for nav in &config.custom_nav {
        let mut item = Table::new();
        item["id"] = value(nav.id.as_str());
        item["category"] = value(nav.category.as_str());
        item["title"] = value(nav.title.as_str());
        item["url"] = value(nav.url.as_str());
        if !nav.description.is_empty() {
            item["description"] = value(nav.description.as_str());
        }
        if !nav.tags.is_empty() {
            item["tags"] = value(string_array(&nav.tags));
        }
        nav_arr.push(item);
    }
    if nav_arr.is_empty() {
        doc.remove("custom_nav");
    } else {
        doc["custom_nav"] = Item::ArrayOfTables(nav_arr);
    }

    let mut out = doc.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// Returns `true` if `<workspace_root>/.gitignore` contains an active rule that ignores
/// the entire `.xcpc/` directory (e.g. `.xcpc`, `.xcpc/`, `/.xcpc`, `/.xcpc/`, `.xcpc/*`),
/// without being negated by a subsequent `!.xcpc/` rule.
pub fn gitignore_ignores_whole_xcpc(workspace_root: &Path) -> bool {
    let Ok(content) = fs::read_to_string(workspace_root.join(".gitignore")) else {
        return false;
    };
    gitignore_text_ignores_whole_xcpc(&content)
}

/// Pure text check backing [`gitignore_ignores_whole_xcpc`].
pub fn gitignore_text_ignores_whole_xcpc(content: &str) -> bool {
    let mut ignored = false;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if matches!(
            line,
            ".xcpc" | ".xcpc/" | "/.xcpc" | "/.xcpc/" | ".xcpc/*" | "/.xcpc/*" | "**/.xcpc/"
        ) {
            ignored = true;
        } else if matches!(
            line,
            "!.xcpc" | "!.xcpc/" | "!/.xcpc" | "!/.xcpc/" | "!.xcpc/*" | "!/.xcpc/*"
        ) {
            ignored = false;
        }
    }
    ignored
}

fn ensure_table<'a>(parent: &'a mut Table, key: &str) -> &'a mut Table {
    if !parent.get(key).is_some_and(Item::is_table) {
        let mut tbl = Table::new();
        tbl.set_implicit(false);
        parent[key] = Item::Table(tbl);
    }
    parent[key].as_table_mut().expect("table just inserted")
}

fn set_opt_str(tbl: &mut Table, key: &str, val: Option<&str>) {
    if let Some(s) = val {
        tbl[key] = value(s);
    }
}

fn set_opt_bool(tbl: &mut Table, key: &str, val: Option<bool>) {
    if let Some(b) = val {
        tbl[key] = value(b);
    }
}

fn set_opt_str_array(tbl: &mut Table, key: &str, vals: Option<&[String]>) {
    if let Some(items) = vals {
        tbl[key] = value(string_array(items));
    }
}

fn string_array(items: &[String]) -> Array {
    let mut arr = Array::new();
    for s in items {
        arr.push(s.as_str());
    }
    arr
}

impl Workspace {
    /// Returns `true` when `.xcpc/profile.toml` or `.xcpc/info.toml` exists in this workspace.
    pub fn has_workspace_profile_files(&self) -> bool {
        self.root.join(WORKSPACE_PROFILE_REL_PATH).is_file()
            || self.root.join(WORKSPACE_INFO_REL_PATH).is_file()
    }

    /// Reads `.xcpc/profile.toml`, returning `Ok(None)` if absent.
    pub fn read_workspace_profile(&self) -> Result<Option<WorkspaceProfile>> {
        let raw = match self.read_text(WORKSPACE_PROFILE_REL_PATH) {
            Ok(t) => t,
            Err(Error::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        parse_workspace_profile(&raw).map(Some)
    }

    fn write_workspace_profile_unlocked(&self, profile: &WorkspaceProfile) -> Result<()> {
        let existing = self.read_text(WORKSPACE_PROFILE_REL_PATH).ok();
        let rendered = write_workspace_profile_toml(existing.as_deref(), profile)?;
        self.write(WORKSPACE_PROFILE_REL_PATH, rendered.as_bytes())
    }

    /// Atomically writes `.xcpc/profile.toml` via `toml_edit`, preserving comments and unknown fields.
    pub fn write_workspace_profile(&self, profile: &WorkspaceProfile) -> Result<()> {
        self.check_writable(WORKSPACE_PROFILE_REL_PATH)?;
        let _lock = self.lock_scope("workspace-profile")?;
        self.write_workspace_profile_unlocked(profile)
    }

    /// Atomically reads, mutates, and writes `.xcpc/profile.toml` under the
    /// `workspace-profile` workspace lock (refused when read-only).
    ///
    /// If `mutate` returns `Err(err)`, no write occurs and `Ok(Err(err))` is returned.
    pub fn update_workspace_profile<T, E, F>(
        &self,
        mutate: F,
    ) -> Result<std::result::Result<(WorkspaceProfile, T), E>>
    where
        F: FnOnce(&mut WorkspaceProfile) -> std::result::Result<T, E>,
    {
        self.check_writable(WORKSPACE_PROFILE_REL_PATH)?;
        let _lock = self.lock_scope("workspace-profile")?;
        let mut profile = self.read_workspace_profile()?.unwrap_or_default();
        match mutate(&mut profile) {
            Ok(extra) => {
                self.write_workspace_profile_unlocked(&profile)?;
                Ok(Ok((profile, extra)))
            }
            Err(err) => Ok(Err(err)),
        }
    }

    /// Reads `.xcpc/info.toml`, returning `Ok(None)` if absent.
    pub fn read_workspace_info_config(&self) -> Result<Option<WorkspaceInfoConfig>> {
        let raw = match self.read_text(WORKSPACE_INFO_REL_PATH) {
            Ok(t) => t,
            Err(Error::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        parse_workspace_info_config(&raw).map(Some)
    }

    fn write_workspace_info_config_unlocked(&self, config: &WorkspaceInfoConfig) -> Result<()> {
        let existing = self.read_text(WORKSPACE_INFO_REL_PATH).ok();
        let rendered = write_workspace_info_toml(existing.as_deref(), config)?;
        self.write(WORKSPACE_INFO_REL_PATH, rendered.as_bytes())
    }

    /// Atomically writes `.xcpc/info.toml` via `toml_edit`, preserving comments and unknown fields.
    pub fn write_workspace_info_config(&self, config: &WorkspaceInfoConfig) -> Result<()> {
        self.check_writable(WORKSPACE_INFO_REL_PATH)?;
        let _lock = self.lock_scope("workspace-info")?;
        self.write_workspace_info_config_unlocked(config)
    }

    /// Returns the absolute path `<workspace>/.xcpc/theme.toml` (may or may not exist).
    pub fn workspace_theme_path(&self) -> PathBuf {
        self.root.join(WORKSPACE_THEME_REL_PATH)
    }

    /// Returns `true` if the workspace's `.gitignore` ignores the entire `.xcpc/` directory.
    pub fn gitignore_ignores_whole_xcpc(&self) -> bool {
        gitignore_ignores_whole_xcpc(&self.root)
    }
}
