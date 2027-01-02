use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use xcpc_storage::write_atomic_ensuring_parent;

use crate::error::{PluginError, Result};
use crate::http::{HttpClient, HttpRequest, validate_repo_url};
use crate::manager::{InstalledPlugin, PluginManager};
use crate::manifest::{
    InfoProvides, PluginCapability, PluginPermissionSummary, validate_plugin_id,
};

pub const OFFICIAL_PLUGIN_REPO_URL: &str =
    "https://github.com/lihaoze123/xcpc-plugins/releases/download/official-latest/index.json";
pub const LEGACY_OFFICIAL_PLUGIN_REPO_URL: &str =
    "https://raw.githubusercontent.com/lihaoze123/xcpc-plugins/main/index.json";
/// Default China-accessible mirror proxy prefix for the official GitHub plugin repository.
pub const OFFICIAL_PLUGIN_REPO_MIRROR_URL: &str = "https://ghfast.top/";
pub const OFFICIAL_PLUGIN_REPO_MIRROR_ENV: &str = "XCPC_OFFICIAL_PLUGIN_REPO_MIRROR";
pub const OFFICIAL_PLUGIN_REPO_NAME: &str = "XCPC Official";
pub const OFFICIAL_PLUGIN_REPO_ENV: &str = "XCPC_OFFICIAL_PLUGIN_REPO";

/// Returns the effective official plugin repository URL, honoring `XCPC_OFFICIAL_PLUGIN_REPO` if set.
pub fn official_repo_url() -> String {
    if let Ok(raw) = std::env::var(OFFICIAL_PLUGIN_REPO_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    OFFICIAL_PLUGIN_REPO_URL.to_string()
}

/// Returns the default official plugin repository mirror URL/prefix, honoring
/// `XCPC_OFFICIAL_PLUGIN_REPO_MIRROR` if set.
pub fn default_official_repo_mirror_url() -> String {
    if let Ok(raw) = std::env::var(OFFICIAL_PLUGIN_REPO_MIRROR_ENV) {
        return raw.trim().to_string();
    }
    OFFICIAL_PLUGIN_REPO_MIRROR_URL.to_string()
}

/// Applies a configured mirror URL or proxy prefix to a GitHub-hosted official repo URL.
///
/// - If `mirror` ends with `.json`, it is used directly when `target_url` ends with `.json`;
///   for `.zip` downloads, if `mirror` embeds `https://github.com/`, the proxy prefix before
///   `https://github.com/` is reused, otherwise the `.json` filename is replaced with the
///   target asset filename.
/// - Otherwise `mirror` is treated as a URL proxy prefix (e.g. `https://ghfast.top/`) and
///   prepended to `https://github.com/...` URLs.
pub fn apply_official_repo_mirror(target_url: &str, mirror: &str) -> Option<String> {
    let target = target_url.trim();
    let mirror = mirror.trim();
    if target.is_empty() || mirror.is_empty() {
        return None;
    }
    if mirror.ends_with(".json") {
        if target.ends_with(".json") {
            return (mirror != target).then(|| mirror.to_string());
        }
        if let Some(pos) = mirror.find("https://github.com/") {
            let prefix = &mirror[..pos];
            if !prefix.is_empty() && target.starts_with("https://github.com/") {
                return Some(format!("{prefix}{target}"));
            }
        }
        if let (Some((mirror_dir, _)), Some((_, file_name))) =
            (mirror.rsplit_once('/'), target.rsplit_once('/'))
            && !file_name.is_empty()
        {
            return Some(format!("{mirror_dir}/{file_name}"));
        }
        return None;
    }
    if target.starts_with("https://github.com/") {
        let prefix = if mirror.ends_with('/') {
            mirror.to_string()
        } else {
            format!("{mirror}/")
        };
        let candidate = format!("{prefix}{target}");
        return (candidate != target).then_some(candidate);
    }
    None
}

/// Configuration and effective state of the official plugin repository mirror (Phase 10.5 §4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficialRepoMirrorConfig {
    /// Explicit user-configured mirror URL or proxy prefix (`None` = use default; `Some("")` = disabled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror_url: Option<String>,
    /// Built-in / env-var default mirror URL or proxy prefix.
    pub default_mirror_url: String,
    /// Effective mirror URL or proxy prefix currently active (`None` when disabled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_mirror_url: Option<String>,
    /// When `true`, try the mirror first and fall back to primary GitHub on failure;
    /// when `false`, try primary GitHub first and fall back to the mirror on failure.
    pub prefer_mirror: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginRepoConfig {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PluginReposFile {
    #[serde(default)]
    repos: Vec<PluginRepoConfig>,
    /// Optional user-configured mirror URL or proxy prefix for the official plugin repo.
    /// `None` uses the default mirror; `Some("")` disables mirror fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    official_mirror: Option<String>,
    /// When `true`, prefer the official repo mirror first and fall back to primary GitHub.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    prefer_official_mirror: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPluginEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub download_url: String,
    pub sha256: String,
    #[serde(default)]
    pub capabilities: Vec<PluginCapability>,
    #[serde(default)]
    pub has_ui: bool,
    #[serde(default)]
    pub official: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<PluginPermissionSummary>,
    /// Info segments an `info_source` entry fills; generated from the manifest by the index builder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<InfoProvides>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoCatalog {
    pub name: String,
    #[serde(default)]
    pub plugins: Vec<RepoPluginEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoFetchError {
    pub repo_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_name: Option<String>,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggregatedRepoPlugin {
    pub repo_url: String,
    pub repo_name: String,
    pub entry: RepoPluginEntry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggregatedRepoCatalog {
    #[serde(default)]
    pub plugins: Vec<AggregatedRepoPlugin>,
    #[serde(default)]
    pub errors: Vec<RepoFetchError>,
}

impl PluginManager {
    // --- Decentralized Repo Subscriptions ---

    fn load_repos_file(&self) -> Result<PluginReposFile> {
        let path = self.repos_path();
        if !path.exists() {
            return Ok(PluginReposFile {
                repos: vec![PluginRepoConfig {
                    url: official_repo_url(),
                    name: Some(OFFICIAL_PLUGIN_REPO_NAME.to_string()),
                }],
                official_mirror: None,
                prefer_official_mirror: false,
            });
        }
        let raw = std::fs::read_to_string(&path)?;
        if raw.trim().is_empty() {
            return Ok(PluginReposFile::default());
        }
        let mut file: PluginReposFile = serde_json::from_str(&raw)?;
        let mut migrated = false;
        let current_official = official_repo_url();
        for repo in &mut file.repos {
            if repo.url == LEGACY_OFFICIAL_PLUGIN_REPO_URL {
                repo.url = current_official.clone();
                if repo.name.is_none() {
                    repo.name = Some(OFFICIAL_PLUGIN_REPO_NAME.to_string());
                }
                migrated = true;
            }
        }
        if migrated {
            // Deduplicate URLs in case both legacy and new official URL were present.
            let mut deduped: Vec<PluginRepoConfig> = Vec::with_capacity(file.repos.len());
            for repo in file.repos {
                if !deduped.iter().any(|r| r.url == repo.url) {
                    deduped.push(repo);
                }
            }
            file.repos = deduped;
            let _ = self.save_repos_file(&file);
        }
        Ok(file)
    }

    fn save_repos_file(&self, file: &PluginReposFile) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(file)?;
        write_atomic_ensuring_parent(&self.repos_path(), &bytes).map_err(Into::into)
    }

    pub fn list_repos(&self) -> Result<Vec<PluginRepoConfig>> {
        Ok(self.load_repos_file()?.repos)
    }

    pub fn add_repo(&self, url: impl Into<String>, name: Option<String>) -> Result<()> {
        let url = url.into().trim().to_string();
        validate_repo_url(&url)?;
        let mut file = self.load_repos_file()?;
        if let Some(existing) = file.repos.iter_mut().find(|r| r.url == url) {
            if name.is_some() {
                existing.name = name;
            }
        } else {
            file.repos.push(PluginRepoConfig { url, name });
        }
        self.save_repos_file(&file)
    }

    pub fn remove_repo(&self, url: &str) -> Result<bool> {
        let mut file = self.load_repos_file()?;
        let before = file.repos.len();
        file.repos.retain(|r| r.url != url);
        if file.repos.len() == before {
            return Ok(false);
        }
        self.save_repos_file(&file)?;
        Ok(true)
    }

    /// Ensures the official plugin repository is subscribed (prepended at index 0 if missing).
    /// Returns `true` if the official repo was restored, `false` if it was already present.
    pub fn restore_official_repo(&self) -> Result<bool> {
        let mut file = self.load_repos_file()?;
        let url = official_repo_url();
        if file.repos.iter().any(|r| r.url == url) {
            return Ok(false);
        }
        file.repos.insert(
            0,
            PluginRepoConfig {
                url,
                name: Some(OFFICIAL_PLUGIN_REPO_NAME.to_string()),
            },
        );
        self.save_repos_file(&file)?;
        Ok(true)
    }

    /// Returns the official plugin repository mirror configuration and effective mirror URL.
    pub fn get_official_repo_mirror(&self) -> Result<OfficialRepoMirrorConfig> {
        let file = self.load_repos_file()?;
        let default_mirror = default_official_repo_mirror_url();
        let effective = match file.official_mirror.as_deref() {
            Some(s) => {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_string())
            }
            None => (!default_mirror.is_empty()).then(|| default_mirror.clone()),
        };
        Ok(OfficialRepoMirrorConfig {
            mirror_url: file.official_mirror,
            default_mirror_url: default_mirror,
            effective_mirror_url: effective,
            prefer_mirror: file.prefer_official_mirror,
        })
    }

    /// Configures the official plugin repository mirror URL/prefix and preference order.
    ///
    /// - `mirror_url = None`: revert to built-in / env-var default mirror.
    /// - `mirror_url = Some("")`: explicitly disable mirror fallback.
    /// - `mirror_url = Some("https://...")`: use custom mirror URL or proxy prefix.
    pub fn set_official_repo_mirror(
        &self,
        mirror_url: Option<String>,
        prefer_mirror: bool,
    ) -> Result<OfficialRepoMirrorConfig> {
        let normalized = match mirror_url {
            None => None,
            Some(raw) => {
                let trimmed = raw.trim().to_string();
                if !trimmed.is_empty() {
                    validate_repo_url(&trimmed)?;
                }
                Some(trimmed)
            }
        };
        let mut file = self.load_repos_file()?;
        file.official_mirror = normalized;
        file.prefer_official_mirror = prefer_mirror;
        self.save_repos_file(&file)?;
        self.get_official_repo_mirror()
    }

    fn official_candidate_urls(&self, url: &str) -> Vec<String> {
        let trimmed = url.trim();
        let is_official_index =
            trimmed == OFFICIAL_PLUGIN_REPO_URL || trimmed == official_repo_url();
        let is_official_asset =
            trimmed.starts_with("https://github.com/lihaoze123/xcpc-plugins/releases/download/");
        if !is_official_index && !is_official_asset {
            return vec![trimmed.to_string()];
        }
        let cfg = self.get_official_repo_mirror().ok();
        let mirror_candidate = cfg
            .as_ref()
            .and_then(|c| c.effective_mirror_url.as_deref())
            .and_then(|m| apply_official_repo_mirror(trimmed, m));
        let prefer_mirror = cfg.as_ref().is_some_and(|c| c.prefer_mirror);
        match mirror_candidate {
            Some(mirror_url) if prefer_mirror => vec![mirror_url, trimmed.to_string()],
            Some(mirror_url) => vec![trimmed.to_string(), mirror_url],
            None => vec![trimmed.to_string()],
        }
    }

    pub fn fetch_repo_catalog(&self, url: &str, http: &dyn HttpClient) -> Result<RepoCatalog> {
        let candidates = self.official_candidate_urls(url);
        let mut last_err: Option<PluginError> = None;
        for candidate in candidates {
            match self.fetch_repo_catalog_single(&candidate, http) {
                Ok(catalog) => return Ok(catalog),
                Err(err) => last_err = Some(err),
            }
        }
        Err(last_err
            .unwrap_or_else(|| PluginError::Http(format!("failed to fetch repo catalog {url}"))))
    }

    fn fetch_repo_catalog_single(&self, url: &str, http: &dyn HttpClient) -> Result<RepoCatalog> {
        const MAX_REPO_REDIRECTS: usize = 5;
        let mut current_url = url.to_string();
        for hop in 0..=MAX_REPO_REDIRECTS {
            validate_repo_url(&current_url)?;
            let resp = http.send(&HttpRequest {
                url: current_url.clone(),
                method: "GET".to_string(),
                headers: BTreeMap::new(),
                body: None,
                body_base64: None,
                multipart: None,
                timeout_ms: Some(15_000),
                response_type: crate::http::HttpResponseType::Text,
            })?;
            if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
                let Some(loc) = resp
                    .headers
                    .get("location")
                    .filter(|s| !s.trim().is_empty())
                else {
                    return Err(PluginError::Http(format!(
                        "HTTP {} redirect without Location fetching repo catalog {current_url}",
                        resp.status
                    )));
                };
                if hop == MAX_REPO_REDIRECTS {
                    return Err(PluginError::Http(format!(
                        "too many redirects fetching repo catalog {url}"
                    )));
                }
                let base = url::Url::parse(&current_url).map_err(|e| {
                    PluginError::Http(format!("invalid repo catalog url '{current_url}': {e}"))
                })?;
                let next = base.join(loc.trim()).map_err(|e| {
                    PluginError::Http(format!("invalid redirect location '{loc}': {e}"))
                })?;
                current_url = next.to_string();
                continue;
            }
            if !(200..300).contains(&resp.status) {
                return Err(PluginError::Http(format!(
                    "HTTP {} fetching repo catalog {current_url}",
                    resp.status
                )));
            }
            let catalog: RepoCatalog = serde_json::from_str(&resp.body)?;
            return Ok(catalog);
        }
        Err(PluginError::Http(format!(
            "too many redirects fetching repo catalog {url}"
        )))
    }

    /// Fetches all subscribed plugin repositories, returning both aggregated plugins and per-repo fetch errors.
    /// Backfills missing/URL-default repo display names from fetched catalog names and persists `plugin_repos.json`.
    pub fn fetch_all_repo_catalogs(&self, http: &dyn HttpClient) -> Result<AggregatedRepoCatalog> {
        let mut file = self.load_repos_file()?;
        let mut repos_updated = false;
        let mut plugins = Vec::new();
        let mut errors = Vec::new();
        for repo in &mut file.repos {
            match self.fetch_repo_catalog(&repo.url, http) {
                Ok(catalog) => {
                    let catalog_name = catalog.name.trim();
                    let repo_name = if !catalog_name.is_empty() {
                        if repo.name.is_none() || repo.name.as_deref() == Some(repo.url.as_str()) {
                            repo.name = Some(catalog_name.to_string());
                            repos_updated = true;
                        }
                        catalog_name.to_string()
                    } else {
                        repo.name.clone().unwrap_or_else(|| repo.url.clone())
                    };
                    for entry in catalog.plugins {
                        plugins.push(AggregatedRepoPlugin {
                            repo_url: repo.url.clone(),
                            repo_name: repo_name.clone(),
                            entry,
                        });
                    }
                }
                Err(err) => {
                    errors.push(RepoFetchError {
                        repo_url: repo.url.clone(),
                        repo_name: repo.name.clone(),
                        error: err.to_string(),
                    });
                }
            }
        }
        if repos_updated {
            let _ = self.save_repos_file(&file);
        }
        Ok(AggregatedRepoCatalog { plugins, errors })
    }

    fn download_repo_asset_bytes(&self, url: &str, http: &dyn HttpClient) -> Result<Vec<u8>> {
        let candidates = self.official_candidate_urls(url);
        let mut last_err: Option<PluginError> = None;
        for candidate in candidates {
            validate_repo_url(&candidate)?;
            match http.get_bytes(&candidate) {
                Ok(bytes) => return Ok(bytes),
                Err(err) => last_err = Some(err),
            }
        }
        Err(last_err.unwrap_or_else(|| {
            PluginError::Http(format!("failed to download plugin archive {url}"))
        }))
    }

    pub fn install_from_repo_entry(
        &self,
        entry: &RepoPluginEntry,
        http: &dyn HttpClient,
    ) -> Result<InstalledPlugin> {
        validate_repo_url(&entry.download_url)?;
        let zip_bytes = self.download_repo_asset_bytes(&entry.download_url, http)?;
        self.install_from_zip_bytes_inner(&zip_bytes, Some(&entry.sha256), Some(&entry.id), None)
    }

    /// Installs a plugin entry from a specific repository URL, recording `source_repo` for cross-repo trust isolation.
    pub fn install_from_repo_entry_from_source(
        &self,
        repo_url: &str,
        entry: &RepoPluginEntry,
        http: &dyn HttpClient,
    ) -> Result<InstalledPlugin> {
        validate_repo_url(repo_url)?;
        validate_repo_url(&entry.download_url)?;
        let zip_bytes = self.download_repo_asset_bytes(&entry.download_url, http)?;
        self.install_from_zip_bytes_inner(
            &zip_bytes,
            Some(&entry.sha256),
            Some(&entry.id),
            Some(repo_url),
        )
    }

    /// Looks up `plugin_id` across all subscribed repositories and installs the matching entry.
    pub fn install_from_repos(
        &self,
        plugin_id: &str,
        http: &dyn HttpClient,
    ) -> Result<InstalledPlugin> {
        validate_plugin_id(plugin_id)?;
        let aggregated = self.fetch_all_repo_catalogs(http)?;
        if let Some(found) = aggregated.plugins.iter().find(|p| p.entry.id == plugin_id) {
            return self.install_from_repo_entry_from_source(&found.repo_url, &found.entry, http);
        }
        if aggregated.plugins.is_empty() && !aggregated.errors.is_empty() {
            let summary = aggregated
                .errors
                .iter()
                .map(|e| format!("{}: {}", e.repo_url, e.error))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(PluginError::Http(format!(
                "failed to fetch plugin repositories: {summary}"
            )));
        }
        Err(PluginError::NotFound(plugin_id.to_string()))
    }
}
