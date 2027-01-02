use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use xcpc_plugin::{
    HostContext, OjContext, OjPluginClient, PluginCapability, PluginManager, SandboxLimits,
    UreqHttpClient,
};
use xcpc_sync::{SyncConfig, SyncOptions};

use crate::state::State;
use crate::types::{
    ActionResult, AggregatedRepoPluginJs, ExportPluginResultJs, InstallPluginResultJs,
    PlatformSyncReportJs, PluginCredentialFieldJs, PluginRepoCatalogJs, PluginRepoConfigJs,
    PluginSummaryJs, PluginsOverviewJs, RepoCatalogResultJs, RepoFetchErrorJs, SyncReportJs,
    VerifyPluginResultJs,
};

use super::{capability_str, origin_str, provides_strs, repo_entry_js};

impl State {
    // ---- Plugins & Sync Overview -------------------------------------------------------

    pub fn get_plugins_overview(&self) -> PluginsOverviewJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return PluginsOverviewJs {
                    error: Some(err),
                    ..Default::default()
                };
            }
        };
        let pm = PluginManager::new(&dir);
        let config = SyncConfig::load(&dir).unwrap_or_default();

        let installed = match pm.list_plugins() {
            Ok(list) => list,
            Err(err) => {
                return PluginsOverviewJs {
                    auto_sync_on_startup: config.auto_sync_on_startup,
                    last_synced_at: config.last_synced_at,
                    error: Some(err.to_string()),
                    ..Default::default()
                };
            }
        };

        let repos = pm
            .list_repos()
            .unwrap_or_default()
            .into_iter()
            .map(|r| PluginRepoConfigJs {
                url: r.url,
                name: r.name,
            })
            .collect();

        let plugins = installed
            .into_iter()
            .map(|p| {
                let m = p.manifest;
                let id = m.id.clone();
                let is_oj = m.capabilities.contains(&PluginCapability::OjSource);
                let handle = if is_oj {
                    config.handle_for(&id).map(str::to_owned)
                } else {
                    None
                };
                let credentials = m
                    .credentials
                    .iter()
                    .map(|spec| {
                        let has_value = self
                            .services
                            .credentials
                            .get(&id, &spec.key)
                            .ok()
                            .flatten()
                            .is_some_and(|v| !v.is_empty());
                        PluginCredentialFieldJs {
                            name: spec.key.clone(),
                            label: spec.label.clone(),
                            secret: spec.secret,
                            has_value,
                            description: spec.description.clone(),
                            placeholder: spec.placeholder.clone(),
                        }
                    })
                    .collect();

                let difficulty = m
                    .difficulty
                    .as_ref()
                    .map(crate::training_types::DifficultySpecJs::from);
                let rating = m
                    .effective_rating_spec()
                    .as_ref()
                    .map(crate::training_types::RatingSpecJs::from);
                let oj = m.oj.as_ref().map(crate::training_types::OjMetaSpecJs::from);
                let provides = provides_strs(&m.provides());

                PluginSummaryJs {
                    id,
                    name: m.name,
                    version: m.version,
                    description: m.description,
                    origin: origin_str(p.origin).to_owned(),
                    enabled: p.enabled,
                    pending_trust: p.pending_trust,
                    overrides_builtin: p.overrides_builtin,
                    has_network: p.has_network,
                    capabilities: m
                        .capabilities
                        .iter()
                        .map(|c| capability_str(*c).to_owned())
                        .collect(),
                    domains: m.permissions.domains,
                    workspace_read: m.permissions.workspace_read,
                    workspace_write: m.permissions.workspace_write,
                    has_ui: m.ui_entry.is_some(),
                    provides,
                    is_linked: p.is_linked,
                    link_target: p.link_target.map(|t| t.to_string_lossy().into_owned()),
                    source_repo: p.source_repo,
                    credentials,
                    handle,
                    last_error: p.last_error,
                    difficulty,
                    rating,
                    oj,
                    web_logged_in: p.web_logged_in,
                }
            })
            .collect();

        PluginsOverviewJs {
            plugins,
            repos,
            auto_sync_on_startup: config.auto_sync_on_startup,
            last_synced_at: config.last_synced_at,
            error: None,
        }
    }

    pub fn set_plugin_enabled(&self, id: &str, enabled: bool) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.set_enabled(id, enabled) {
            Ok(()) => {
                self.sync_engine_plugin_mounts();
                self.handle_info_plugin_enabled(id, enabled);
                self.write_back_workspace_extensions();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.to_string()),
        }
    }

    pub fn set_plugin_web_logged_in(&self, id: &str, logged_in: bool) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.set_web_logged_in(id, logged_in) {
            Ok(()) => {
                crate::web_session::DesktopWebSessionBridge::global().set_logged_in(id, logged_in);
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.to_string()),
        }
    }

    /// Installs the process-wide desktop WebView session proxy and syncs persisted
    /// `web_logged_in` states from `plugins_state.json`.
    pub fn enable_web_session_bridge(&self) {
        if let Ok(dir) = self.effective_data_dir() {
            let pm = PluginManager::new(dir);
            crate::web_session::DesktopWebSessionBridge::install_and_sync(&pm);
        }
    }

    pub fn trust_plugin(&self, id: &str) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.trust_plugin(id) {
            Ok(()) => {
                self.sync_engine_plugin_mounts();
                self.handle_info_plugin_trusted(id);
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.to_string()),
        }
    }

    /// Marks multiple installed plugins as trusted in a single batch confirmation (Phase 10.5 §4.3).
    pub fn trust_plugins_batch(&self, ids: &[String]) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        let mut trusted_any = false;
        for id in ids {
            let id = id.trim();
            if id.is_empty() {
                continue;
            }
            match pm.trust_plugin(id) {
                Ok(()) => {
                    trusted_any = true;
                    self.handle_info_plugin_trusted(id);
                }
                Err(e) => return ActionResult::err(e.code(), e.to_string()),
            }
        }
        if trusted_any {
            self.sync_engine_plugin_mounts();
        }
        ActionResult::ok()
    }

    pub fn export_builtin_plugin(&self, id: &str) -> ExportPluginResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return ExportPluginResultJs {
                    ok: false,
                    path: None,
                    error: Some(err),
                };
            }
        };
        let pm = PluginManager::new(dir);
        match pm.export_builtin_copy(id) {
            Ok(path) => {
                self.refresh_plugin_watcher();
                ExportPluginResultJs {
                    ok: true,
                    path: Some(path.display().to_string()),
                    error: None,
                }
            }
            Err(e) => ExportPluginResultJs {
                ok: false,
                path: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub fn install_plugin_from_path(&self, path: &Path, is_zip: bool) -> InstallPluginResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return InstallPluginResultJs {
                    ok: false,
                    cancelled: false,
                    plugin_id: None,
                    overview: None,
                    error: Some(err),
                };
            }
        };
        let pm = PluginManager::new(dir);
        let installed = if is_zip {
            pm.install_from_zip(path)
        } else {
            pm.install_from_dir(path)
        };
        match installed {
            Ok(p) => {
                self.refresh_plugin_watcher();
                self.sync_engine_plugin_mounts();
                self.sync_plugin_info_sources();
                self.write_back_workspace_extensions();
                InstallPluginResultJs {
                    ok: true,
                    cancelled: false,
                    plugin_id: Some(p.manifest.id),
                    overview: Some(self.get_plugins_overview()),
                    error: None,
                }
            }
            Err(e) => InstallPluginResultJs {
                ok: false,
                cancelled: false,
                plugin_id: None,
                overview: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub fn add_plugin_repo(&self, url: &str) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.add_repo(url, None) {
            Ok(()) => {
                self.write_back_workspace_extensions();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.to_string()),
        }
    }

    pub fn remove_plugin_repo(&self, url: &str) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.remove_repo(url) {
            Ok(_) => {
                self.write_back_workspace_extensions();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.to_string()),
        }
    }

    pub fn restore_official_plugin_repo(&self) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.restore_official_repo() {
            Ok(_) => {
                self.write_back_workspace_extensions();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err(e.code(), e.to_string()),
        }
    }

    pub fn get_official_plugin_repo_mirror(
        &self,
    ) -> crate::env_settings_types::OfficialRepoMirrorResultJs {
        use crate::env_settings_types::{OfficialRepoMirrorConfigJs, OfficialRepoMirrorResultJs};

        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return OfficialRepoMirrorResultJs::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.get_official_repo_mirror() {
            Ok(cfg) => OfficialRepoMirrorResultJs::ok(OfficialRepoMirrorConfigJs::from(cfg)),
            Err(e) => OfficialRepoMirrorResultJs::err(e.code(), e.to_string()),
        }
    }

    pub fn set_official_plugin_repo_mirror(
        &self,
        mirror_url: Option<String>,
        prefer_mirror: bool,
    ) -> crate::env_settings_types::OfficialRepoMirrorResultJs {
        use crate::env_settings_types::{OfficialRepoMirrorConfigJs, OfficialRepoMirrorResultJs};

        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return OfficialRepoMirrorResultJs::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        match pm.set_official_repo_mirror(mirror_url, prefer_mirror) {
            Ok(cfg) => OfficialRepoMirrorResultJs::ok(OfficialRepoMirrorConfigJs::from(cfg)),
            Err(e) => OfficialRepoMirrorResultJs::err(e.code(), e.to_string()),
        }
    }

    pub fn fetch_plugin_repo_catalog(&self, url: &str) -> RepoCatalogResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return RepoCatalogResultJs {
                    ok: false,
                    error: Some(err),
                    ..Default::default()
                };
            }
        };
        let pm = PluginManager::new(dir);
        let http = UreqHttpClient::new();
        match pm.fetch_repo_catalog(url.trim(), &http) {
            Ok(catalog) => {
                // Remember catalog display name if we have this repo subscribed.
                if !catalog.name.trim().is_empty() {
                    let _ = pm.add_repo(url.trim(), Some(catalog.name.clone()));
                }
                let plugins = catalog.plugins.into_iter().map(repo_entry_js).collect();
                RepoCatalogResultJs {
                    ok: true,
                    name: catalog.name,
                    plugins,
                    error: None,
                }
            }
            Err(e) => RepoCatalogResultJs {
                ok: false,
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    pub fn fetch_all_plugin_repo_catalogs(&self) -> PluginRepoCatalogJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return PluginRepoCatalogJs {
                    ok: false,
                    error: Some(err),
                    ..Default::default()
                };
            }
        };
        let pm = PluginManager::new(dir);
        let http = UreqHttpClient::new();
        match pm.fetch_all_repo_catalogs(&http) {
            Ok(agg) => {
                let plugins = agg
                    .plugins
                    .into_iter()
                    .map(|item| AggregatedRepoPluginJs {
                        repo_url: item.repo_url,
                        repo_name: item.repo_name,
                        entry: repo_entry_js(item.entry),
                    })
                    .collect();
                let errors = agg
                    .errors
                    .into_iter()
                    .map(|e| RepoFetchErrorJs {
                        repo_url: e.repo_url,
                        repo_name: e.repo_name,
                        error: e.error,
                    })
                    .collect();
                PluginRepoCatalogJs {
                    ok: true,
                    plugins,
                    errors,
                    error: None,
                }
            }
            Err(e) => PluginRepoCatalogJs {
                ok: false,
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    pub fn install_plugin_from_repo(
        &self,
        repo_url: &str,
        plugin_id: &str,
    ) -> InstallPluginResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return InstallPluginResultJs {
                    ok: false,
                    error: Some(err),
                    ..Default::default()
                };
            }
        };
        let pm = PluginManager::new(dir);
        let http = UreqHttpClient::new();
        let catalog = match pm.fetch_repo_catalog(repo_url.trim(), &http) {
            Ok(c) => c,
            Err(e) => {
                return InstallPluginResultJs {
                    ok: false,
                    error: Some(e.to_string()),
                    ..Default::default()
                };
            }
        };
        let Some(entry) = catalog.plugins.iter().find(|p| p.id == plugin_id) else {
            return InstallPluginResultJs {
                ok: false,
                error: Some(format!("plugin '{plugin_id}' not found in repository")),
                ..Default::default()
            };
        };
        match pm.install_from_repo_entry_from_source(repo_url.trim(), entry, &http) {
            Ok(installed) => {
                self.refresh_plugin_watcher();
                self.sync_engine_plugin_mounts();
                self.sync_plugin_info_sources();
                self.write_back_workspace_extensions();
                InstallPluginResultJs {
                    ok: true,
                    cancelled: false,
                    plugin_id: Some(installed.manifest.id),
                    overview: Some(self.get_plugins_overview()),
                    error: None,
                }
            }
            Err(e) => InstallPluginResultJs {
                ok: false,
                cancelled: false,
                plugin_id: None,
                overview: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub fn set_sync_handle(&self, platform: &str, handle: &str) -> ActionResult {
        let engine = match self.sync_engine() {
            Ok(e) => e,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        match engine.set_handle(platform, handle) {
            Ok(()) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                self.write_back_workspace_accounts();
                ActionResult::ok()
            }
            Err(e) => ActionResult::err("sync_error", e.to_string()),
        }
    }

    pub fn set_auto_sync_on_startup(&self, enabled: bool) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let mut config = match SyncConfig::load(&dir) {
            Ok(c) => c,
            Err(e) => return ActionResult::err("sync_error", e.to_string()),
        };
        config.auto_sync_on_startup = enabled;
        match config.save(&dir) {
            Ok(()) => ActionResult::ok(),
            Err(e) => ActionResult::err("sync_error", e.to_string()),
        }
    }

    pub fn set_plugin_credential(&self, plugin_id: &str, key: &str, value: &str) -> ActionResult {
        let pid = plugin_id.trim();
        let k = key.trim();
        if pid.is_empty() || k.is_empty() {
            return ActionResult::err("invalid", "plugin ID and credential key are required");
        }
        let res = if value.is_empty() {
            self.services.credentials.delete(pid, k)
        } else {
            self.services.credentials.set(pid, k, value)
        };
        match res {
            Ok(()) => ActionResult::ok(),
            Err(e) => ActionResult::err("credential_error", e.to_string()),
        }
    }

    pub fn verify_plugin(
        &self,
        plugin_id: &str,
        handle_override: Option<&str>,
    ) -> VerifyPluginResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return VerifyPluginResultJs {
                    ok: false,
                    message: None,
                    handle: None,
                    display_name: None,
                    uid: None,
                    error: Some(err),
                };
            }
        };
        let pm = PluginManager::new(&dir);
        let loaded = match pm.load_plugin(plugin_id) {
            Ok(p) => p,
            Err(e) => {
                return VerifyPluginResultJs {
                    ok: false,
                    message: None,
                    handle: None,
                    display_name: None,
                    uid: None,
                    error: Some(e.to_string()),
                };
            }
        };
        let kv = match pm.kv_store(plugin_id) {
            Ok(kv) => Arc::new(kv),
            Err(e) => {
                return VerifyPluginResultJs {
                    ok: false,
                    message: None,
                    handle: None,
                    display_name: None,
                    uid: None,
                    error: Some(e.to_string()),
                };
            }
        };
        let handle = match handle_override {
            Some(h) => h.trim().to_owned(),
            None => {
                let config = SyncConfig::load(&dir).unwrap_or_default();
                config.handle_for(plugin_id).unwrap_or("").to_owned()
            }
        };
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client: Arc::new(UreqHttpClient::new()),
            credentials: Arc::clone(&self.services.credentials),
            kv,
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };
        let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
        match client.supports("verify") {
            Ok(true) => match client.verify(&OjContext { handle }) {
                Ok(res) => {
                    if res.ok {
                        let _ = pm.clear_error(plugin_id);
                    } else if handle_override.is_none()
                        && let Some(ref msg) = res.message
                    {
                        let _ = pm.record_error(plugin_id, msg);
                    }
                    VerifyPluginResultJs {
                        ok: res.ok,
                        message: res.message.clone(),
                        handle: res.handle,
                        display_name: res.display_name,
                        uid: res.uid,
                        error: (!res.ok).then(|| {
                            res.message
                                .unwrap_or_else(|| "verification failed".to_owned())
                        }),
                    }
                }
                Err(e) => {
                    let msg = e.to_string();
                    if handle_override.is_none() {
                        let _ = pm.record_error(plugin_id, &msg);
                    }
                    VerifyPluginResultJs {
                        ok: false,
                        message: None,
                        handle: None,
                        display_name: None,
                        uid: None,
                        error: Some(msg),
                    }
                }
            },
            Ok(false) => VerifyPluginResultJs {
                ok: true,
                message: Some("plugin does not implement verify()".to_owned()),
                handle: None,
                display_name: None,
                uid: None,
                error: None,
            },
            Err(e) => VerifyPluginResultJs {
                ok: false,
                message: None,
                handle: None,
                display_name: None,
                uid: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub fn sync_oj(&self, platform: Option<String>, full: bool) -> SyncReportJs {
        let engine = match self.sync_engine() {
            Ok(e) => e,
            Err(err) => {
                return SyncReportJs {
                    ok: false,
                    error: Some(err),
                    ..Default::default()
                };
            }
        };
        let options = SyncOptions {
            platform: platform
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            full,
        };
        match engine.sync(&options) {
            Ok(report) => {
                self.session.revision.fetch_add(1, Ordering::AcqRel);
                let all_ok = report.platforms.iter().all(|p| p.ok);
                let platforms = report
                    .platforms
                    .into_iter()
                    .map(|p| PlatformSyncReportJs {
                        platform: p.platform,
                        handle: p.handle,
                        ok: p.ok,
                        status: p.status,
                        needs_login: p.needs_login,
                        reason: p.reason,
                        account_synced: p.account_synced,
                        summary_synced: p.summary_synced,
                        submissions_synced: p.submissions_synced as u32,
                        rating_history_synced: p.rating_history_synced as u32,
                        contests_synced: p.contests_synced as u32,
                        error: p.error,
                    })
                    .collect();
                SyncReportJs {
                    ok: all_ok,
                    synced_at: report.synced_at,
                    platforms,
                    error: None,
                }
            }
            Err(e) => SyncReportJs {
                ok: false,
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    /// Runs a silent startup incremental sync once per session if `auto_sync_on_startup` is
    /// enabled and at least one enabled `oj_source` plugin has a configured handle.
    /// Returns `true` if a sync was actually executed (so the UI can silently refresh).
    pub fn startup_sync_if_enabled(&self) -> bool {
        if self
            .services
            .startup_sync_triggered
            .swap(true, Ordering::AcqRel)
        {
            return false;
        }
        let Some(ref dir) = self.data_dir else {
            return false;
        };
        let Ok(config) = SyncConfig::load(dir) else {
            return false;
        };
        if !config.auto_sync_on_startup {
            return false;
        }
        let pm = PluginManager::new(dir);
        let Ok(plugins) = pm.list_plugins() else {
            return false;
        };
        let has_configured = plugins.iter().any(|p| {
            p.enabled
                && p.manifest
                    .capabilities
                    .contains(&PluginCapability::OjSource)
                && config.handle_for(&p.manifest.id).is_some()
        });
        if !has_configured {
            return false;
        }
        let report = self.sync_oj(None, false);
        !report.platforms.is_empty()
    }
}

// ---- Phase 4D+: Uninstall --------------------------------------------------------------

impl State {
    pub fn uninstall_plugin(&self, id: &str) -> InstallPluginResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return InstallPluginResultJs {
                    ok: false,
                    cancelled: false,
                    plugin_id: None,
                    overview: None,
                    error: Some(err),
                };
            }
        };
        let pm = PluginManager::new(dir);
        match pm.uninstall_plugin(id.trim()) {
            Ok(true) => {
                self.refresh_plugin_watcher();
                self.sync_engine_plugin_mounts();
                self.handle_info_plugin_uninstalled(id.trim());
                self.write_back_workspace_extensions();
                InstallPluginResultJs {
                    ok: true,
                    cancelled: false,
                    plugin_id: Some(id.trim().to_owned()),
                    overview: Some(self.get_plugins_overview()),
                    error: None,
                }
            }
            Ok(false) => InstallPluginResultJs {
                ok: false,
                cancelled: false,
                plugin_id: None,
                overview: None,
                error: Some(format!(
                    "plugin '{}' cannot be uninstalled (not locally installed)",
                    id.trim()
                )),
            },
            Err(e) => InstallPluginResultJs {
                ok: false,
                cancelled: false,
                plugin_id: None,
                overview: None,
                error: Some(e.to_string()),
            },
        }
    }
}
