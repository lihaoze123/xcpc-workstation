use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use xcpc_storage::write_atomic_ensuring_parent;

use crate::archive::{
    extract_zip_safe, locate_extracted_plugin_root, sha256_hex, validate_plugin_package_limits,
};
use crate::builtin::{BUILTIN_PLUGINS, find_builtin};
use crate::error::{PluginError, Result};
use crate::kv::KvStore;
use crate::manifest::{PluginManifest, requires_trust, validate_plugin_id};
use crate::safe_fs::{copy_dir_recursive, read_plugin_file_safe};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginOrigin {
    Builtin,
    LocalOverride,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub origin: PluginOrigin,
    pub enabled: bool,
    #[serde(default)]
    pub pending_trust: bool,
    #[serde(default)]
    pub overrides_builtin: bool,
    #[serde(default)]
    pub has_network: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_dir: Option<PathBuf>,
    #[serde(default)]
    pub is_linked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_target: Option<PathBuf>,
    #[serde(default)]
    pub web_logged_in: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLinkEntry {
    pub id: String,
    pub target: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PluginLinksFile {
    #[serde(default)]
    links: Vec<PluginLinkEntry>,
}

#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub info: InstalledPlugin,
    pub entry_source: String,
    pub ui_source: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LoadedPluginUiHtml {
    pub plugin_id: String,
    pub html: String,
    pub manifest: PluginManifest,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct TrustedPermissions {
    #[serde(default)]
    domains: Vec<String>,
    #[serde(default)]
    credentials: Vec<String>,
    #[serde(default)]
    workspace_read: bool,
    #[serde(default)]
    workspace_write: bool,
}

impl TrustedPermissions {
    fn from_manifest(manifest: &PluginManifest) -> Self {
        let mut domains: Vec<String> = manifest
            .permissions
            .domains
            .iter()
            .map(|d| d.trim().to_ascii_lowercase())
            .filter(|d| !d.is_empty())
            .collect();
        domains.sort();
        domains.dedup();

        let mut credentials: Vec<String> = manifest
            .credentials
            .iter()
            .map(|c| c.key.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect();
        credentials.sort();
        credentials.dedup();

        Self {
            domains,
            credentials,
            workspace_read: manifest.permissions.workspace_read,
            workspace_write: manifest.permissions.workspace_write,
        }
    }

    fn covers(&self, manifest: &PluginManifest) -> bool {
        if manifest.permissions.workspace_read && !self.workspace_read {
            return false;
        }
        if manifest.permissions.workspace_write && !self.workspace_write {
            return false;
        }
        for d in &manifest.permissions.domains {
            let norm = d.trim().to_ascii_lowercase();
            if !norm.is_empty() && !self.domains.iter().any(|td| td == &norm) {
                return false;
            }
        }
        for c in &manifest.credentials {
            let key = c.key.trim();
            if !key.is_empty() && !self.credentials.iter().any(|tk| tk == key) {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PluginStateEntry {
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    pending_trust: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trusted_permissions: Option<TrustedPermissions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
    #[serde(default)]
    web_logged_in: bool,
}

impl Default for PluginStateEntry {
    fn default() -> Self {
        Self {
            enabled: true,
            pending_trust: false,
            trusted_permissions: None,
            source_repo: None,
            last_error: None,
            web_logged_in: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PluginsStateFile {
    #[serde(default)]
    plugins: BTreeMap<String, PluginStateEntry>,
}

pub struct PluginManager {
    data_dir: PathBuf,
}

impl PluginManager {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn plugins_dir(&self) -> PathBuf {
        self.data_dir.join("plugins")
    }

    fn state_path(&self) -> PathBuf {
        self.data_dir.join("plugins_state.json")
    }

    pub(crate) fn repos_path(&self) -> PathBuf {
        self.data_dir.join("plugin_repos.json")
    }

    pub fn links_path(&self) -> PathBuf {
        self.data_dir.join("plugin_links.json")
    }

    pub fn list_links(&self) -> Result<Vec<PluginLinkEntry>> {
        let path = self.links_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(path)?;
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        let file: PluginLinksFile = serde_json::from_str(&raw)?;
        Ok(file.links)
    }

    fn save_links(&self, links: &[PluginLinkEntry]) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&PluginLinksFile {
            links: links.to_vec(),
        })?;
        write_atomic_ensuring_parent(&self.links_path(), &bytes).map_err(Into::into)
    }

    fn load_state(&self) -> Result<PluginsStateFile> {
        let path = self.state_path();
        if !path.exists() {
            return Ok(PluginsStateFile::default());
        }
        let raw = std::fs::read_to_string(path)?;
        if raw.trim().is_empty() {
            return Ok(PluginsStateFile::default());
        }
        Ok(serde_json::from_str(&raw)?)
    }

    fn save_state(&self, state: &PluginsStateFile) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(state)?;
        write_atomic_ensuring_parent(&self.state_path(), &bytes).map_err(Into::into)
    }

    /// Resolves a candidate directory inside `<dataDir>/plugins/` enforcing the symlink security model:
    /// - Regular directories must canonicalize inside `<dataDir>/plugins/`.
    /// - Symlinks are allowed ONLY when `(dir_name, canonical_target)` is explicitly registered in `plugin_links.json`.
    fn validate_plugin_root(
        &self,
        entry_path: &Path,
        dir_name: &str,
        canonical_plugins_dir: &Path,
        links: &[PluginLinkEntry],
    ) -> Result<Option<(PathBuf, bool, Option<PathBuf>)>> {
        let meta = match std::fs::symlink_metadata(entry_path) {
            Ok(m) => m,
            Err(_) => return Ok(None),
        };
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            let Some(reg) = links.iter().find(|l| l.id == dir_name) else {
                // Unregistered symlink is strictly rejected.
                return Err(PluginError::SymlinkEscape(format!(
                    "unregistered symlink plugin '{}'",
                    entry_path.display()
                )));
            };
            let canonical_entry = std::fs::canonicalize(entry_path).map_err(|e| {
                PluginError::InvalidPackage(format!(
                    "broken plugin symlink '{}': {e}",
                    entry_path.display()
                ))
            })?;
            let canonical_registered = std::fs::canonicalize(&reg.target).map_err(|e| {
                PluginError::InvalidPackage(format!(
                    "broken registered plugin link target '{}': {e}",
                    reg.target
                ))
            })?;
            if canonical_entry != canonical_registered || !canonical_entry.is_dir() {
                return Err(PluginError::SymlinkEscape(format!(
                    "symlink '{}' does not match registered target '{}'",
                    entry_path.display(),
                    reg.target
                )));
            }
            Ok(Some((canonical_entry.clone(), true, Some(canonical_entry))))
        } else if meta.is_dir() {
            let canonical_entry = std::fs::canonicalize(entry_path)?;
            if !canonical_entry.starts_with(canonical_plugins_dir) {
                return Err(PluginError::SymlinkEscape(format!(
                    "plugin directory '{}' escapes plugins root",
                    entry_path.display()
                )));
            }
            Ok(Some((canonical_entry, false, None)))
        } else {
            Ok(None)
        }
    }

    fn compute_pending_trust(
        manifest: &PluginManifest,
        origin: PluginOrigin,
        st: Option<&PluginStateEntry>,
    ) -> bool {
        if matches!(origin, PluginOrigin::Builtin) || !requires_trust(manifest) {
            return false;
        }
        match st {
            Some(entry) if !entry.pending_trust => !entry
                .trusted_permissions
                .as_ref()
                .is_some_and(|tp| tp.covers(manifest)),
            _ => true,
        }
    }

    fn record_install_trust_state(
        &self,
        manifest: &PluginManifest,
        source_repo: Option<&str>,
    ) -> Result<()> {
        let mut state = self.load_state()?;
        let entry = state.plugins.entry(manifest.id.clone()).or_default();
        let source_changed = entry.source_repo.as_deref() != source_repo;
        entry.source_repo = source_repo.map(str::to_string);
        if requires_trust(manifest) {
            let already_trusted = !source_changed
                && !entry.pending_trust
                && entry
                    .trusted_permissions
                    .as_ref()
                    .is_some_and(|tp| tp.covers(manifest));
            if !already_trusted {
                entry.pending_trust = true;
                entry.trusted_permissions = None;
            }
        } else {
            entry.pending_trust = false;
            if source_changed {
                entry.trusted_permissions = None;
            }
        }
        self.save_state(&state)
    }

    fn clear_trust_state(&self, id: &str) {
        if let Ok(mut state) = self.load_state()
            && let Some(entry) = state.plugins.get_mut(id)
        {
            entry.pending_trust = false;
            entry.trusted_permissions = None;
            entry.source_repo = None;
            let _ = self.save_state(&state);
        }
    }

    /// Lists all discovered plugins (built-ins + local overrides/installs/registered links, local wins on ID collision).
    pub fn list_plugins(&self) -> Result<Vec<InstalledPlugin>> {
        let state = self.load_state()?;
        let links = self.list_links().unwrap_or_default();
        let mut by_id: BTreeMap<String, InstalledPlugin> = BTreeMap::new();

        for builtin in BUILTIN_PLUGINS {
            let manifest = PluginManifest::from_toml_str(builtin.manifest_toml)?;
            let st = state.plugins.get(&manifest.id);
            let has_network = !manifest.permissions.domains.is_empty();
            by_id.insert(
                manifest.id.clone(),
                InstalledPlugin {
                    manifest,
                    origin: PluginOrigin::Builtin,
                    enabled: st.map(|s| s.enabled).unwrap_or(true),
                    pending_trust: false,
                    overrides_builtin: false,
                    has_network,
                    source_repo: None,
                    last_error: st.and_then(|s| s.last_error.clone()),
                    local_dir: None,
                    is_linked: false,
                    link_target: None,
                    web_logged_in: st.map(|s| s.web_logged_in).unwrap_or(false),
                },
            );
        }

        let plugins_dir = self.plugins_dir();
        if plugins_dir.is_dir() {
            let canonical_plugins_dir = std::fs::canonicalize(&plugins_dir)?;
            for entry in std::fs::read_dir(&plugins_dir)? {
                let entry = entry?;
                let path = entry.path();
                let Some(dir_name) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if dir_name.starts_with('.') {
                    continue;
                }
                let Ok(Some((resolved_root, is_linked, link_target))) =
                    self.validate_plugin_root(&path, &dir_name, &canonical_plugins_dir, &links)
                else {
                    continue;
                };
                let manifest_raw =
                    match read_plugin_file_safe(&resolved_root, "manifest.toml", "manifest") {
                        Ok(raw) => raw,
                        Err(_) => continue,
                    };
                let manifest = match PluginManifest::from_toml_str(&manifest_raw) {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                // For linked plugins, enforce that manifest.id matches the registered symlink name.
                if is_linked && manifest.id != dir_name {
                    continue;
                }
                let origin = if find_builtin(&manifest.id).is_some() {
                    PluginOrigin::LocalOverride
                } else {
                    PluginOrigin::Local
                };
                let st = state.plugins.get(&manifest.id);
                let pending_trust = Self::compute_pending_trust(&manifest, origin, st);
                let overrides_builtin = matches!(origin, PluginOrigin::LocalOverride);
                let has_network = !manifest.permissions.domains.is_empty();
                by_id.insert(
                    manifest.id.clone(),
                    InstalledPlugin {
                        manifest,
                        origin,
                        enabled: st.map(|s| s.enabled).unwrap_or(true),
                        pending_trust,
                        overrides_builtin,
                        has_network,
                        source_repo: st.and_then(|s| s.source_repo.clone()),
                        last_error: st.and_then(|s| s.last_error.clone()),
                        local_dir: Some(resolved_root),
                        is_linked,
                        link_target,
                        web_logged_in: st.map(|s| s.web_logged_in).unwrap_or(false),
                    },
                );
            }
        }

        Ok(by_id.into_values().collect())
    }

    /// Loads a plugin's manifest and JS sources by ID.
    /// Refuses to load any plugin that is pending user trust (`PLUGIN_UNTRUSTED`).
    pub fn load_plugin(&self, id: &str) -> Result<LoadedPlugin> {
        // Explicit check: if `<plugins_dir>/<id>` exists as an unregistered symlink, return a clear security error.
        let direct_path = self.plugins_dir().join(id);
        if let Ok(meta) = std::fs::symlink_metadata(&direct_path)
            && crate::safe_fs::is_symlink_or_reparse_point(&meta)
        {
            let canonical_plugins_dir = std::fs::canonicalize(self.plugins_dir())?;
            let links = self.list_links().unwrap_or_default();
            let _ = self.validate_plugin_root(&direct_path, id, &canonical_plugins_dir, &links)?;
        }

        let plugins = self.list_plugins()?;
        let info = plugins
            .into_iter()
            .find(|p| p.manifest.id == id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;

        if info.pending_trust {
            return Err(PluginError::Untrusted(info.manifest.id));
        }

        if let Some(ref dir) = info.local_dir {
            let entry_source = if info.manifest.requires_script_entry()
                || (!info.manifest.entry.trim().is_empty()
                    && dir.join(&info.manifest.entry).exists())
            {
                read_plugin_file_safe(dir, &info.manifest.entry, "entry")?
            } else {
                String::new()
            };
            let ui_source = match info.manifest.ui_entry {
                Some(ref ui) => Some(read_plugin_file_safe(dir, ui, "ui_entry")?),
                None => None,
            };
            Ok(LoadedPlugin {
                info,
                entry_source,
                ui_source,
            })
        } else if let Some(builtin) = find_builtin(id) {
            Ok(LoadedPlugin {
                info,
                entry_source: builtin.index_js.to_string(),
                ui_source: builtin.ui_js.map(str::to_string),
            })
        } else {
            Err(PluginError::NotFound(id.to_string()))
        }
    }

    /// Loads a plugin's WebView HTML entry (`manifest.ui_entry`) safely from disk.
    /// Enforces `enabled == true` and `pending_trust == false`, and rejects path traversal or symlink escapes.
    pub fn load_plugin_ui_html(&self, id: &str) -> Result<LoadedPluginUiHtml> {
        let direct_path = self.plugins_dir().join(id);
        if let Ok(meta) = std::fs::symlink_metadata(&direct_path)
            && crate::safe_fs::is_symlink_or_reparse_point(&meta)
        {
            let canonical_plugins_dir = std::fs::canonicalize(self.plugins_dir())?;
            let links = self.list_links().unwrap_or_default();
            let _ = self.validate_plugin_root(&direct_path, id, &canonical_plugins_dir, &links)?;
        }

        let plugins = self.list_plugins()?;
        let info = plugins
            .into_iter()
            .find(|p| p.manifest.id == id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;

        if !info.enabled {
            return Err(PluginError::Disabled(info.manifest.id));
        }
        if info.pending_trust {
            return Err(PluginError::Untrusted(info.manifest.id));
        }

        let ui_rel = info.manifest.ui_entry.as_deref().ok_or_else(|| {
            PluginError::InvalidPackage(format!(
                "plugin '{}' does not declare ui_entry",
                info.manifest.id
            ))
        })?;
        let ui_lower = ui_rel.to_ascii_lowercase();
        if !ui_lower.ends_with(".html") && !ui_lower.ends_with(".htm") {
            return Err(PluginError::InvalidPackage(format!(
                "UNSUPPORTED_UI_ENTRY: plugin '{}' uses legacy ui_entry '{}' (expected .html)",
                info.manifest.id, ui_rel
            )));
        }
        let dir = info.local_dir.as_deref().ok_or_else(|| {
            PluginError::InvalidPackage(format!(
                "plugin '{}' has no local directory for ui_entry",
                info.manifest.id
            ))
        })?;

        let html = read_plugin_file_safe(dir, ui_rel, "ui_entry")?;
        Ok(LoadedPluginUiHtml {
            plugin_id: info.manifest.id.clone(),
            html,
            manifest: info.manifest,
        })
    }

    /// Links a local development plugin directory into `<dataDir>/plugins/<id>` and registers it in `plugin_links.json`.
    pub fn link_plugin_dir(&self, dir: &Path) -> Result<InstalledPlugin> {
        if !dir.is_dir() {
            return Err(PluginError::InvalidPackage(format!(
                "plugin directory does not exist: '{}'",
                dir.display()
            )));
        }
        let canonical_target = std::fs::canonicalize(dir)?;
        let manifest_raw = read_plugin_file_safe(&canonical_target, "manifest.toml", "manifest")?;
        let manifest = PluginManifest::from_toml_str(&manifest_raw)?;
        validate_plugin_id(&manifest.id)?;
        // Validate entry files exist and do not escape `canonical_target`.
        if manifest.requires_script_entry()
            || (!manifest.entry.trim().is_empty()
                && canonical_target.join(&manifest.entry).exists())
        {
            let _ = read_plugin_file_safe(&canonical_target, &manifest.entry, "entry")?;
        }
        if let Some(ref ui) = manifest.ui_entry {
            let _ = read_plugin_file_safe(&canonical_target, ui, "ui_entry")?;
        }
        validate_plugin_package_limits(&canonical_target, &manifest)?;

        let plugins_dir = self.plugins_dir();
        std::fs::create_dir_all(&plugins_dir)?;
        let link_path = plugins_dir.join(&manifest.id);

        if let Ok(meta) = std::fs::symlink_metadata(&link_path) {
            if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
                remove_symlink_path(&link_path)?;
            } else {
                return Err(PluginError::InvalidPackage(format!(
                    "plugin '{}' is already installed locally at '{}'; remove it before linking",
                    manifest.id,
                    link_path.display()
                )));
            }
        }

        create_dir_symlink(&canonical_target, &link_path)?;

        let mut links = self.list_links()?;
        links.retain(|l| l.id != manifest.id);
        links.push(PluginLinkEntry {
            id: manifest.id.clone(),
            target: canonical_target.to_string_lossy().to_string(),
        });
        self.save_links(&links)?;
        self.record_install_trust_state(&manifest, None)?;

        let plugins = self.list_plugins()?;
        plugins
            .into_iter()
            .find(|p| p.manifest.id == manifest.id)
            .ok_or(PluginError::NotFound(manifest.id))
    }

    /// Unlinks a registered development plugin symlink without touching the developer's source directory.
    pub fn unlink_plugin(&self, id: &str) -> Result<bool> {
        validate_plugin_id(id)?;
        let mut links = self.list_links()?;
        let before = links.len();
        links.retain(|l| l.id != id);
        let removed_reg = links.len() != before;
        if removed_reg {
            self.save_links(&links)?;
        }

        let link_path = self.plugins_dir().join(id);
        let mut removed_link = false;
        if let Ok(meta) = std::fs::symlink_metadata(&link_path)
            && crate::safe_fs::is_symlink_or_reparse_point(&meta)
        {
            remove_symlink_path(&link_path)?;
            removed_link = true;
        }
        if removed_reg || removed_link {
            self.clear_trust_state(id);
        }
        Ok(removed_reg || removed_link)
    }

    /// Removes a locally installed or linked plugin. Never deletes the target of a symlinked dev plugin.
    pub fn uninstall_plugin(&self, id: &str) -> Result<bool> {
        validate_plugin_id(id)?;
        let path = self.plugins_dir().join(id);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            return self.unlink_plugin(id);
        };
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            return self.unlink_plugin(id);
        }
        if meta.is_dir() {
            std::fs::remove_dir_all(&path)?;
            let mut links = self.list_links().unwrap_or_default();
            let before = links.len();
            links.retain(|l| l.id != id);
            if links.len() != before {
                let _ = self.save_links(&links);
            }
            self.clear_trust_state(id);
            return Ok(true);
        }
        Ok(false)
    }

    pub fn kv_store(&self, plugin_id: &str) -> Result<KvStore> {
        KvStore::open(&self.data_dir, plugin_id)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        // Ensure plugin exists (allow toggling even when pending_trust is true).
        let plugins = self.list_plugins()?;
        if !plugins.iter().any(|p| p.manifest.id == id) {
            return Err(PluginError::NotFound(id.to_string()));
        }
        let mut state = self.load_state()?;
        let entry = state.plugins.entry(id.to_string()).or_default();
        entry.enabled = enabled;
        self.save_state(&state)
    }

    /// Persists whether a plugin has an active desktop WebView login session.
    pub fn set_web_logged_in(&self, id: &str, logged_in: bool) -> Result<()> {
        let mut state = self.load_state()?;
        let entry = state.plugins.entry(id.to_string()).or_default();
        entry.web_logged_in = logged_in;
        self.save_state(&state)
    }

    /// Returns whether a plugin is marked as having an active desktop WebView login session.
    pub fn is_web_logged_in(&self, id: &str) -> bool {
        self.load_state()
            .ok()
            .and_then(|s| s.plugins.get(id).map(|e| e.web_logged_in))
            .unwrap_or(false)
    }

    /// Explicitly marks an installed plugin (and its currently declared sensitive permissions) as trusted.
    pub fn trust_plugin(&self, id: &str) -> Result<()> {
        let plugins = self.list_plugins()?;
        let plugin = plugins
            .into_iter()
            .find(|p| p.manifest.id == id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let mut state = self.load_state()?;
        let entry = state.plugins.entry(id.to_string()).or_default();
        entry.pending_trust = false;
        entry.trusted_permissions = Some(TrustedPermissions::from_manifest(&plugin.manifest));
        self.save_state(&state)
    }

    pub fn record_error(&self, id: &str, err_msg: impl Into<String>) -> Result<()> {
        let mut state = self.load_state()?;
        let entry = state.plugins.entry(id.to_string()).or_default();
        entry.last_error = Some(err_msg.into());
        self.save_state(&state)
    }

    pub fn clear_error(&self, id: &str) -> Result<()> {
        let mut state = self.load_state()?;
        if let Some(entry) = state.plugins.get_mut(id) {
            entry.last_error = None;
            self.save_state(&state)?;
        }
        Ok(())
    }

    /// Exports a built-in plugin's embedded files into `<dataDir>/plugins/<id>/` so users can customize it.
    pub fn export_builtin_copy(&self, id: &str) -> Result<PathBuf> {
        let builtin = find_builtin(id).ok_or_else(|| PluginError::NotFound(id.to_string()))?;
        let dest = self.plugins_dir().join(builtin.id);
        std::fs::create_dir_all(&dest)?;
        write_atomic_ensuring_parent(
            &dest.join("manifest.toml"),
            builtin.manifest_toml.as_bytes(),
        )?;
        write_atomic_ensuring_parent(&dest.join("index.js"), builtin.index_js.as_bytes())?;
        if let Some(ui) = builtin.ui_js {
            write_atomic_ensuring_parent(&dest.join("ui.js"), ui.as_bytes())?;
        }
        // Trust the initial exported copy's built-in permissions; any newly added permissions later will re-trigger trust.
        let _ = self.trust_plugin(builtin.id);
        Ok(dest)
    }

    /// Installs a plugin from a local directory into `<dataDir>/plugins/<id>/`.
    pub fn install_from_dir(&self, src: &Path) -> Result<InstalledPlugin> {
        self.install_from_dir_with_source(src, None)
    }

    fn install_from_dir_with_source(
        &self,
        src: &Path,
        source_repo: Option<&str>,
    ) -> Result<InstalledPlugin> {
        let manifest_path = src.join("manifest.toml");
        if !manifest_path.is_file() {
            return Err(PluginError::InvalidPackage(
                "missing manifest.toml in plugin directory".into(),
            ));
        }
        let manifest = PluginManifest::from_file(&manifest_path)?;
        if manifest.requires_script_entry() {
            let entry_path = src.join(&manifest.entry);
            if !entry_path.is_file() {
                return Err(PluginError::InvalidPackage(format!(
                    "missing entry file '{}'",
                    manifest.entry
                )));
            }
        }
        if let Some(ref ui) = manifest.ui_entry
            && !src.join(ui).is_file()
        {
            return Err(PluginError::InvalidPackage(format!(
                "missing ui_entry file '{ui}'"
            )));
        }
        validate_plugin_package_limits(src, &manifest)?;

        let plugins_dir = self.plugins_dir();
        std::fs::create_dir_all(&plugins_dir)?;
        let dest = plugins_dir.join(&manifest.id);

        let canonical_src = std::fs::canonicalize(src)?;
        if dest.exists()
            && let Ok(canonical_dest) = std::fs::canonicalize(&dest)
            && (canonical_src == canonical_dest || canonical_dest.starts_with(&canonical_src))
        {
            return Err(PluginError::InvalidPackage(
                "source and destination plugin directories overlap".into(),
            ));
        }

        // Stage into a sibling temp directory first so any copy failure (e.g. symlink in `src`)
        // never destroys an existing installed plugin.
        let staging = tempfile::Builder::new()
            .prefix(&format!(".{}.staging-", manifest.id))
            .tempdir_in(&plugins_dir)?;
        copy_dir_recursive(src, staging.path())?;

        let was_symlink = std::fs::symlink_metadata(&dest)
            .map(|m| crate::safe_fs::is_symlink_or_reparse_point(&m))
            .unwrap_or(false);
        if was_symlink {
            let _ = self.unlink_plugin(&manifest.id);
        }

        let backup = if dest.exists() {
            let backup_dir = tempfile::Builder::new()
                .prefix(&format!(".{}.backup-", manifest.id))
                .tempdir_in(&plugins_dir)?;
            let backup_path = backup_dir.keep();
            std::fs::remove_dir(&backup_path)?;
            std::fs::rename(&dest, &backup_path)?;
            Some(backup_path)
        } else {
            None
        };

        let staging_path = staging.keep();
        if let Err(err) = std::fs::rename(&staging_path, &dest) {
            if let Some(ref backup_path) = backup {
                let _ = std::fs::rename(backup_path, &dest);
            }
            let _ = std::fs::remove_dir_all(&staging_path);
            return Err(err.into());
        }
        if let Some(backup_path) = backup {
            let _ = std::fs::remove_dir_all(backup_path);
        }
        self.record_install_trust_state(&manifest, source_repo)?;

        let plugins = self.list_plugins()?;
        plugins
            .into_iter()
            .find(|p| p.manifest.id == manifest.id)
            .ok_or(PluginError::NotFound(manifest.id))
    }

    /// Installs a plugin from a `.zip` file with strict Zip Slip path traversal protection.
    pub fn install_from_zip(&self, zip_path: &Path) -> Result<InstalledPlugin> {
        let bytes = std::fs::read(zip_path)?;
        self.install_from_zip_bytes(&bytes, None)
    }

    /// Installs a plugin from in-memory `.zip` bytes, optionally verifying its SHA-256 hex digest first.
    pub fn install_from_zip_bytes(
        &self,
        zip_bytes: &[u8],
        expected_sha256: Option<&str>,
    ) -> Result<InstalledPlugin> {
        self.install_from_zip_bytes_inner(zip_bytes, expected_sha256, None, None)
    }

    pub(crate) fn install_from_zip_bytes_inner(
        &self,
        zip_bytes: &[u8],
        expected_sha256: Option<&str>,
        expected_id: Option<&str>,
        source_repo: Option<&str>,
    ) -> Result<InstalledPlugin> {
        if let Some(expected) = expected_sha256 {
            let actual = sha256_hex(zip_bytes);
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                return Err(PluginError::ChecksumMismatch {
                    expected: expected.trim().to_ascii_lowercase(),
                    actual,
                });
            }
        }

        let staging = tempfile::tempdir()?;
        extract_zip_safe(zip_bytes, staging.path())?;

        // Locate manifest.toml either at archive root or inside a single top-level directory.
        let plugin_root = locate_extracted_plugin_root(staging.path())?;
        if let Some(expected_id) = expected_id {
            let manifest = PluginManifest::from_file(&plugin_root.join("manifest.toml"))?;
            if manifest.id != expected_id {
                return Err(PluginError::InvalidPackage(format!(
                    "extracted plugin id '{}' does not match repository entry id '{expected_id}'",
                    manifest.id
                )));
            }
        }
        self.install_from_dir_with_source(&plugin_root, source_repo)
    }
}

fn create_dir_symlink(target: &Path, link_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link_path)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;
        match std::os::windows::fs::symlink_dir(target, link_path) {
            Ok(()) => Ok(()),
            Err(err)
                if err.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD)
                    || err.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                junction::create(target, link_path)?;
                Ok(())
            }
            Err(err) => Err(err.into()),
        }
    }
}

fn remove_symlink_path(link_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        std::fs::remove_file(link_path)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        std::fs::remove_dir(link_path).or_else(|_| std::fs::remove_file(link_path))?;
        Ok(())
    }
}
