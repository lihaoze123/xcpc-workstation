//! Plugin management CLI (`xcpc plugin list|install|uninstall|enable|disable|trust|export|init|link|unlink|check|pack|test|repo|sync-workspace`).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Subcommand, ValueEnum};
use serde_json::json;

use crate::Cli;
use crate::cli_common::{Fatal, exit_code_for_ok, open_workspace, resolve_data_dir};

#[derive(Subcommand)]
pub(crate) enum PluginCommand {
    /// List all built-in and locally installed plugins.
    List,
    /// Install a plugin from a local directory, `.zip` archive, or subscribed repository plugin ID.
    Install {
        /// Path to a plugin directory / `.zip` archive, or a plugin ID from subscribed repositories.
        target: String,
    },
    /// Uninstall a locally installed plugin (or unlink a dev-linked plugin / revert a built-in override).
    Uninstall {
        /// Plugin ID to uninstall.
        id: String,
    },
    /// Enable a plugin by ID.
    Enable {
        /// Plugin ID.
        id: String,
    },
    /// Disable a plugin by ID.
    Disable {
        /// Plugin ID.
        id: String,
    },
    /// Trust an installed plugin that declares sensitive permissions (network, credentials, or workspace read).
    Trust {
        /// Plugin ID.
        id: String,
    },
    /// Export a built-in plugin to `<dataDir>/plugins/<id>/` for local customization.
    Export {
        /// Built-in plugin ID.
        id: String,
    },
    /// Scaffold a new plugin directory (plain JS by default, or Vite + TypeScript/JSX with `--vite`).
    Init {
        /// Target directory to scaffold into.
        dir: PathBuf,
        /// Plugin template kind (`tool`, `oj`, `template`, `training-pack`, `info-source`, or `knowledge-pack`).
        #[arg(long, default_value = "tool")]
        kind: PluginScaffoldKind,
        /// Generate a Vite + TypeScript/JSX project using `@xcpc-workstation/plugin-sdk`.
        #[arg(long)]
        vite: bool,
    },
    /// Link a local development plugin directory into `<dataDir>/plugins/<id>` for live hot reload.
    Link {
        /// Path to the local plugin directory containing `manifest.toml`.
        dir: PathBuf,
    },
    /// Unlink a registered development plugin without deleting its source directory.
    Unlink {
        /// Plugin ID to unlink.
        id: String,
    },
    /// Validate a plugin directory (manifest, sandbox paths, QuickJS dry-run exports, and optional `ui.js`).
    Check {
        /// Path to the plugin directory (e.g. `dist/`).
        dir: PathBuf,
    },
    /// Check and pack a plugin directory into a clean distributable `.zip` with SHA-256 checksum.
    Pack {
        /// Path to the plugin directory (e.g. `dist/`).
        dir: PathBuf,
        /// Optional output `.zip` path (defaults to `<parent>/<id>-<version>.zip`).
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
    },
    /// Run a local plugin directory directly without installing it.
    Test {
        /// Path to the local plugin directory.
        dir: PathBuf,
        /// Exported function name to invoke (defaults to `verify` for OJ plugins or `runTool` for tools).
        action: Option<String>,
        /// JSON arguments passed to the exported function (array of args, or single JSON value).
        #[arg(long)]
        args: Option<String>,
    },
    /// Manage decentralized plugin repository (`index.json`) subscriptions.
    Repo {
        #[command(subcommand)]
        action: PluginRepoCommand,
    },
    /// Install missing plugin repositories and extensions declared in `<workspace>/.xcpc/profile.toml`.
    SyncWorkspace {
        /// Explicitly trust installed plugins that declare executable permissions.
        #[arg(long)]
        trust: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum PluginRepoCommand {
    /// List configured plugin repository URLs.
    List,
    /// List or search plugins available in subscribed repositories.
    Catalog {
        /// Optional search query matching plugin ID, name, or description.
        query: Option<String>,
    },
    /// Add or update a plugin repository URL.
    Add {
        /// Repository `index.json` URL.
        url: String,
        /// Optional display name for the repository.
        #[arg(long)]
        name: Option<String>,
    },
    /// Remove a plugin repository URL.
    Remove {
        /// Repository URL to remove.
        url: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum PluginScaffoldKind {
    Oj,
    Tool,
    Template,
    TrainingPack,
    InfoSource,
    KnowledgePack,
}

impl PluginScaffoldKind {
    fn as_str(self) -> &'static str {
        match self {
            PluginScaffoldKind::Oj => "oj",
            PluginScaffoldKind::Tool => "tool",
            PluginScaffoldKind::Template => "template",
            PluginScaffoldKind::TrainingPack => "training-pack",
            PluginScaffoldKind::InfoSource => "info-source",
            PluginScaffoldKind::KnowledgePack => "knowledge-pack",
        }
    }

    fn into_scaffold_kind(self) -> xcpc_plugin::ScaffoldKind {
        match self {
            PluginScaffoldKind::Oj => xcpc_plugin::ScaffoldKind::Oj,
            PluginScaffoldKind::Tool => xcpc_plugin::ScaffoldKind::Tool,
            PluginScaffoldKind::Template => xcpc_plugin::ScaffoldKind::Template,
            PluginScaffoldKind::TrainingPack => xcpc_plugin::ScaffoldKind::TrainingPack,
            PluginScaffoldKind::InfoSource => xcpc_plugin::ScaffoldKind::InfoSource,
            PluginScaffoldKind::KnowledgePack => xcpc_plugin::ScaffoldKind::KnowledgePack,
        }
    }
}

fn plugin_command_is_mutating(action: &PluginCommand) -> bool {
    match action {
        PluginCommand::List | PluginCommand::Check { .. } | PluginCommand::Test { .. } => false,
        PluginCommand::Repo { action } => matches!(
            action,
            PluginRepoCommand::Add { .. } | PluginRepoCommand::Remove { .. }
        ),
        PluginCommand::Install { .. }
        | PluginCommand::Uninstall { .. }
        | PluginCommand::Enable { .. }
        | PluginCommand::Disable { .. }
        | PluginCommand::Trust { .. }
        | PluginCommand::Export { .. }
        | PluginCommand::Init { .. }
        | PluginCommand::Link { .. }
        | PluginCommand::Unlink { .. }
        | PluginCommand::Pack { .. }
        | PluginCommand::SyncWorkspace { .. } => true,
    }
}

pub(crate) fn run_plugin(cli: &Cli, action: &PluginCommand) -> Result<ExitCode, Fatal> {
    if cli.read_only && plugin_command_is_mutating(action) {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }
    match action {
        PluginCommand::List => {
            let data_dir = resolve_data_dir()?;
            let plugins = xcpc_app::plugins::list_plugins(&data_dir)?;
            if cli.json {
                let items: Vec<_> = plugins.iter().map(plugin_summary_json).collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugins": items,
                    }))
                    .expect("serializable")
                );
            } else {
                for p in &plugins {
                    let state = if p.enabled { "enabled" } else { "disabled" };
                    let caps = if p.manifest.capabilities.is_empty() {
                        "-".to_owned()
                    } else {
                        p.manifest
                            .capabilities
                            .iter()
                            .map(|c| format_plugin_capability(*c))
                            .collect::<Vec<_>>()
                            .join(",")
                    };
                    let domains = if p.manifest.permissions.domains.is_empty() {
                        "-".to_owned()
                    } else {
                        p.manifest.permissions.domains.join(",")
                    };
                    let trust_flag = if p.pending_trust {
                        "\t[pending-trust]"
                    } else {
                        ""
                    };
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}{}",
                        p.manifest.id,
                        p.manifest.version,
                        format_plugin_origin(p.origin),
                        state,
                        caps,
                        domains,
                        p.manifest.name,
                        trust_flag,
                    );
                    if let Some(ref err) = p.last_error {
                        println!("  last_error: {err}");
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Install { target } => {
            let data_dir = resolve_data_dir()?;
            let installed = xcpc_app::plugins::install_plugin_target(&data_dir, target)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugin": plugin_summary_json(&installed),
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "installed plugin {} ({}) [{}]",
                    installed.manifest.id,
                    installed.manifest.version,
                    format_plugin_origin(installed.origin)
                );
                if installed.pending_trust {
                    println!(
                        "  pending trust: run `xcpc plugin trust {}` to allow execution",
                        installed.manifest.id
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Uninstall { id } => {
            let data_dir = resolve_data_dir()?;
            let removed = xcpc_app::plugins::uninstall_plugin(&data_dir, id)?;
            if !removed {
                return Err(Fatal {
                    code: "PLUGIN_NOT_REMOVABLE",
                    message: format!(
                        "plugin '{id}' is not a locally installed or linked plugin (built-in plugins cannot be uninstalled)"
                    ),
                    human: Some(format!("插件「{id}」不是本地安装或链接的插件，无法卸载")),
                    exit_code: 2,
                });
            }
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "uninstalled": true,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("uninstalled plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Enable { id } => {
            let data_dir = resolve_data_dir()?;
            xcpc_app::plugins::set_plugin_enabled(&data_dir, id, true)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "enabled": true,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("enabled plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Disable { id } => {
            let data_dir = resolve_data_dir()?;
            xcpc_app::plugins::set_plugin_enabled(&data_dir, id, false)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "enabled": false,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("disabled plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Trust { id } => {
            let data_dir = resolve_data_dir()?;
            xcpc_app::plugins::trust_plugin(&data_dir, id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "trusted": true,
                    }))
                    .expect("serializable")
                );
            } else {
                println!("trusted plugin {id}");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Export { id } => {
            let data_dir = resolve_data_dir()?;
            let dest = xcpc_app::plugins::export_builtin_plugin_copy(&data_dir, id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "path": dest.display().to_string(),
                    }))
                    .expect("serializable")
                );
            } else {
                println!("exported plugin {id} to {}", dest.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Init { dir, kind, vite } => {
            let outcome =
                xcpc_app::plugins::init_plugin_scaffold(dir, kind.into_scaffold_kind(), *vite)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "dir": dir.display().to_string(),
                        "kind": kind.as_str(),
                        "vite": outcome.use_vite,
                        "files": outcome.files,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "scaffolded {} plugin{} in {}",
                    kind.as_str(),
                    if outcome.use_vite { " (vite)" } else { "" },
                    dir.display()
                );
                for f in outcome.files {
                    println!("  {f}");
                }
                if outcome.use_vite {
                    println!("\nNext steps:");
                    println!("  cd {}", dir.display());
                    println!("  npm install");
                    println!("  npm run build");
                    println!("  xcpc plugin check dist");
                    println!("  xcpc plugin link dist");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Link { dir } => {
            let data_dir = resolve_data_dir()?;
            let linked = xcpc_app::plugins::link_plugin_dir(&data_dir, dir)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugin": plugin_summary_json(&linked),
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "linked plugin {} -> {}",
                    linked.manifest.id,
                    linked
                        .link_target
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| dir.display().to_string())
                );
                if linked.pending_trust {
                    println!(
                        "  pending trust: run `xcpc plugin trust {}` to allow execution",
                        linked.manifest.id
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Unlink { id } => {
            let data_dir = resolve_data_dir()?;
            let removed = xcpc_app::plugins::unlink_plugin(&data_dir, id)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "id": id,
                        "removed": removed,
                    }))
                    .expect("serializable")
                );
            } else if removed {
                println!("unlinked plugin {id}");
            } else {
                println!("plugin {id} was not linked");
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Check { dir } => {
            let report = xcpc_app::plugins::check_plugin_dir(dir);
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serializable")
                );
            } else if report.ok {
                println!(
                    "ok: plugin {} ({}) — exports: [{}]{}",
                    report.plugin_id.as_deref().unwrap_or("?"),
                    report.version.as_deref().unwrap_or("?"),
                    report.exports.join(", "),
                    if report.has_ui { " + ui.html" } else { "" }
                );
            } else {
                eprintln!(
                    "check failed for {} ({} issue(s)):",
                    dir.display(),
                    report.issues.len()
                );
                for issue in &report.issues {
                    eprintln!("  [{}] {}: {}", issue.severity, issue.code, issue.message);
                }
            }
            Ok(exit_code_for_ok(report.ok))
        }
        PluginCommand::Pack { dir, output } => {
            let report = xcpc_app::plugins::pack_plugin_dir(dir, output.as_deref())?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "plugin_id": report.plugin_id,
                        "version": report.version,
                        "output_path": report.output_path.display().to_string(),
                        "sha256": report.sha256,
                        "size_bytes": report.size_bytes,
                        "files": report.files,
                    }))
                    .expect("serializable")
                );
            } else {
                println!(
                    "packed {} ({}) -> {} ({} bytes)",
                    report.plugin_id,
                    report.version,
                    report.output_path.display(),
                    report.size_bytes
                );
                println!("  sha256: {}", report.sha256);
                println!("  files:  {}", report.files.join(", "));
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Test { dir, action, args } => {
            let workspace = open_workspace(cli).ok();
            let report = xcpc_app::plugins::test_plugin_dir(
                dir,
                action.as_deref(),
                args.as_deref(),
                workspace,
                cli.read_only,
            )?;
            if cli.json {
                let mut val = serde_json::to_value(&report).expect("serializable");
                val["ok"] = json!(true);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&val).expect("serializable")
                );
            } else {
                println!(
                    "plugin {} :: {} ({} ms)",
                    report.plugin_id, report.action, report.duration_ms
                );
                for log in &report.logs {
                    println!("  [{}] {}", log.level, log.message);
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report.result).expect("serializable")
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        PluginCommand::Repo { action } => {
            let data_dir = resolve_data_dir()?;
            match action {
                PluginRepoCommand::List => {
                    let repos: Vec<_> = xcpc_app::plugins::list_plugin_repos(&data_dir)?
                        .into_iter()
                        .map(|r| r.redacted())
                        .collect();
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "repos": repos,
                            }))
                            .expect("serializable")
                        );
                    } else if repos.is_empty() {
                        println!("no plugin repositories configured");
                    } else {
                        for r in &repos {
                            if let Some(ref name) = r.name {
                                println!("{}\t{}", r.url, name);
                            } else {
                                println!("{}", r.url);
                            }
                        }
                    }
                    Ok(ExitCode::SUCCESS)
                }
                PluginRepoCommand::Catalog { query } => {
                    let catalog =
                        xcpc_app::plugins::fetch_plugin_repo_catalogs(&data_dir)?.redacted();
                    let ok = catalog.errors.is_empty();
                    let needle = query
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_ascii_lowercase);
                    let filtered: Vec<_> = catalog
                        .plugins
                        .into_iter()
                        .filter(|item| match &needle {
                            None => true,
                            Some(q) => {
                                item.entry.id.to_ascii_lowercase().contains(q)
                                    || item.entry.name.to_ascii_lowercase().contains(q)
                                    || item.entry.description.to_ascii_lowercase().contains(q)
                            }
                        })
                        .collect();
                    if cli.json {
                        let items: Vec<_> = filtered
                            .iter()
                            .map(|item| {
                                json!({
                                    "repo_url": item.repo_url,
                                    "repo_name": item.repo_name,
                                    "id": item.entry.id,
                                    "name": item.entry.name,
                                    "version": item.entry.version,
                                    "description": item.entry.description,
                                    "download_url": item.entry.download_url,
                                    "sha256": item.entry.sha256,
                                    "capabilities": item.entry.capabilities,
                                    "has_ui": item.entry.has_ui,
                                    "official": item.entry.official,
                                    "permissions": item.entry.permissions,
                                })
                            })
                            .collect();
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": ok,
                                "plugins": items,
                                "errors": catalog.errors,
                            }))
                            .expect("serializable")
                        );
                    } else {
                        if filtered.is_empty() {
                            println!("no plugins found in subscribed repositories");
                        } else {
                            for item in &filtered {
                                println!(
                                    "{}\t{}\t{}\t{}\t{}",
                                    item.entry.id,
                                    item.entry.version,
                                    item.repo_name,
                                    item.entry.name,
                                    item.entry.description
                                );
                            }
                        }
                        for err in &catalog.errors {
                            eprintln!(
                                "warning: failed to fetch repo {}: {}",
                                err.repo_url, err.error
                            );
                        }
                    }
                    Ok(exit_code_for_ok(ok))
                }
                PluginRepoCommand::Add { url, name } => {
                    xcpc_app::plugins::add_plugin_repo(&data_dir, url, name.clone())?;
                    let display_url = xcpc_domain::redact_url(url.trim());
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "url": display_url,
                                "name": name,
                            }))
                            .expect("serializable")
                        );
                    } else {
                        println!("added plugin repo {display_url}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                PluginRepoCommand::Remove { url } => {
                    let removed = xcpc_app::plugins::remove_plugin_repo(&data_dir, url)?;
                    let display_url = xcpc_domain::redact_url(url);
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "url": display_url,
                                "removed": removed,
                            }))
                            .expect("serializable")
                        );
                    } else if removed {
                        println!("removed plugin repo {display_url}");
                    } else {
                        println!("plugin repo not found: {display_url}");
                    }
                    Ok(ExitCode::SUCCESS)
                }
            }
        }
        PluginCommand::SyncWorkspace { trust } => {
            let ws = open_workspace(cli)?;
            let data_dir = resolve_data_dir()?;
            let outcome = xcpc_app::plugins::sync_workspace_plugins(&ws, &data_dir, *trust)
                .map_err(|err| match err {
                    xcpc_app::plugins::WorkspacePluginSyncError::InvalidProfile(msg) => Fatal {
                        code: "invalid_profile",
                        message: msg,
                        human: None,
                        exit_code: 2,
                    },
                    xcpc_app::plugins::WorkspacePluginSyncError::Plugin(e) => e.into(),
                })?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": outcome.failed.is_empty(),
                        "active": outcome.active,
                        "added_repos": outcome.added_repos,
                        "installed": outcome.installed,
                        "trusted": outcome.trusted,
                        "pending_trust": outcome.pending_trust,
                        "failed": outcome.failed,
                    }))
                    .expect("serializable")
                );
            } else if !outcome.active {
                println!("Workspace does not have .xcpc/profile.toml.");
            } else if outcome.added_repos.is_empty() && !outcome.had_missing_plugins {
                println!("All workspace-declared extensions are already installed.");
            } else {
                for url in &outcome.added_repos {
                    println!("added repo: {url}");
                }
                for id in &outcome.installed {
                    println!("installed plugin: {id}");
                }
                for id in &outcome.trusted {
                    println!("trusted plugin: {id}");
                }
                if !outcome.pending_trust.is_empty() {
                    println!(
                        "pending trust (re-run with --trust or run `xcpc plugin trust <id>`): {}",
                        outcome.pending_trust.join(", ")
                    );
                }
                for f in &outcome.failed {
                    eprintln!("failed to install {}: {}", f.id, f.message);
                }
            }
            Ok(exit_code_for_ok(outcome.failed.is_empty()))
        }
    }
}

fn plugin_summary_json(p: &xcpc_plugin::InstalledPlugin) -> serde_json::Value {
    json!({
        "id": p.manifest.id,
        "name": p.manifest.name,
        "version": p.manifest.version,
        "description": p.manifest.description,
        "origin": p.origin,
        "enabled": p.enabled,
        "pending_trust": p.pending_trust,
        "overrides_builtin": p.overrides_builtin,
        "has_network": p.has_network,
        "source_repo": p.source_repo,
        "capabilities": p.manifest.capabilities,
        "domains": p.manifest.permissions.domains,
        "has_ui": p.manifest.ui_entry.is_some(),
        "is_linked": p.is_linked,
        "link_target": p.link_target.as_ref().map(|d| d.display().to_string()),
        "last_error": p.last_error,
        "local_dir": p.local_dir.as_ref().map(|d| d.display().to_string()),
    })
}

fn format_plugin_origin(origin: xcpc_plugin::PluginOrigin) -> &'static str {
    match origin {
        xcpc_plugin::PluginOrigin::Builtin => "builtin",
        xcpc_plugin::PluginOrigin::LocalOverride => "local_override",
        xcpc_plugin::PluginOrigin::Local => "local",
    }
}

fn format_plugin_capability(cap: xcpc_plugin::PluginCapability) -> &'static str {
    match cap {
        xcpc_plugin::PluginCapability::OjSource => "oj_source",
        xcpc_plugin::PluginCapability::Tool => "tool",
        xcpc_plugin::PluginCapability::Commands => "commands",
        xcpc_plugin::PluginCapability::Importer => "importer",
        xcpc_plugin::PluginCapability::Exporter => "exporter",
        xcpc_plugin::PluginCapability::Credentials => "credentials",
        xcpc_plugin::PluginCapability::Template => "template",
        xcpc_plugin::PluginCapability::TrainingPack => "training_pack",
        xcpc_plugin::PluginCapability::InfoSource => "info_source",
        xcpc_plugin::PluginCapability::KnowledgePack => "knowledge_pack",
    }
}
