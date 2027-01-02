//! Workspace portable personal configuration (`.xcpc/profile.toml`, `.xcpc/info.toml`,
//! `.xcpc/theme.toml`): activation, layered merge with `<dataDir>`, `toml_edit` write-back,
//! `.gitignore` check, and missing-extensions diff (spec §2.4).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::str::FromStr;

use serde::Serialize;
use xcpc_info::{
    CustomNavInput, DB_FILENAME, DEFAULT_TTL_SECONDS, InfoService, InfoSource,
    LocalizedText as InfoLocalizedText, SourceFilter, SourceKind,
};
use xcpc_plugin::{PluginManager, official_repo_url};
use xcpc_storage::{
    PracticeConfig, WORKSPACE_CONFIG_SCHEMA_VERSION, WORKSPACE_INFO_REL_PATH,
    WORKSPACE_PROFILE_REL_PATH, WORKSPACE_THEME_REL_PATH, Workspace, WorkspaceAppearanceProfile,
    WorkspaceCustomNavEntry, WorkspaceExtensionPlugin, WorkspaceExtensionRepo,
    WorkspaceExtensionsProfile, WorkspaceInfoConfig, WorkspaceInfoSource,
    WorkspaceInfoSourceFilter, WorkspacePracticeProfile, WorkspaceProfile,
    gitignore_ignores_whole_xcpc,
};
use xcpc_sync::SyncConfig;

use crate::env_settings_types::{
    WorkspaceMissingExtensionsJs, WorkspaceMissingExtensionsResultJs, WorkspaceProfileResultJs,
    WorkspaceProfileStatusJs,
};
use crate::state::State;
use crate::theme_config;
use crate::types::AppPrefsJs;

/// Built-in plugin IDs that are always bundled and excluded from `.xcpc/profile.toml`
/// `[extensions].plugins` and missing-extension checks.
pub const BUILTIN_PLUGIN_IDS: &[&str] = &["codeforces", "atcoder", "xcpc-official"];

/// Returns `true` if `plugin_id` is a built-in plugin bundled with XCPC Workstation.
pub fn is_builtin_plugin_id(plugin_id: &str) -> bool {
    let lower = plugin_id.trim().to_ascii_lowercase();
    BUILTIN_PLUGIN_IDS.iter().any(|&b| b == lower)
}

/// Workspace portable-config status returned to the desktop UI and CLI.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceProfileStatus {
    pub active: bool,
    pub has_profile_file: bool,
    pub has_info_file: bool,
    pub has_theme_file: bool,
    pub gitignore_ignores_xcpc: bool,
    pub read_only: bool,
}

/// Diff between `.xcpc/profile.toml` `[extensions]` and the local machine's installed plugins/repos.
#[derive(Debug, Clone, Default, Serialize)]
pub struct WorkspaceMissingExtensions {
    pub active: bool,
    pub missing_repos: Vec<WorkspaceExtensionRepo>,
    pub missing_plugins: Vec<WorkspaceExtensionPlugin>,
}

/// Overlays portable `[appearance]` fields from `.xcpc/profile.toml` onto global `AppPrefsJs`.
/// Never touches machine-local paths or transient session/window state.
pub fn merge_app_prefs_with_profile(base: &AppPrefsJs, profile: &WorkspaceProfile) -> AppPrefsJs {
    let mut out = base.clone();
    let Some(ref app) = profile.appearance else {
        return out;
    };
    if let Some(ref lang) = app.language {
        out.language = Some(lang.clone());
    }
    if let Some(ref order) = app.nav_order {
        out.nav_order = order.clone();
    }
    if let Some(ref hidden) = app.nav_hidden {
        out.nav_hidden = hidden.clone();
    }
    if let Some(ref pg) = app.practice_group_by {
        out.practice_group_by = Some(pg.clone());
    }
    if let Some(ref lg) = app.library_group_by {
        out.library_group_by = Some(lg.clone());
    }
    if let Some(enabled) = app.ai_enabled {
        out.ai_enabled = enabled;
    }
    if let Some(ref mode) = app.ai_mode {
        out.ai_mode = Some(mode.clone());
    }
    out
}

/// Overlays portable `[practice]` fields from `.xcpc/profile.toml` onto global `PracticeConfig`.
/// Strictly preserves machine-local `root_dir` and `editor_command` from `base`.
pub fn merge_practice_config_with_profile(
    base: &PracticeConfig,
    profile: &WorkspaceProfile,
) -> PracticeConfig {
    let mut out = base.clone();
    let Some(ref p) = profile.practice else {
        return out;
    };
    if let Some(ref v) = p.path_template_contest
        && !v.trim().is_empty()
    {
        out.path_template_contest = v.clone();
    }
    if let Some(ref v) = p.path_template_single
        && !v.trim().is_empty()
    {
        out.path_template_single = v.clone();
    }
    if let Some(ref v) = p.path_template_vp
        && !v.trim().is_empty()
    {
        out.path_template_vp = v.clone();
    }
    if let Some(ref v) = p.source_file_template
        && !v.trim().is_empty()
    {
        out.source_file_template = v.clone();
    }
    if let Some(v) = p.companion_enabled {
        out.companion_enabled = v;
    }
    if let Some(ref ports) = p.companion_ports
        && !ports.is_empty()
    {
        out.companion_ports = ports.clone();
    }
    if let Some(ref action) = p.companion_action
        && !action.trim().is_empty()
    {
        out.companion_action = action.clone();
    }
    if let Some(ref preset) = p.editor_preset
        && !preset.trim().is_empty()
    {
        out.editor_preset = preset.clone();
    }
    if let Some(ref aliases) = p.platform_aliases
        && !aliases.is_empty()
    {
        out.platform_aliases = aliases.clone();
    }
    out
}

/// Builds the portable `[practice]` section from a `PracticeConfig`, excluding `root_dir`
/// and `editor_command`.
pub fn practice_config_to_profile(config: &PracticeConfig) -> WorkspacePracticeProfile {
    WorkspacePracticeProfile {
        path_template_contest: Some(config.path_template_contest.clone()),
        path_template_single: Some(config.path_template_single.clone()),
        path_template_vp: Some(config.path_template_vp.clone()),
        source_file_template: Some(config.source_file_template.clone()),
        companion_enabled: Some(config.companion_enabled),
        companion_ports: Some(config.companion_ports.clone()),
        companion_action: Some(config.companion_action.clone()),
        editor_preset: Some(config.editor_preset.clone()),
        platform_aliases: Some(config.platform_aliases.clone()),
    }
}

/// Builds the portable `[appearance]` section from `AppPrefsJs` and optional `theme_preset`.
pub fn app_prefs_to_appearance_profile(
    prefs: &AppPrefsJs,
    theme_preset: Option<String>,
) -> WorkspaceAppearanceProfile {
    WorkspaceAppearanceProfile {
        theme_preset,
        language: prefs.language.clone(),
        nav_order: Some(prefs.nav_order.clone()),
        nav_hidden: Some(prefs.nav_hidden.clone()),
        practice_group_by: prefs.practice_group_by.clone(),
        library_group_by: prefs.library_group_by.clone(),
        ai_enabled: Some(prefs.ai_enabled),
        ai_mode: prefs.ai_mode.clone(),
    }
}

/// Applies public OJ handles from `.xcpc/profile.toml` `[accounts]` into `<dataDir>/sync_config.json`.
/// Never touches credentials or cookies.
pub fn apply_workspace_profile_accounts_to_sync(profile: &WorkspaceProfile, data_dir: &Path) {
    if profile.accounts.is_empty() {
        return;
    }
    let Ok(mut cfg) = SyncConfig::load(data_dir) else {
        return;
    };
    let mut changed = false;
    for (platform, handle) in &profile.accounts {
        let p = platform.trim().to_ascii_lowercase();
        let h = handle.trim();
        if p.is_empty() || h.is_empty() {
            continue;
        }
        if cfg.handle_for(&p) != Some(h) {
            cfg.set_handle(&p, h);
            changed = true;
        }
    }
    if changed {
        let _ = cfg.save(data_dir);
    }
}

fn is_portable_info_source(src: &InfoSource) -> bool {
    if src.plugin_id.is_some() {
        return false;
    }
    matches!(
        src.kind,
        SourceKind::FeedUrl
            | SourceKind::NavUrl
            | SourceKind::DeclarativeFeed
            | SourceKind::XcpcioBoard
            | SourceKind::ClicsBoard
            | SourceKind::SrkBoard
    )
}

fn merge_redacted_url(incoming: &str, existing: Option<&str>) -> String {
    if incoming.contains(xcpc_domain::REDACTED_PLACEHOLDER)
        && let Some(local) = existing
        && xcpc_domain::redact_url(local.trim()) == incoming.trim()
    {
        return local.to_owned();
    }
    incoming.to_owned()
}

fn merge_redacted_json_value(incoming: &mut serde_json::Value, existing: &serde_json::Value) {
    match (incoming, existing) {
        (serde_json::Value::Object(inc_map), serde_json::Value::Object(ext_map)) => {
            for (k, inc_val) in inc_map.iter_mut() {
                if let Some(ext_val) = ext_map.get(k) {
                    merge_redacted_json_value(inc_val, ext_val);
                }
            }
        }
        (serde_json::Value::Array(inc_arr), serde_json::Value::Array(ext_arr))
            if inc_arr.len() == ext_arr.len() =>
        {
            for (inc_item, ext_item) in inc_arr.iter_mut().zip(ext_arr.iter()) {
                merge_redacted_json_value(inc_item, ext_item);
            }
        }
        (inc @ serde_json::Value::String(_), ext_val) => {
            let serde_json::Value::String(inc_str) = inc else {
                unreachable!();
            };
            if inc_str == xcpc_domain::REDACTED_PLACEHOLDER {
                *inc = ext_val.clone();
            } else if inc_str.contains(xcpc_domain::REDACTED_PLACEHOLDER)
                && let serde_json::Value::String(ext_str) = ext_val
                && xcpc_domain::redact_url(ext_str) == *inc_str
            {
                *inc_str = ext_str.clone();
            }
        }
        _ => {}
    }
}

fn merge_redacted_config_json(incoming: Option<&str>, existing: Option<&str>) -> Option<String> {
    let incoming_str = incoming?;
    if !incoming_str.contains(xcpc_domain::REDACTED_PLACEHOLDER) {
        return Some(incoming_str.to_owned());
    }
    let Some(existing_str) = existing else {
        return Some(incoming_str.to_owned());
    };
    if let (Ok(mut inc_val), Ok(ext_val)) = (
        serde_json::from_str::<serde_json::Value>(incoming_str),
        serde_json::from_str::<serde_json::Value>(existing_str),
    ) {
        merge_redacted_json_value(&mut inc_val, &ext_val);
        return Some(serde_json::to_string(&inc_val).unwrap_or_else(|_| incoming_str.to_owned()));
    }
    Some(merge_redacted_url(incoming_str, Some(existing_str)))
}

/// Idempotently imports `.xcpc/info.toml` custom sources and custom nav entries into `info.db`.
pub fn sync_workspace_info_into_db(ws: &Workspace, svc: &InfoService) -> Result<(), String> {
    let Some(cfg) = ws.read_workspace_info_config().map_err(|e| e.to_string())? else {
        return Ok(());
    };

    let existing_sources: BTreeMap<String, InfoSource> = svc
        .list_sources(None, false)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();

    for src in &cfg.sources {
        let Ok(kind) = SourceKind::from_str(src.kind.trim()) else {
            continue;
        };
        if matches!(
            kind,
            SourceKind::LocalBoard
                | SourceKind::PluginFeed
                | SourceKind::PluginNav
                | SourceKind::PluginBoard
        ) {
            continue;
        }
        if src.id.trim().is_empty() || src.url.trim().is_empty() {
            continue;
        }
        let existing = existing_sources.get(&src.id);
        let merged_url = merge_redacted_url(&src.url, existing.and_then(|e| e.url.as_deref()));
        let merged_config_json = merge_redacted_config_json(
            src.config_json.as_deref(),
            existing.and_then(|e| e.config_json.as_deref()),
        );
        let filter = src
            .filter
            .as_ref()
            .map(|f| SourceFilter {
                exclude_keywords: f.exclude_keywords.clone(),
                include_keywords: f.include_keywords.clone(),
            })
            .unwrap_or_default();
        let info_source = InfoSource {
            id: src.id.clone(),
            kind,
            name: InfoLocalizedText::Plain(src.name.clone()),
            url: Some(merged_url),
            plugin_id: None,
            enabled: src.enabled,
            ttl_seconds: src.ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS).max(60),
            etag: existing.and_then(|e| e.etag.clone()),
            last_modified: existing.and_then(|e| e.last_modified.clone()),
            body_hash: existing.and_then(|e| e.body_hash.clone()),
            last_synced_at: existing.and_then(|e| e.last_synced_at),
            last_error: existing.and_then(|e| e.last_error.clone()),
            consecutive_failures: existing.map(|e| e.consecutive_failures).unwrap_or(0),
            next_retry_at: existing.and_then(|e| e.next_retry_at),
            config_json: merged_config_json,
            filter: filter.clone(),
            created_at: existing.map(|e| e.created_at).unwrap_or(0),
        };
        if svc.upsert_portable_source(&info_source).is_ok() {
            let _ = svc.set_source_filter(&src.id, &filter);
        }
    }

    let existing_custom_nav: BTreeMap<String, String> = svc
        .list_custom_nav()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|n| Some((n.id, n.url?)))
        .collect();

    for nav in &cfg.custom_nav {
        if nav.id.trim().is_empty() || nav.title.trim().is_empty() || nav.url.trim().is_empty() {
            continue;
        }
        let merged_url = merge_redacted_url(
            &nav.url,
            existing_custom_nav.get(&nav.id).map(String::as_str),
        );
        let input = CustomNavInput {
            category: Some(nav.category.clone()),
            title: nav.title.clone(),
            url: Some(merged_url),
            description: Some(nav.description.clone()),
            tags: nav.tags.clone(),
            copy_value: None,
            copy_label: None,
            meta: None,
            note: None,
            detail: None,
        };
        let _ = svc.upsert_custom_nav_with_id(&nav.id, &input);
    }

    Ok(())
}

/// Exports user-defined portable sources (excluding plugin sources and `local_board`) and
/// custom nav entries from `info.db` into `<workspace>/.xcpc/info.toml`.
pub fn export_info_db_to_workspace(ws: &Workspace, svc: &InfoService) -> Result<(), String> {
    if ws.is_read_only() {
        return Ok(());
    }
    let sources: Vec<WorkspaceInfoSource> = svc
        .list_sources(None, false)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(is_portable_info_source)
        .filter_map(|s| {
            let url = xcpc_domain::redact_url(&s.url?);
            let config_json = s.config_json.as_deref().map(xcpc_domain::redact_json_str);
            let filter =
                if s.filter.exclude_keywords.is_empty() && s.filter.include_keywords.is_empty() {
                    None
                } else {
                    Some(WorkspaceInfoSourceFilter {
                        exclude_keywords: s.filter.exclude_keywords,
                        include_keywords: s.filter.include_keywords,
                    })
                };
            Some(WorkspaceInfoSource {
                id: s.id,
                kind: s.kind.as_str().to_owned(),
                name: s.name.resolve("zh").to_owned(),
                url,
                enabled: s.enabled,
                ttl_seconds: Some(s.ttl_seconds),
                filter,
                config_json,
            })
        })
        .collect();

    let custom_nav: Vec<WorkspaceCustomNavEntry> = svc
        .list_custom_nav()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|n| {
            let url = xcpc_domain::redact_url(&n.url?);
            Some(WorkspaceCustomNavEntry {
                id: n.id,
                category: n.category,
                title: n.title,
                url,
                description: n.description,
                tags: n.tags,
            })
        })
        .collect();

    let cfg = WorkspaceInfoConfig {
        schema_version: Some(WORKSPACE_CONFIG_SCHEMA_VERSION),
        sources,
        custom_nav,
    };
    ws.write_workspace_info_config(&cfg)
        .map_err(|e| e.to_string())
}

/// Computes missing repos and external plugins declared in `<workspace>/.xcpc/profile.toml`
/// relative to the local machine's `PluginManager`, ignoring built-ins (`codeforces`,
/// `atcoder`, `xcpc-official`).
pub fn compute_missing_extensions(
    ws: &Workspace,
    data_dir: &Path,
) -> Result<WorkspaceMissingExtensions, String> {
    let Some(profile) = ws.read_workspace_profile().map_err(|e| e.to_string())? else {
        return Ok(WorkspaceMissingExtensions {
            active: false,
            missing_repos: Vec::new(),
            missing_plugins: Vec::new(),
        });
    };
    let Some(ext) = profile.extensions else {
        return Ok(WorkspaceMissingExtensions {
            active: true,
            missing_repos: Vec::new(),
            missing_plugins: Vec::new(),
        });
    };

    let pm = PluginManager::new(data_dir.to_path_buf());
    let installed_ids: HashSet<String> = pm
        .list_plugins()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.manifest.id.to_ascii_lowercase())
        .collect();
    let configured_repo_urls: HashSet<String> = pm
        .list_repos()
        .unwrap_or_default()
        .into_iter()
        .map(|r| xcpc_domain::redact_url(r.url.trim()))
        .collect();
    let official_url = official_repo_url();

    let mut seen_repos = HashSet::new();
    let missing_repos: Vec<WorkspaceExtensionRepo> = ext
        .repos
        .into_iter()
        .filter(|r| {
            let url = r.url.trim();
            let normalized = xcpc_domain::redact_url(url);
            !url.is_empty()
                && normalized != official_url
                && !configured_repo_urls.contains(&normalized)
                && seen_repos.insert(normalized)
        })
        .collect();

    let mut seen_plugins = HashSet::new();
    let missing_plugins: Vec<WorkspaceExtensionPlugin> = ext
        .plugins
        .into_iter()
        .filter(|p| {
            let id = p.id.trim().to_ascii_lowercase();
            !id.is_empty()
                && !is_builtin_plugin_id(&id)
                && !installed_ids.contains(&id)
                && seen_plugins.insert(id)
        })
        .collect();

    Ok(WorkspaceMissingExtensions {
        active: true,
        missing_repos,
        missing_plugins,
    })
}

/// Snapshots the local machine's installed external plugins and configured repos into
/// [`WorkspaceExtensionsProfile`] (excluding built-in plugins).
pub fn snapshot_extensions_profile(data_dir: &Path) -> WorkspaceExtensionsProfile {
    let pm = PluginManager::new(data_dir.to_path_buf());
    let repos = pm
        .list_repos()
        .unwrap_or_default()
        .into_iter()
        .map(|r| WorkspaceExtensionRepo {
            name: r.name.unwrap_or_default(),
            url: xcpc_domain::redact_url(&r.url),
        })
        .collect();
    let mut plugins: Vec<WorkspaceExtensionPlugin> = pm
        .list_plugins()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            !matches!(p.origin, xcpc_plugin::PluginOrigin::Builtin)
                && !is_builtin_plugin_id(&p.manifest.id)
        })
        .map(|p| WorkspaceExtensionPlugin {
            id: p.manifest.id,
            enabled: p.enabled,
        })
        .collect();
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    WorkspaceExtensionsProfile { repos, plugins }
}

impl State {
    /// Returns whether portable `.xcpc/` workspace config is currently active for the open workspace.
    pub fn workspace_profile_active(&self) -> bool {
        self.session.core.lock().unwrap().workspace_profile_active
    }

    /// Reads the active workspace's `.xcpc/profile.toml` if workspace profile sync is active.
    pub(crate) fn active_workspace_profile(&self) -> Option<WorkspaceProfile> {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        if !active {
            return None;
        }
        ws?.read_workspace_profile().ok().flatten()
    }

    /// Called by `install_workspace`: activates workspace profile if `.xcpc/profile.toml` or
    /// `.xcpc/info.toml` exists, and merges accounts and custom info into `<dataDir>`.
    pub(crate) fn sync_workspace_on_open(&self, ws: &Workspace) {
        let active = ws.has_workspace_profile_files();
        {
            let mut core = self.session.core.lock().unwrap();
            if core
                .workspace
                .as_ref()
                .is_some_and(|cur| cur.root() == ws.root())
            {
                core.workspace_profile_active = active;
            }
        }

        let Some(ref data_dir) = self.data_dir else {
            return;
        };

        if active {
            if let Ok(Some(profile)) = ws.read_workspace_profile() {
                apply_workspace_profile_accounts_to_sync(&profile, data_dir);
            }
            let db_path = data_dir.join(DB_FILENAME);
            if let Ok(svc) = InfoService::open(&db_path) {
                let _ = sync_workspace_info_into_db(ws, &svc);
            }
        }

        if !ws.is_read_only() {
            if !active {
                let db_path = data_dir.join(DB_FILENAME);
                if db_path.is_file() {
                    let _ = xcpc_info::InfoDb::open(&db_path);
                }
            }
            let _ = crate::vp_store::import_legacy_vp_export(ws, data_dir);
        }
    }

    /// Status of workspace portable config (`.xcpc/`) for the currently open workspace.
    pub fn workspace_profile_status(&self) -> WorkspaceProfileResultJs {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        let Some(ws) = ws else {
            return WorkspaceProfileResultJs::ok(WorkspaceProfileStatusJs::from(
                WorkspaceProfileStatus {
                    active: false,
                    has_profile_file: false,
                    has_info_file: false,
                    has_theme_file: false,
                    gitignore_ignores_xcpc: false,
                    read_only: false,
                },
            ));
        };
        WorkspaceProfileResultJs::ok(WorkspaceProfileStatusJs::from(WorkspaceProfileStatus {
            active,
            has_profile_file: ws.root().join(WORKSPACE_PROFILE_REL_PATH).is_file(),
            has_info_file: ws.root().join(WORKSPACE_INFO_REL_PATH).is_file(),
            has_theme_file: ws.root().join(WORKSPACE_THEME_REL_PATH).is_file(),
            gitignore_ignores_xcpc: gitignore_ignores_whole_xcpc(ws.root()),
            read_only: ws.is_read_only(),
        }))
    }

    /// Enables or disables saving personal config into the active workspace's `.xcpc/` directory.
    ///
    /// - Enabling snapshots current non-sensitive global config into `.xcpc/profile.toml` (and
    ///   `.xcpc/info.toml` if any custom sources/nav exist) and activates write-back.
    /// - Disabling stops write-back without deleting existing `.xcpc/*` files.
    pub fn set_workspace_profile_enabled(&self, enabled: bool) -> WorkspaceProfileResultJs {
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return WorkspaceProfileResultJs::err("no_workspace", "请先打开工作区。");
        };
        if !enabled {
            self.session.core.lock().unwrap().workspace_profile_active = false;
            return self.workspace_profile_status();
        }
        if ws.is_read_only() {
            return WorkspaceProfileResultJs::err(
                "read_only",
                "工作区以只读方式打开，无法写入 .xcpc/ 配置。",
            );
        }

        let (prefs, practice) = {
            let core = self.session.core.lock().unwrap();
            (core.prefs.app.clone(), core.prefs.practice.clone())
        };
        let theme_preset = theme_config::load_theme_overrides(self.data_dir.as_deref()).preset;
        let accounts = self
            .data_dir
            .as_deref()
            .and_then(|d| SyncConfig::load(d).ok())
            .map(|c| c.handles)
            .unwrap_or_default();
        let extensions = self.data_dir.as_deref().map(snapshot_extensions_profile);

        let profile = WorkspaceProfile {
            schema_version: Some(WORKSPACE_CONFIG_SCHEMA_VERSION),
            practice: Some(practice_config_to_profile(&practice)),
            appearance: Some(app_prefs_to_appearance_profile(&prefs, theme_preset)),
            accounts,
            extensions,
        };
        if let Err(e) = ws.write_workspace_profile(&profile) {
            return WorkspaceProfileResultJs::err(e.code(), e.to_string());
        }

        if let Some(ref data_dir) = self.data_dir
            && let Ok(svc) = InfoService::open(data_dir.join(DB_FILENAME))
        {
            let _ = export_info_db_to_workspace(&ws, &svc);
        }

        self.session.core.lock().unwrap().workspace_profile_active = true;
        self.workspace_profile_status()
    }

    /// Returns missing repos and external plugins declared in `.xcpc/profile.toml` compared
    /// to the local machine's installed extensions (ignoring built-ins).
    pub fn workspace_missing_extensions(&self) -> WorkspaceMissingExtensionsResultJs {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        let (Some(ws), Some(data_dir)) = (ws, self.data_dir.as_deref()) else {
            return WorkspaceMissingExtensionsResultJs::ok(WorkspaceMissingExtensionsJs::default());
        };
        if !active {
            return WorkspaceMissingExtensionsResultJs::ok(WorkspaceMissingExtensionsJs::default());
        }
        match compute_missing_extensions(&ws, data_dir) {
            Ok(diff) => {
                WorkspaceMissingExtensionsResultJs::ok(WorkspaceMissingExtensionsJs::from(diff))
            }
            Err(e) => WorkspaceMissingExtensionsResultJs::err("invalid_profile", e),
        }
    }

    /// Writes portable `[appearance]` changes back to `.xcpc/profile.toml` when active & writable.
    pub(crate) fn write_back_workspace_appearance(
        &self,
        prefs: &AppPrefsJs,
        theme_preset: Option<String>,
    ) {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        if !active {
            return;
        }
        let Some(ws) = ws.filter(|w| !w.is_read_only()) else {
            return;
        };
        let _ = ws.update_workspace_profile(|profile| -> Result<(), std::convert::Infallible> {
            let existing_preset = profile
                .appearance
                .as_ref()
                .and_then(|a| a.theme_preset.clone());
            profile.appearance = Some(app_prefs_to_appearance_profile(
                prefs,
                theme_preset.or(existing_preset),
            ));
            Ok(())
        });
    }

    /// Writes `appearance.theme_preset` back to `.xcpc/profile.toml` when active & writable.
    pub(crate) fn write_back_workspace_theme_preset(&self, preset: &str) {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        if !active {
            return;
        }
        let Some(ws) = ws.filter(|w| !w.is_read_only()) else {
            return;
        };
        let _ = ws.update_workspace_profile(|profile| -> Result<(), std::convert::Infallible> {
            let mut app = profile.appearance.take().unwrap_or_default();
            app.theme_preset = Some(preset.to_owned());
            profile.appearance = Some(app);
            Ok(())
        });
    }

    /// Writes portable `[practice]` changes back to `.xcpc/profile.toml` when active & writable.
    pub(crate) fn write_back_workspace_practice(&self, config: &PracticeConfig) {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        if !active {
            return;
        }
        let Some(ws) = ws.filter(|w| !w.is_read_only()) else {
            return;
        };
        let next_practice = practice_config_to_profile(config);
        let _ = ws.update_workspace_profile(|profile| -> Result<(), std::convert::Infallible> {
            profile.practice = Some(next_practice);
            Ok(())
        });
    }

    /// Writes public OJ handles back to `.xcpc/profile.toml` `[accounts]` when active & writable.
    pub(crate) fn write_back_workspace_accounts(&self) {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        if !active {
            return;
        }
        let (Some(ws), Some(data_dir)) =
            (ws.filter(|w| !w.is_read_only()), self.data_dir.as_deref())
        else {
            return;
        };
        let Ok(cfg) = SyncConfig::load(data_dir) else {
            return;
        };
        let _ = ws.update_workspace_profile(|profile| -> Result<(), std::convert::Infallible> {
            profile.accounts = cfg.handles;
            Ok(())
        });
    }

    /// Writes installed external plugins & repos back to `.xcpc/profile.toml` `[extensions]`.
    pub(crate) fn write_back_workspace_extensions(&self) {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        if !active {
            return;
        }
        let (Some(ws), Some(data_dir)) =
            (ws.filter(|w| !w.is_read_only()), self.data_dir.as_deref())
        else {
            return;
        };
        let ext = snapshot_extensions_profile(data_dir);
        let _ = ws.update_workspace_profile(|profile| -> Result<(), std::convert::Infallible> {
            profile.extensions = Some(ext);
            Ok(())
        });
    }

    /// Writes custom info sources & custom nav back to `.xcpc/info.toml` when active & writable.
    pub(crate) fn write_back_workspace_info(&self, svc: &InfoService) {
        let (active, ws) = {
            let core = self.session.core.lock().unwrap();
            (core.workspace_profile_active, core.workspace.clone())
        };
        if !active {
            return;
        }
        let Some(ws) = ws.filter(|w| !w.is_read_only()) else {
            return;
        };
        let _ = export_info_db_to_workspace(&ws, svc);
    }
}

#[cfg(test)]
mod redaction_tests {
    use super::*;
    use xcpc_info::{CustomNavInput, InfoSource, LocalizedText, SourceFilter, SourceKind};

    #[test]
    fn export_info_db_to_workspace_redacts_secrets_and_preserves_non_secret_settings() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
        let svc = InfoService::open_in_memory().unwrap();

        let source = InfoSource {
            id: "feed:secret-test".to_owned(),
            kind: SourceKind::FeedUrl,
            name: LocalizedText::Plain("Secret Feed".to_owned()),
            url: Some(
                "https://alice:s3cr3t@feeds.example.com/rss?category=icpc&token=tok_123&page=1&api_key=k_456"
                    .to_owned(),
            ),
            plugin_id: None,
            enabled: true,
            ttl_seconds: 1800,
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: Some(
                serde_json::json!({
                    "selector": ".entry",
                    "limit": 25,
                    "headers": {
                        "Authorization": "Bearer super-secret-jwt",
                        "X-API-Key": "header-secret",
                        "User-Agent": "xcpc-workstation/1.0"
                    },
                    "proxy": "http://bob:hunter2@127.0.0.1:7890",
                    "cookie": "session=xyz",
                    "webhook_secret": "whsec_999"
                })
                .to_string(),
            ),
            filter: SourceFilter {
                exclude_keywords: vec!["spam".to_owned()],
                include_keywords: vec!["icpc".to_owned()],
            },
            created_at: 1,
        };
        svc.db().upsert_source(&source).unwrap();

        svc.add_custom_nav(&CustomNavInput {
            category: Some("tools".to_owned()),
            title: "Private Portal".to_owned(),
            url: Some(
                "https://user:pw123@portal.example.com/home?tab=contests&access_token=at_789"
                    .to_owned(),
            ),
            description: Some("Team portal".to_owned()),
            tags: vec!["team".to_owned()],
            copy_value: None,
            copy_label: None,
            meta: None,
            note: None,
            detail: None,
        })
        .unwrap();

        export_info_db_to_workspace(&ws, &svc).unwrap();

        let raw_toml = std::fs::read_to_string(dir.path().join(".xcpc/info.toml")).unwrap();
        for forbidden in [
            "alice",
            "s3cr3t",
            "tok_123",
            "k_456",
            "super-secret-jwt",
            "header-secret",
            "bob",
            "hunter2",
            "session=xyz",
            "whsec_999",
            "pw123",
            "at_789",
        ] {
            assert!(
                !raw_toml.contains(forbidden),
                "exported .xcpc/info.toml leaked secret {forbidden:?}:\n{raw_toml}"
            );
        }

        let exported = ws
            .read_workspace_info_config()
            .unwrap()
            .expect("info.toml should be written");
        assert_eq!(exported.sources.len(), 1);
        assert_eq!(
            exported.sources[0].url,
            "https://[REDACTED]@feeds.example.com/rss?category=icpc&token=[REDACTED]&page=1&api_key=[REDACTED]"
        );
        let cfg_val: serde_json::Value =
            serde_json::from_str(exported.sources[0].config_json.as_deref().unwrap()).unwrap();
        assert_eq!(cfg_val["selector"], ".entry");
        assert_eq!(cfg_val["limit"], 25);
        assert_eq!(cfg_val["headers"]["User-Agent"], "xcpc-workstation/1.0");
        assert_eq!(cfg_val["headers"]["Authorization"], "[REDACTED]");
        assert_eq!(cfg_val["headers"]["X-API-Key"], "[REDACTED]");
        assert_eq!(cfg_val["proxy"], "http://[REDACTED]@127.0.0.1:7890");
        assert_eq!(cfg_val["cookie"], "[REDACTED]");
        assert_eq!(cfg_val["webhook_secret"], "[REDACTED]");

        assert_eq!(exported.custom_nav.len(), 1);
        assert_eq!(
            exported.custom_nav[0].url,
            "https://[REDACTED]@portal.example.com/home?tab=contests&access_token=[REDACTED]"
        );
    }

    #[test]
    fn sync_workspace_info_preserves_local_credentials_and_applies_non_secret_updates() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
        let svc = InfoService::open_in_memory().unwrap();

        let original_url = "https://alice:s3cr3t@feeds.example.com/rss?category=icpc&token=tok_123&page=1&api_key=k_456";
        let source = InfoSource {
            id: "feed:roundtrip-secret".to_owned(),
            kind: SourceKind::FeedUrl,
            name: LocalizedText::Plain("Original Feed".to_owned()),
            url: Some(original_url.to_owned()),
            plugin_id: None,
            enabled: true,
            ttl_seconds: 1800,
            etag: None,
            last_modified: None,
            body_hash: None,
            last_synced_at: None,
            last_error: None,
            consecutive_failures: 0,
            next_retry_at: None,
            config_json: Some(
                serde_json::json!({
                    "selector": ".entry",
                    "limit": 25,
                    "headers": {
                        "Authorization": "Bearer super-secret-jwt",
                        "X-API-Key": "header-secret",
                        "User-Agent": "xcpc-workstation/1.0"
                    },
                    "proxy": "http://bob:hunter2@127.0.0.1:7890",
                    "cookie": "session=xyz",
                    "nested": {
                        "webhook_secret": "whsec_999",
                        "timeout_ms": 5000
                    }
                })
                .to_string(),
            ),
            filter: SourceFilter {
                exclude_keywords: vec!["spam".to_owned()],
                include_keywords: vec!["icpc".to_owned()],
            },
            created_at: 1,
        };
        svc.db().upsert_source(&source).unwrap();

        export_info_db_to_workspace(&ws, &svc).unwrap();

        // Simulate teammate editing non-secret fields in .xcpc/info.toml while keeping redacted secrets.
        let mut exported = ws.read_workspace_info_config().unwrap().unwrap();
        assert_eq!(exported.sources.len(), 1);
        exported.sources[0].name = "Updated Feed Name".to_owned();
        exported.sources[0].filter = Some(WorkspaceInfoSourceFilter {
            exclude_keywords: vec!["ads".to_owned(), "promo".to_owned()],
            include_keywords: vec!["ccpc".to_owned()],
        });
        let mut cfg_val: serde_json::Value =
            serde_json::from_str(exported.sources[0].config_json.as_deref().unwrap()).unwrap();
        cfg_val["selector"] = serde_json::json!(".article");
        cfg_val["limit"] = serde_json::json!(50);
        cfg_val["headers"]["User-Agent"] = serde_json::json!("xcpc-workstation/2.0");
        cfg_val["nested"]["timeout_ms"] = serde_json::json!(8000);
        exported.sources[0].config_json = Some(cfg_val.to_string());
        ws.write_workspace_info_config(&exported).unwrap();

        // Reopen sync on the same machine must preserve local credentials and apply non-secret edits.
        sync_workspace_info_into_db(&ws, &svc).unwrap();

        let synced = svc
            .db()
            .get_source("feed:roundtrip-secret")
            .unwrap()
            .expect("source should exist");
        assert_eq!(synced.name.resolve("zh"), "Updated Feed Name");
        assert_eq!(synced.url.as_deref(), Some(original_url));
        assert_eq!(synced.filter.exclude_keywords, vec!["ads", "promo"]);
        assert_eq!(synced.filter.include_keywords, vec!["ccpc"]);

        let synced_cfg: serde_json::Value =
            serde_json::from_str(synced.config_json.as_deref().unwrap()).unwrap();
        assert_eq!(synced_cfg["selector"], ".article");
        assert_eq!(synced_cfg["limit"], 50);
        assert_eq!(
            synced_cfg["headers"]["Authorization"],
            "Bearer super-secret-jwt"
        );
        assert_eq!(synced_cfg["headers"]["X-API-Key"], "header-secret");
        assert_eq!(synced_cfg["headers"]["User-Agent"], "xcpc-workstation/2.0");
        assert_eq!(synced_cfg["proxy"], "http://bob:hunter2@127.0.0.1:7890");
        assert_eq!(synced_cfg["cookie"], "session=xyz");
        assert_eq!(synced_cfg["nested"]["webhook_secret"], "whsec_999");
        assert_eq!(synced_cfg["nested"]["timeout_ms"], 8000);

        // Opening on a new machine with an empty info.db imports the redacted entry as-is.
        let fresh_svc = InfoService::open_in_memory().unwrap();
        sync_workspace_info_into_db(&ws, &fresh_svc).unwrap();
        let imported = fresh_svc
            .db()
            .get_source("feed:roundtrip-secret")
            .unwrap()
            .expect("source should be imported on a new machine");
        assert_eq!(
            imported.url.as_deref(),
            Some(
                "https://[REDACTED]@feeds.example.com/rss?category=icpc&token=[REDACTED]&page=1&api_key=[REDACTED]"
            )
        );
        let imported_cfg: serde_json::Value =
            serde_json::from_str(imported.config_json.as_deref().unwrap()).unwrap();
        assert_eq!(
            imported_cfg["headers"]["Authorization"],
            xcpc_domain::REDACTED_PLACEHOLDER
        );
    }

    #[test]
    fn sync_workspace_info_preserves_custom_nav_secret_query_params() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
        let svc = InfoService::open_in_memory().unwrap();

        let original_nav_url = "https://user:pw123@portal.example.com/home?tab=contests&access_token=at_789&api_key=k_999";
        let added = svc
            .add_custom_nav(&CustomNavInput {
                category: Some("tools".to_owned()),
                title: "Private Portal".to_owned(),
                url: Some(original_nav_url.to_owned()),
                description: Some("Team portal".to_owned()),
                tags: vec!["team".to_owned()],
                copy_value: None,
                copy_label: None,
                meta: None,
                note: None,
                detail: None,
            })
            .unwrap();

        export_info_db_to_workspace(&ws, &svc).unwrap();

        // Update non-secret nav metadata in .xcpc/info.toml while URL remains redacted.
        let mut exported = ws.read_workspace_info_config().unwrap().unwrap();
        assert_eq!(exported.custom_nav.len(), 1);
        assert_eq!(
            exported.custom_nav[0].url,
            "https://[REDACTED]@portal.example.com/home?tab=contests&access_token=[REDACTED]&api_key=[REDACTED]"
        );
        exported.custom_nav[0].title = "Team Portal v2".to_owned();
        exported.custom_nav[0].description = "Updated description".to_owned();
        ws.write_workspace_info_config(&exported).unwrap();

        sync_workspace_info_into_db(&ws, &svc).unwrap();

        let navs = svc.list_custom_nav().unwrap();
        let synced_nav = navs
            .into_iter()
            .find(|n| n.id == added.id)
            .expect("custom nav should exist");
        assert_eq!(synced_nav.title, "Team Portal v2");
        assert_eq!(synced_nav.description, "Updated description");
        assert_eq!(synced_nav.url.as_deref(), Some(original_nav_url));
    }

    #[test]
    fn snapshot_extensions_profile_redacts_repo_credentials_and_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();

        let pm = PluginManager::new(data_dir.clone());
        pm.add_repo(
            "https://alice:s3cr3t@plugins.example.com/index.json?channel=stable&token=tok_abc&api_key=key_xyz",
            Some("Private Team Repo".to_owned()),
        )
        .unwrap();
        pm.add_repo(
            "https://public.example.com/index.json",
            Some("Public Repo".to_owned()),
        )
        .unwrap();

        let ext = snapshot_extensions_profile(&data_dir);
        let profile = WorkspaceProfile {
            schema_version: Some(WORKSPACE_CONFIG_SCHEMA_VERSION),
            practice: None,
            appearance: None,
            accounts: BTreeMap::new(),
            extensions: Some(ext.clone()),
        };
        ws.write_workspace_profile(&profile).unwrap();

        let raw_toml = std::fs::read_to_string(dir.path().join(".xcpc/profile.toml")).unwrap();
        for forbidden in ["alice", "s3cr3t", "tok_abc", "key_xyz"] {
            assert!(
                !raw_toml.contains(forbidden),
                "exported .xcpc/profile.toml leaked secret {forbidden:?}:\n{raw_toml}"
            );
        }

        let private_repo = ext
            .repos
            .iter()
            .find(|r| r.name == "Private Team Repo")
            .expect("private repo should be present");
        assert_eq!(
            private_repo.url,
            "https://[REDACTED]@plugins.example.com/index.json?channel=stable&token=[REDACTED]&api_key=[REDACTED]"
        );

        let public_repo = ext
            .repos
            .iter()
            .find(|r| r.name == "Public Repo")
            .expect("public repo should be present");
        assert_eq!(public_repo.url, "https://public.example.com/index.json");
    }

    #[test]
    fn compute_missing_extensions_matches_configured_private_repo_against_redacted_profile() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();

        let pm = PluginManager::new(data_dir.clone());
        pm.add_repo(
            "https://alice:s3cr3t@plugins.example.com/index.json?channel=stable&token=tok_abc",
            Some("Private Team Repo".to_owned()),
        )
        .unwrap();

        let mut ext = snapshot_extensions_profile(&data_dir);
        ext.repos.push(WorkspaceExtensionRepo {
            name: "Unconfigured Repo".to_owned(),
            url: "https://[REDACTED]@other.example.com/index.json?token=[REDACTED]".to_owned(),
        });

        let profile = WorkspaceProfile {
            schema_version: Some(WORKSPACE_CONFIG_SCHEMA_VERSION),
            practice: None,
            appearance: None,
            accounts: BTreeMap::new(),
            extensions: Some(ext),
        };
        ws.write_workspace_profile(&profile).unwrap();

        let diff = compute_missing_extensions(&ws, &data_dir).unwrap();
        assert!(diff.active);
        assert_eq!(diff.missing_repos.len(), 1);
        assert_eq!(diff.missing_repos[0].name, "Unconfigured Repo");
    }

    #[test]
    fn sync_workspace_on_open_imports_legacy_vp_export_and_respects_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let ws_dir = dir.path().join("ws");
        std::fs::create_dir_all(&data_dir).unwrap();
        let ws = xcpc_storage::init_workspace(&ws_dir).unwrap();

        // Pre-populate an existing VP session file that must never be overwritten.
        let existing_session = xcpc_storage::WorkspaceVpSessionFile {
            schema_version: xcpc_storage::VP_SCHEMA_VERSION,
            id: "vp-existing".to_owned(),
            contest_id: "c-keep".to_owned(),
            contest_title: "Keep Existing Title".to_owned(),
            team_name: "Original Team".to_owned(),
            started_at: 1_700_000_001,
            ended_at: None,
            elapsed_seconds: 999,
            apply_freeze: true,
            rule_set: "original".to_owned(),
            final_rank: None,
            final_medal: None,
            solved_count: 1,
            penalty_minutes: 20,
            runs: Vec::new(),
            extra: BTreeMap::new(),
        };
        ws.write_vp_session(&existing_session).unwrap();
        let existing_path = ws.root().join("training/vp/vp-existing.json");
        let existing_bytes_before = std::fs::read(&existing_path).unwrap();

        // Write <dataDir>/legacy-vp-export.json containing:
        // 1) a legacy ID requiring sanitization ("vp:legacy/1"),
        // 2) a colliding ID matching the existing file ("vp-existing").
        let export_file = xcpc_info::LegacyVpExportFile {
            schema_version: xcpc_info::LEGACY_VP_EXPORT_SCHEMA_VERSION,
            exported_at: 1_700_000_999,
            sessions: vec![
                xcpc_info::LegacyVpSessionRecord {
                    id: "vp:legacy/1".to_owned(),
                    contest_id: "c-hz".to_owned(),
                    contest_title: "Hangzhou Regional".to_owned(),
                    team_name: "Legacy Team".to_owned(),
                    started_at: 1_700_000_100,
                    ended_at: Some(1_700_018_100),
                    elapsed_seconds: 18_000,
                    apply_freeze: true,
                    rule_set: "icpc".to_owned(),
                    final_rank: Some(5),
                    final_medal: Some("gold".to_owned()),
                    solved_count: 8,
                    penalty_minutes: 720,
                    runs: vec![xcpc_info::LegacyVpRunRecord {
                        id: "run-1".to_owned(),
                        problem_index: 0,
                        timestamp_seconds: 600,
                        status: "AC".to_owned(),
                        source: "manual".to_owned(),
                        external_run_id: None,
                    }],
                },
                xcpc_info::LegacyVpSessionRecord {
                    id: "vp-existing".to_owned(),
                    contest_id: "c-overwrite".to_owned(),
                    contest_title: "Should Not Overwrite".to_owned(),
                    team_name: "Clobber Team".to_owned(),
                    started_at: 1_700_000_200,
                    ended_at: None,
                    elapsed_seconds: 10,
                    apply_freeze: false,
                    rule_set: "original".to_owned(),
                    final_rank: None,
                    final_medal: None,
                    solved_count: 0,
                    penalty_minutes: 0,
                    runs: Vec::new(),
                },
            ],
        };
        let export_path = data_dir.join(xcpc_info::LEGACY_VP_EXPORT_FILENAME);
        let imported_path = data_dir.join(xcpc_info::LEGACY_VP_EXPORT_IMPORTED_FILENAME);
        std::fs::write(
            &export_path,
            serde_json::to_vec_pretty(&export_file).unwrap(),
        )
        .unwrap();

        let state = crate::state::State::new_with_sources(Some(data_dir.clone()), None, dir.path());

        // 1. Read-only workspace open must NOT mutate training/vp/ or rename the export file.
        let ro_ws = Workspace::open(&ws_dir, true).unwrap();
        state.sync_workspace_on_open(&ro_ws);
        assert!(export_path.is_file());
        assert!(!imported_path.exists());
        assert!(ro_ws.read_vp_session("vp-legacy-1").unwrap().is_none());
        assert_eq!(
            std::fs::read(&existing_path).unwrap(),
            existing_bytes_before
        );

        // 2. Writable workspace open imports missing sessions, sanitizes IDs, skips existing files,
        //    and archives legacy-vp-export.json -> legacy-vp-export.imported.json.
        state.sync_workspace_on_open(&ws);
        assert!(!export_path.exists());
        assert!(imported_path.is_file());

        let imported = ws
            .read_vp_session("vp-legacy-1")
            .unwrap()
            .expect("sanitized legacy session should be imported");
        assert_eq!(imported.contest_id, "c-hz");
        assert_eq!(imported.team_name, "Legacy Team");
        assert_eq!(imported.final_medal.as_deref(), Some("gold"));
        assert_eq!(imported.runs.len(), 1);
        assert_eq!(imported.runs[0].id, "run-1");

        // Existing file bytes must remain completely untouched.
        assert_eq!(
            std::fs::read(&existing_path).unwrap(),
            existing_bytes_before
        );

        // 3. Subsequent sync is an idempotent no-op.
        state.sync_workspace_on_open(&ws);
        assert!(imported_path.is_file());
        assert_eq!(ws.list_vp_sessions().unwrap().len(), 2);
    }

    #[test]
    fn concurrent_desktop_profile_write_backs_preserve_all_sections() {
        use std::sync::{Arc, Barrier};
        use std::thread;

        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let ws_dir = dir.path().join("ws");
        let ws = xcpc_storage::init_workspace(&ws_dir).unwrap();

        let mut sync_cfg = SyncConfig::default();
        sync_cfg
            .handles
            .insert("codeforces".to_owned(), "tourist".to_owned());
        sync_cfg.save(&data_dir).unwrap();

        let state = Arc::new(crate::state::State::new_with_sources(
            Some(data_dir),
            None,
            dir.path(),
        ));
        {
            let mut core = state.session.core.lock().unwrap();
            core.workspace = Some(ws.clone());
            core.workspace_profile_active = true;
        }

        let barrier = Arc::new(Barrier::new(4));
        let mut handles = Vec::new();

        {
            let state = Arc::clone(&state);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                let prefs = AppPrefsJs {
                    language: Some("en".to_owned()),
                    ..Default::default()
                };
                state.write_back_workspace_appearance(&prefs, Some("paper".to_owned()));
            }));
        }
        {
            let state = Arc::clone(&state);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                let cfg = PracticeConfig {
                    source_file_template: "{problem}.cpp".to_owned(),
                    ..Default::default()
                };
                state.write_back_workspace_practice(&cfg);
            }));
        }
        {
            let state = Arc::clone(&state);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                state.write_back_workspace_accounts();
            }));
        }
        {
            let state = Arc::clone(&state);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                state.write_back_workspace_extensions();
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        let profile = ws
            .read_workspace_profile()
            .unwrap()
            .expect("profile.toml must exist");
        assert_eq!(
            profile
                .appearance
                .as_ref()
                .and_then(|a| a.language.as_deref()),
            Some("en")
        );
        assert_eq!(
            profile
                .appearance
                .as_ref()
                .and_then(|a| a.theme_preset.as_deref()),
            Some("paper")
        );
        assert_eq!(
            profile
                .practice
                .as_ref()
                .and_then(|p| p.source_file_template.as_deref()),
            Some("{problem}.cpp")
        );
        assert_eq!(
            profile.accounts.get("codeforces").map(String::as_str),
            Some("tourist")
        );
        assert!(profile.extensions.is_some());
    }
}
