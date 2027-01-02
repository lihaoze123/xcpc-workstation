use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use xcpc_plugin::{
    CommandContext, CreateProblemInput, ImportFileInput, PluginManager, RenderMathOptions,
    RenderTypstOptions, SetSamplesResult, StorageWorkspaceBridge, UpdateProblemPatch,
    UpsertSnippetInput, WorkspaceProblemDetail, WorkspaceReader, WorkspaceSample,
    WorkspaceSnippetDetail, WorkspaceWriter, apply_import_draft, render_math_snippet,
    render_typst_snippet, svg_to_png_base64, write_export_output,
};
use xcpc_storage::Workspace;
use xcpc_sync::{SyncConfig, SyncDb};

use crate::state::State;
use crate::types::{
    JsonReportResultJs, PluginRenderPngResultJs, PluginUiHtmlJs, PluginWorkspaceResultJs,
};

use super::cli::{ExportPdfSource, build_export_context, build_export_workspace_reader};

impl State {
    // ---- Phase 4C / Phase 7: Toolbox, UI SDK, Commands, Importers & Exporters ----------

    #[allow(clippy::type_complexity)]
    fn workspace_bridges_if_allowed(
        &self,
        pm: &PluginManager,
        plugin_id: &str,
    ) -> (
        Option<Arc<dyn WorkspaceReader>>,
        Option<Arc<dyn WorkspaceWriter>>,
        Arc<AtomicBool>,
        Option<Workspace>,
    ) {
        let mutated = Arc::new(AtomicBool::new(false));
        let Some(loaded) = pm.load_plugin(plugin_id).ok() else {
            return (None, None, mutated, None);
        };
        let perms = &loaded.info.manifest.permissions;
        if !perms.workspace_read && !perms.workspace_write {
            return (None, None, mutated, None);
        }
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return (None, None, mutated, None);
        };
        let reader: Option<Arc<dyn WorkspaceReader>> = if perms.workspace_read {
            Some(Arc::new(StorageWorkspaceBridge::new(ws.clone())))
        } else {
            None
        };
        let writer: Option<Arc<dyn WorkspaceWriter>> = if perms.workspace_write {
            Some(Arc::new(TrackingWorkspaceWriter {
                inner: StorageWorkspaceBridge::new(ws.clone()),
                mutated: Arc::clone(&mutated),
            }))
        } else {
            None
        };
        (reader, writer, mutated, Some(ws))
    }

    fn refresh_workspace_after_plugin_write(&self, ws: &Workspace) {
        if let Ok(rebuilt) = xcpc_storage::WorkspaceIndex::scan(ws) {
            let mut core = self.session.core.lock().unwrap();
            if core
                .workspace
                .as_ref()
                .is_some_and(|cur| cur.root() == ws.root())
            {
                core.index = rebuilt;
            }
        }
        self.invalidate_cache();
    }

    pub fn plugin_list_tools(&self) -> crate::plugin_tools_types::PluginToolsListResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return crate::plugin_tools_types::PluginToolsListResultJs::err("data_dir", err);
            }
        };
        let pm = PluginManager::new(&dir);
        let tools = pm
            .list_tools()
            .into_iter()
            .map(crate::plugin_tools_types::PluginToolGroupJs::from)
            .collect();
        crate::plugin_tools_types::PluginToolsListResultJs::ok(tools)
    }

    pub fn plugin_run_tool(
        &self,
        plugin_id: &str,
        tool_id: &str,
        inputs_json: &str,
    ) -> JsonReportResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return JsonReportResultJs::err("data_dir", err),
        };
        let inputs: serde_json::Value = if inputs_json.trim().is_empty() {
            serde_json::json!({})
        } else {
            match serde_json::from_str(inputs_json) {
                Ok(v) => v,
                Err(err) => {
                    return JsonReportResultJs::err("invalid_json", err.to_string());
                }
            }
        };
        let pm = PluginManager::new(&dir);
        let (ws_reader, ws_writer, mutated, ws_opt) =
            self.workspace_bridges_if_allowed(&pm, plugin_id);
        let res = pm.run_tool_with_writer(
            plugin_id,
            tool_id,
            inputs,
            ws_reader,
            ws_writer,
            Arc::clone(&self.services.credentials),
        );
        if mutated.load(Ordering::Acquire)
            && let Some(ref ws) = ws_opt
        {
            self.refresh_workspace_after_plugin_write(ws);
        }
        match res {
            Ok(res) => match serde_json::to_string(&res) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(err) => JsonReportResultJs::err("serialize", err.to_string()),
            },
            Err(err) => JsonReportResultJs::err("plugin_error", err.to_string()),
        }
    }

    pub fn load_plugin_ui_html(&self, plugin_id: &str) -> PluginUiHtmlJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return PluginUiHtmlJs {
                    ok: false,
                    error: Some(err),
                    error_code: Some("DATA_DIR".to_owned()),
                    ..Default::default()
                };
            }
        };
        let pm = PluginManager::new(&dir);
        match pm.load_plugin_ui_html(plugin_id) {
            Ok(loaded) => PluginUiHtmlJs {
                ok: true,
                html: Some(loaded.html),
                plugin_id: Some(loaded.plugin_id),
                workspace_read: Some(loaded.manifest.permissions.workspace_read),
                workspace_write: Some(loaded.manifest.permissions.workspace_write),
                error: None,
                error_code: None,
            },
            Err(err) => PluginUiHtmlJs {
                ok: false,
                html: None,
                plugin_id: Some(plugin_id.to_owned()),
                workspace_read: None,
                workspace_write: None,
                error: Some(err.to_string()),
                error_code: Some(err.code().to_owned()),
            },
        }
    }

    pub fn plugin_list_oj_accounts(&self, plugin_id: &str) -> PluginWorkspaceResultJs {
        let err_res = |code: &str, msg: String| PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some(msg),
            error_code: Some(code.to_owned()),
        };

        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return err_res("DATA_DIR", err),
        };
        let pm = PluginManager::new(&dir);
        let plugins = match pm.list_plugins() {
            Ok(list) => list,
            Err(err) => return err_res(err.code(), err.to_string()),
        };
        let Some(plugin) = plugins.into_iter().find(|p| p.manifest.id == plugin_id) else {
            return err_res(
                "PLUGIN_NOT_FOUND",
                format!("PLUGIN_NOT_FOUND: plugin '{plugin_id}' not found"),
            );
        };
        if !plugin.enabled {
            return err_res(
                "PLUGIN_DISABLED",
                format!("PLUGIN_DISABLED: plugin '{plugin_id}' is disabled"),
            );
        }
        if plugin.pending_trust {
            return err_res(
                "PLUGIN_UNTRUSTED",
                format!(
                    "PLUGIN_UNTRUSTED: plugin '{plugin_id}' requires user trust before execution"
                ),
            );
        }

        let config = SyncConfig::load(&dir).unwrap_or_default();
        let cached = SyncDb::open(&dir)
            .ok()
            .and_then(|db| db.list_accounts().ok())
            .unwrap_or_default();

        let mut accounts: Vec<serde_json::Value> = Vec::new();
        for (platform, handle) in &config.handles {
            let trimmed = handle.trim();
            if trimmed.is_empty() {
                continue;
            }
            let matched = cached
                .iter()
                .find(|a| a.platform == *platform && a.handle.eq_ignore_ascii_case(trimmed));
            let mut obj = serde_json::Map::new();
            obj.insert(
                "platform".into(),
                serde_json::Value::String(platform.clone()),
            );
            obj.insert(
                "handle".into(),
                serde_json::Value::String(trimmed.to_owned()),
            );
            if let Some(rating) = matched.and_then(|a| a.rating) {
                obj.insert("rating".into(), serde_json::json!(rating));
            }
            if let Some(max_rating) = matched.and_then(|a| a.max_rating) {
                obj.insert("max_rating".into(), serde_json::json!(max_rating));
            }
            if let Some(rank) = matched.and_then(|a| a.rank.as_ref()) {
                obj.insert("rank".into(), serde_json::Value::String(rank.clone()));
            }
            accounts.push(serde_json::Value::Object(obj));
        }

        match serde_json::to_string(&accounts) {
            Ok(data_json) => PluginWorkspaceResultJs {
                ok: true,
                data_json: Some(data_json),
                error: None,
                error_code: None,
            },
            Err(err) => err_res("SERIALIZE", err.to_string()),
        }
    }

    pub fn plugin_workspace_query(
        &self,
        plugin_id: &str,
        method: &str,
        args_json: Option<&str>,
    ) -> PluginWorkspaceResultJs {
        let err_res = |code: &str, msg: String| PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some(msg),
            error_code: Some(code.to_owned()),
        };

        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return err_res("DATA_DIR", err),
        };
        let pm = PluginManager::new(&dir);
        let plugins = match pm.list_plugins() {
            Ok(list) => list,
            Err(err) => return err_res(err.code(), err.to_string()),
        };
        let Some(plugin) = plugins.into_iter().find(|p| p.manifest.id == plugin_id) else {
            return err_res(
                "PLUGIN_NOT_FOUND",
                format!("PLUGIN_NOT_FOUND: plugin '{plugin_id}' not found"),
            );
        };
        if !plugin.enabled {
            return err_res(
                "PLUGIN_DISABLED",
                format!("PLUGIN_DISABLED: plugin '{plugin_id}' is disabled"),
            );
        }
        if plugin.pending_trust {
            return err_res(
                "PLUGIN_UNTRUSTED",
                format!(
                    "PLUGIN_UNTRUSTED: plugin '{plugin_id}' requires user trust before execution"
                ),
            );
        }
        let method_name = method.trim();
        let is_write = matches!(
            method_name,
            "createProblem"
                | "create_problem"
                | "updateProblem"
                | "update_problem"
                | "setSamples"
                | "set_samples"
                | "upsertSnippet"
                | "upsert_snippet"
        );
        if is_write {
            if !plugin.manifest.permissions.workspace_write {
                return err_res(
                    "PERMISSION_DENIED",
                    format!(
                        "PERMISSION_DENIED: plugin '{plugin_id}' lacks permission 'workspace_write'"
                    ),
                );
            }
        } else if !plugin.manifest.permissions.workspace_read {
            return err_res(
                "PERMISSION_DENIED",
                format!(
                    "PERMISSION_DENIED: plugin '{plugin_id}' lacks permission 'workspace_read'"
                ),
            );
        }

        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return err_res("NO_WORKSPACE", "no workspace is open".to_owned());
        };
        if is_write && ws.is_read_only() {
            return err_res(
                "WORKSPACE_READ_ONLY",
                "WORKSPACE_READ_ONLY: workspace is open read-only".to_owned(),
            );
        }

        let parse_id_arg = |raw: Option<&str>| -> Result<String, PluginWorkspaceResultJs> {
            let text = raw.map(str::trim).unwrap_or("");
            if text.is_empty() {
                return Err(err_res(
                    "INVALID_ARGS",
                    "missing required 'id' argument".to_owned(),
                ));
            }
            let val: serde_json::Value = serde_json::from_str(text)
                .map_err(|e| err_res("INVALID_ARGS", format!("invalid argsJson: {e}")))?;
            let id = match val {
                serde_json::Value::String(s) => Some(s),
                serde_json::Value::Object(mut obj) => {
                    obj.remove("id").and_then(|v| v.as_str().map(str::to_owned))
                }
                _ => None,
            };
            match id.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
                Some(s) => Ok(s),
                None => Err(err_res(
                    "INVALID_ARGS",
                    "missing required 'id' argument".to_owned(),
                )),
            }
        };

        let bridge = StorageWorkspaceBridge::new(ws.clone());
        let data_json = match method_name {
            "listProblems" | "list_problems" => bridge
                .list_problems()
                .and_then(|v| Ok(serde_json::to_string(&v)?)),
            "getProblem" | "get_problem" => {
                let id = match parse_id_arg(args_json) {
                    Ok(id) => id,
                    Err(e) => return e,
                };
                bridge
                    .get_problem(&id)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            "listContests" | "list_contests" => bridge
                .list_contests()
                .and_then(|v| Ok(serde_json::to_string(&v)?)),
            "getContest" | "get_contest" => {
                let id = match parse_id_arg(args_json) {
                    Ok(id) => id,
                    Err(e) => return e,
                };
                bridge
                    .get_contest(&id)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            "listSnippets" | "list_snippets" => bridge
                .list_snippets()
                .and_then(|v| Ok(serde_json::to_string(&v)?)),
            "getSnippet" | "get_snippet" => {
                let id = match parse_id_arg(args_json) {
                    Ok(id) => id,
                    Err(e) => return e,
                };
                bridge
                    .get_snippet(&id)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            "listTrds" | "list_trds" => bridge
                .list_trds()
                .and_then(|v| Ok(serde_json::to_string(&v)?)),
            "getTrd" | "get_trd" => {
                let id = match parse_id_arg(args_json) {
                    Ok(id) => id,
                    Err(e) => return e,
                };
                bridge
                    .get_trd(&id)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            "createProblem" | "create_problem" => {
                let raw = args_json.unwrap_or("{}");
                let input: CreateProblemInput = match serde_json::from_str(raw) {
                    Ok(v) => v,
                    Err(e) => return err_res("INVALID_ARGUMENT", format!("invalid argsJson: {e}")),
                };
                bridge
                    .create_problem(input)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            "updateProblem" | "update_problem" => {
                #[derive(serde::Deserialize)]
                struct Args {
                    id: String,
                    patch: UpdateProblemPatch,
                }
                let raw = args_json.unwrap_or("{}");
                let args: Args = match serde_json::from_str(raw) {
                    Ok(v) => v,
                    Err(e) => return err_res("INVALID_ARGUMENT", format!("invalid argsJson: {e}")),
                };
                bridge
                    .update_problem(&args.id, args.patch)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            "setSamples" | "set_samples" => {
                #[derive(serde::Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Args {
                    problem_id: String,
                    samples: Vec<WorkspaceSample>,
                }
                let raw = args_json.unwrap_or("{}");
                let args: Args = match serde_json::from_str(raw) {
                    Ok(v) => v,
                    Err(e) => return err_res("INVALID_ARGUMENT", format!("invalid argsJson: {e}")),
                };
                bridge
                    .set_samples(&args.problem_id, args.samples)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            "upsertSnippet" | "upsert_snippet" => {
                let raw = args_json.unwrap_or("{}");
                let input: UpsertSnippetInput = match serde_json::from_str(raw) {
                    Ok(v) => v,
                    Err(e) => return err_res("INVALID_ARGUMENT", format!("invalid argsJson: {e}")),
                };
                bridge
                    .upsert_snippet(input)
                    .and_then(|v| Ok(serde_json::to_string(&v)?))
            }
            other => {
                return err_res(
                    "INVALID_METHOD",
                    format!("unknown workspace query method '{other}'"),
                );
            }
        };

        match data_json {
            Ok(data_json) => {
                if is_write {
                    self.refresh_workspace_after_plugin_write(&ws);
                }
                PluginWorkspaceResultJs {
                    ok: true,
                    data_json: Some(data_json),
                    error: None,
                    error_code: None,
                }
            }
            Err(err) => err_res(err.code(), err.to_string()),
        }
    }

    pub fn plugin_render_typst(
        &self,
        plugin_id: &str,
        source: &str,
        opts_json: Option<&str>,
    ) -> PluginWorkspaceResultJs {
        let err_res = |code: &str, msg: String| PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some(msg),
            error_code: Some(code.to_owned()),
        };

        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return err_res("DATA_DIR", err),
        };
        let pm = PluginManager::new(&dir);
        let plugins = match pm.list_plugins() {
            Ok(list) => list,
            Err(err) => return err_res(err.code(), err.to_string()),
        };
        let Some(plugin) = plugins.into_iter().find(|p| p.manifest.id == plugin_id) else {
            return err_res(
                "PLUGIN_NOT_FOUND",
                format!("PLUGIN_NOT_FOUND: plugin '{plugin_id}' not found"),
            );
        };
        if !plugin.enabled {
            return err_res(
                "PLUGIN_DISABLED",
                format!("PLUGIN_DISABLED: plugin '{plugin_id}' is disabled"),
            );
        }
        if plugin.pending_trust {
            return err_res(
                "PLUGIN_UNTRUSTED",
                format!(
                    "PLUGIN_UNTRUSTED: plugin '{plugin_id}' requires user trust before execution"
                ),
            );
        }

        let opts: RenderTypstOptions = match opts_json.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => match serde_json::from_str(raw) {
                Ok(v) => v,
                Err(e) => return err_res("INVALID_ARGUMENT", format!("invalid optsJson: {e}")),
            },
            None => RenderTypstOptions::default(),
        };
        match render_typst_snippet(source, &opts) {
            Ok(rendered) => match serde_json::to_string(&rendered) {
                Ok(data_json) => PluginWorkspaceResultJs {
                    ok: true,
                    data_json: Some(data_json),
                    error: None,
                    error_code: None,
                },
                Err(err) => err_res("SERIALIZE_ERROR", err.to_string()),
            },
            Err(err) => err_res(err.code(), err.to_string()),
        }
    }

    pub fn plugin_render_math(
        &self,
        plugin_id: &str,
        latex: &str,
        opts_json: Option<&str>,
    ) -> PluginWorkspaceResultJs {
        let err_res = |code: &str, msg: String| PluginWorkspaceResultJs {
            ok: false,
            data_json: None,
            error: Some(msg),
            error_code: Some(code.to_owned()),
        };

        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return err_res("DATA_DIR", err),
        };
        let pm = PluginManager::new(&dir);
        let plugins = match pm.list_plugins() {
            Ok(list) => list,
            Err(err) => return err_res(err.code(), err.to_string()),
        };
        let Some(plugin) = plugins.into_iter().find(|p| p.manifest.id == plugin_id) else {
            return err_res(
                "PLUGIN_NOT_FOUND",
                format!("PLUGIN_NOT_FOUND: plugin '{plugin_id}' not found"),
            );
        };
        if !plugin.enabled {
            return err_res(
                "PLUGIN_DISABLED",
                format!("PLUGIN_DISABLED: plugin '{plugin_id}' is disabled"),
            );
        }
        if plugin.pending_trust {
            return err_res(
                "PLUGIN_UNTRUSTED",
                format!(
                    "PLUGIN_UNTRUSTED: plugin '{plugin_id}' requires user trust before execution"
                ),
            );
        }

        let opts: RenderMathOptions = match opts_json.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => match serde_json::from_str(raw) {
                Ok(v) => v,
                Err(e) => return err_res("INVALID_ARGUMENT", format!("invalid optsJson: {e}")),
            },
            None => RenderMathOptions::default(),
        };
        match render_math_snippet(latex, &opts) {
            Ok(rendered) => match serde_json::to_string(&rendered) {
                Ok(data_json) => PluginWorkspaceResultJs {
                    ok: true,
                    data_json: Some(data_json),
                    error: None,
                    error_code: None,
                },
                Err(err) => err_res("SERIALIZE_ERROR", err.to_string()),
            },
            Err(err) => err_res(err.code(), err.to_string()),
        }
    }

    pub fn plugin_render_svg_png(svg: &str, scale: Option<f64>) -> PluginRenderPngResultJs {
        match svg_to_png_base64(svg, scale.map(|s| s as f32)) {
            Ok(b64) => PluginRenderPngResultJs {
                ok: true,
                png_base64: Some(b64),
                error: None,
            },
            Err(err) => PluginRenderPngResultJs {
                ok: false,
                png_base64: None,
                error: Some(err.to_string()),
            },
        }
    }

    pub fn plugin_list_commands(
        &self,
        context: Option<String>,
    ) -> crate::plugin_tools_types::PluginCommandsListResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return crate::plugin_tools_types::PluginCommandsListResultJs::err("data_dir", err);
            }
        };
        let parsed_ctx = match context.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some("global") => Some(CommandContext::Global),
            Some("problem") => Some(CommandContext::Problem),
            Some("contest") => Some(CommandContext::Contest),
            Some(other) => {
                return crate::plugin_tools_types::PluginCommandsListResultJs::err(
                    "invalid",
                    format!("unknown command context '{other}'"),
                );
            }
        };
        let pm = PluginManager::new(&dir);
        let commands = pm
            .list_commands(parsed_ctx)
            .into_iter()
            .map(crate::plugin_tools_types::RegisteredPluginCommandJs::from)
            .collect();
        crate::plugin_tools_types::PluginCommandsListResultJs::ok(commands)
    }

    pub fn plugin_run_command(
        &self,
        plugin_id: &str,
        command_id: &str,
        context_payload_json: &str,
    ) -> JsonReportResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return JsonReportResultJs::err("data_dir", err),
        };
        let payload: serde_json::Value = if context_payload_json.trim().is_empty() {
            serde_json::json!({})
        } else {
            match serde_json::from_str(context_payload_json) {
                Ok(v) => v,
                Err(err) => return JsonReportResultJs::err("invalid_json", err.to_string()),
            }
        };
        let pm = PluginManager::new(&dir);
        let (ws_reader, ws_writer, mutated, ws_opt) =
            self.workspace_bridges_if_allowed(&pm, plugin_id);
        let res = pm.run_command_with_writer(
            plugin_id,
            command_id,
            payload,
            ws_reader,
            ws_writer,
            Arc::clone(&self.services.credentials),
        );
        if mutated.load(Ordering::Acquire)
            && let Some(ref ws) = ws_opt
        {
            self.refresh_workspace_after_plugin_write(ws);
        }
        match res {
            Ok(action) => match serde_json::to_string(&action) {
                Ok(json) => JsonReportResultJs::ok(Some(json), None),
                Err(err) => JsonReportResultJs::err("serialize", err.to_string()),
            },
            Err(err) => JsonReportResultJs::err("plugin_error", err.to_string()),
        }
    }

    pub fn plugin_list_importers(&self) -> crate::plugin_tools_types::PluginImportersListResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return crate::plugin_tools_types::PluginImportersListResultJs::err(
                    "data_dir", err,
                );
            }
        };
        let pm = PluginManager::new(&dir);
        let list = pm
            .list_importers()
            .into_iter()
            .map(crate::plugin_tools_types::RegisteredImporterJs::from)
            .collect();
        crate::plugin_tools_types::PluginImportersListResultJs::ok(list)
    }

    pub fn plugin_importer_extensions(&self, plugin_id: &str, importer_id: &str) -> Vec<String> {
        let Ok(dir) = self.effective_data_dir() else {
            return Vec::new();
        };
        let pm = PluginManager::new(&dir);
        pm.list_importers()
            .into_iter()
            .find(|r| r.plugin_id == plugin_id && r.importer.id == importer_id)
            .map(|r| {
                r.importer
                    .extensions
                    .into_iter()
                    .map(|ext| ext.trim().trim_start_matches('.').to_owned())
                    .filter(|ext| !ext.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn plugin_run_importer_paths(
        &self,
        plugin_id: &str,
        importer_id: &str,
        paths: &[PathBuf],
    ) -> JsonReportResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return JsonReportResultJs::err("data_dir", err),
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace is open");
        };
        if ws.is_read_only() {
            return JsonReportResultJs::err("read_only", "workspace is read-only");
        }

        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(err) => return JsonReportResultJs::err("io", err.to_string()),
            };
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_owned());
            let content_base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            let text = String::from_utf8(bytes).ok();
            files.push(ImportFileInput {
                name,
                content_base64,
                text,
            });
        }

        let pm = PluginManager::new(&dir);
        let draft = match pm.run_importer(
            plugin_id,
            importer_id,
            &files,
            Arc::clone(&self.services.credentials),
        ) {
            Ok(d) => d,
            Err(err) => return JsonReportResultJs::err("plugin_error", err.to_string()),
        };

        match apply_import_draft(&ws, &draft) {
            Ok(report) => {
                if let Ok(rebuilt) = xcpc_storage::WorkspaceIndex::scan(&ws) {
                    let mut core = self.session.core.lock().unwrap();
                    if core
                        .workspace
                        .as_ref()
                        .is_some_and(|cur| cur.root() == ws.root())
                    {
                        core.index = rebuilt;
                    }
                }
                self.invalidate_cache();
                match serde_json::to_string(&report) {
                    Ok(json) => JsonReportResultJs::ok(Some(json), None),
                    Err(err) => JsonReportResultJs::err("serialize", err.to_string()),
                }
            }
            Err(err) => JsonReportResultJs::err("import_error", err.to_string()),
        }
    }

    pub fn plugin_list_exporters(&self) -> crate::plugin_tools_types::PluginExportersListResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return crate::plugin_tools_types::PluginExportersListResultJs::err(
                    "data_dir", err,
                );
            }
        };
        let pm = PluginManager::new(&dir);
        let list = pm
            .list_exporters()
            .into_iter()
            .map(crate::plugin_tools_types::RegisteredExporterJs::from)
            .collect();
        crate::plugin_tools_types::PluginExportersListResultJs::ok(list)
    }

    pub fn plugin_run_exporter(
        &self,
        plugin_id: &str,
        exporter_id: &str,
        kind: &str,
        id: &str,
    ) -> JsonReportResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return JsonReportResultJs::err("data_dir", err),
        };
        let ws = {
            let core = self.session.core.lock().unwrap();
            core.workspace.clone()
        };
        let Some(ws) = ws else {
            return JsonReportResultJs::err("no_workspace", "no workspace is open");
        };

        let ctx = match build_export_context(&ws, kind, id, ExportPdfSource::CachedBuildFile) {
            Ok(c) => c,
            Err(err) => return JsonReportResultJs::err("not_found", err.to_string()),
        };

        let pm = PluginManager::new(&dir);
        let ws_reader = build_export_workspace_reader(&ws, kind, id);
        let output = match pm.run_exporter(
            plugin_id,
            exporter_id,
            &ctx,
            Some(ws_reader),
            Arc::clone(&self.services.credentials),
        ) {
            Ok(o) => o,
            Err(err) => return JsonReportResultJs::err("plugin_error", err.to_string()),
        };

        let out_dir = ws
            .root()
            .join("build")
            .join("exports")
            .join(format!("{plugin_id}-{id}"));
        let written = match write_export_output(&ws, &output, &out_dir) {
            Ok(paths) => paths,
            Err(err) => return JsonReportResultJs::err("export_error", err.to_string()),
        };

        let payload = serde_json::json!({
            "summary": output.summary,
            "out_dir": out_dir.display().to_string(),
            "files": written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        });
        match serde_json::to_string(&payload) {
            Ok(json) => JsonReportResultJs::ok(Some(json), None),
            Err(err) => JsonReportResultJs::err("serialize", err.to_string()),
        }
    }
}

struct TrackingWorkspaceWriter {
    inner: StorageWorkspaceBridge,
    mutated: Arc<AtomicBool>,
}

impl WorkspaceWriter for TrackingWorkspaceWriter {
    fn create_problem(
        &self,
        input: CreateProblemInput,
    ) -> xcpc_plugin::Result<WorkspaceProblemDetail> {
        let out = self.inner.create_problem(input)?;
        self.mutated.store(true, Ordering::Release);
        Ok(out)
    }

    fn update_problem(
        &self,
        id: &str,
        patch: UpdateProblemPatch,
    ) -> xcpc_plugin::Result<WorkspaceProblemDetail> {
        let out = self.inner.update_problem(id, patch)?;
        self.mutated.store(true, Ordering::Release);
        Ok(out)
    }

    fn set_samples(
        &self,
        problem_id: &str,
        samples: Vec<WorkspaceSample>,
    ) -> xcpc_plugin::Result<SetSamplesResult> {
        let out = self.inner.set_samples(problem_id, samples)?;
        self.mutated.store(true, Ordering::Release);
        Ok(out)
    }

    fn upsert_snippet(
        &self,
        input: UpsertSnippetInput,
    ) -> xcpc_plugin::Result<WorkspaceSnippetDetail> {
        let out = self.inner.upsert_snippet(input)?;
        self.mutated.store(true, Ordering::Release);
        Ok(out)
    }
}
