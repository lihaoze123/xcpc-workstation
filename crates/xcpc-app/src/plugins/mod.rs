//! Phase 4A desktop bridge helpers: plugin management, credentials,
//! decentralized repo catalogs, OJ sync, runtime SDK, CLI helpers, and watcher.

mod cli;
mod overview;
mod runtime;
mod watcher;

use std::path::PathBuf;
use std::sync::Arc;

use xcpc_plugin::{PluginCapability, PluginOrigin, RepoPluginEntry, UreqHttpClient};
use xcpc_sync::SyncEngine;

use crate::state::State;
use crate::types::{RepoPluginEntryJs, RepoPluginPermissionJs};

pub use cli::{
    ExportPdfSource, OjPlatformMetadata, PluginInstallTarget, PluginScaffoldOutcome,
    WorkspacePluginSyncError, WorkspacePluginSyncFailure, WorkspacePluginSyncOutcome,
    add_plugin_repo, build_contest_export_context, build_export_context,
    build_problem_export_context, check_plugin_dir, classify_plugin_install_target,
    export_builtin_plugin_copy, fetch_plugin_repo_catalogs, init_plugin_scaffold,
    install_plugin_target, link_plugin_dir, list_oj_platforms_metadata, list_plugin_repos,
    list_plugin_template_mounts, list_plugins, list_tools, pack_plugin_dir,
    plugin_workspace_permissions, remove_plugin_repo, run_plugin_exporter, run_plugin_importer,
    run_tool, set_plugin_enabled, sync_workspace_plugins, test_plugin_dir, trust_plugin,
    uninstall_plugin, unlink_plugin, write_plugin_export_output,
};
pub(crate) use watcher::PluginFileWatcher;

pub(crate) fn origin_str(origin: PluginOrigin) -> &'static str {
    match origin {
        PluginOrigin::Builtin => "builtin",
        PluginOrigin::LocalOverride => "local_override",
        PluginOrigin::Local => "local",
    }
}

pub(crate) fn capability_str(cap: PluginCapability) -> &'static str {
    match cap {
        PluginCapability::OjSource => "oj_source",
        PluginCapability::Tool => "tool",
        PluginCapability::Commands => "commands",
        PluginCapability::Importer => "importer",
        PluginCapability::Exporter => "exporter",
        PluginCapability::Credentials => "credentials",
        PluginCapability::Template => "template",
        PluginCapability::TrainingPack => "training_pack",
        PluginCapability::InfoSource => "info_source",
        PluginCapability::KnowledgePack => "knowledge_pack",
    }
}

pub(crate) fn provides_strs(provides: &[xcpc_plugin::InfoProvides]) -> Vec<String> {
    provides.iter().map(|p| p.as_str().to_owned()).collect()
}

pub(crate) fn repo_entry_js(p: RepoPluginEntry) -> RepoPluginEntryJs {
    RepoPluginEntryJs {
        capabilities: p
            .capabilities
            .iter()
            .map(|c| capability_str(*c).to_owned())
            .collect(),
        provides: provides_strs(&p.provides),
        permissions: p.permissions.map(|perm| RepoPluginPermissionJs {
            domains: perm.domains,
            workspace_read: perm.workspace_read,
            workspace_write: perm.workspace_write,
        }),
        id: p.id,
        name: p.name,
        version: p.version,
        description: p.description,
        download_url: p.download_url,
        sha256: p.sha256,
        has_ui: p.has_ui,
        official: p.official,
    }
}

impl State {
    pub fn effective_data_dir(&self) -> Result<PathBuf, String> {
        self.data_dir
            .clone()
            .or_else(xcpc_sync::default_data_dir)
            .ok_or_else(|| "data directory is not configured".to_owned())
    }

    pub(crate) fn sync_engine(&self) -> Result<SyncEngine, String> {
        let dir = self.effective_data_dir()?;
        Ok(SyncEngine::new(
            dir,
            Arc::new(UreqHttpClient::new()),
            Arc::clone(&self.services.credentials),
        ))
    }
}
