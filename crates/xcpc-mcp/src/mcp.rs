//! `xcpc mcp`: the Model Context Protocol over stdio (newline-delimited JSON-RPC 2.0),
//! implementing all 10 publishing, library, and contest composition tools of Phase 1–2
//! (docs/architecture.md §7.2):
//!
//! Read-only tools:
//! - `compile_and_diagnose`: typeset + preflight lint (`xcpc-lint`), page map & overflows;
//! - `render_page_png`: render one page to PNG in memory, writing nothing;
//! - `search_problems`: scan workspace index and filter/search problem metadata (no body);
//! - `get_problem`: parsed metadata, `statement*.md` / `editorial.md` text & SHA-256 hashes,
//!   samples, and `solutions/` filenames;
//! - `get_contest`: list all contests, or return one contest's metadata, frozen state,
//!   per-problem overrides + compiled page ranges, and difficulty/tag statistics.
//!
//! Write tools (refused under `--read-only`; frozen contests refused by Core):
//! - `export_pdf`: export statements or editorial PDF into the workspace;
//! - `write_problem`: atomically create/update whitelisted problem files with optional hash check;
//! - `compose_contest`: create/update a contest's ordered problem list (`A..Z`, max 26) & metadata;
//! - `set_override`: set or clear per-problem metadata overrides (`title`, `limits`, `show-metadata`);
//! - `freeze_contest`: validate, export PDFs, and atomically snapshot-freeze a contest.
//!
//! Security boundary: unfreezing a contest is intentionally NOT exposed over MCP; it is only
//! available to a human via the GUI or `xcpc contest unfreeze` with explicit confirmation.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::Result;
use base64::Engine as _;
use serde_json::{Map, Value, json};
use xcpc_convert::publish::{self, Kind, Target};
use xcpc_domain::{
    ContestMetaPatch, Difficulty, GroupFilter, Language, LimitsPatch, OverridePatch, Patch,
    ProblemMetaPatch, ProblemSource, SearchQuery, SyncedProblemStatus, TemplateOptionValue,
    TemplateOptionsPatch, TrainingLogEntry, TrainingLogStatus, parse_board_problem_ref,
    resolve_manual_status,
};
use xcpc_engine::{Engine, FontOptions};
use xcpc_storage::{Workspace, WorkspaceIndex};

use crate::views;

/// The protocol revisions this server speaks, newest first.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn serve(ws: Workspace, fonts: FontOptions) -> Result<()> {
    let engine = crate::engine_with_plugins(&ws, &fonts);
    let mut server = Server { engine, ws };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => server.handle(&message),
            Err(e) => Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if let Some(reply) = reply {
            writeln!(stdout, "{reply}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

pub(crate) struct Server {
    pub(crate) ws: Workspace,
    pub(crate) engine: Engine,
}

pub(crate) type ToolErr = Option<(String, String)>;

pub(crate) fn fail(code: &str, message: impl Into<String>) -> ToolErr {
    Some((code.to_owned(), message.into()))
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

impl Server {
    /// The reply to one message; none for a notification.
    fn handle(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned()?;
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Value::as_str);
                let version = asked
                    .filter(|v| VERSIONS.contains(v))
                    .unwrap_or(VERSIONS[0]);
                json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false },
                    },
                    "serverInfo": { "name": "xcpc", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": crate::guides::MCP_INSTRUCTIONS,
                })
            }
            "ping" => json!({}),
            "resources/list" => json!({ "resources": crate::guides::list_resources() }),
            "resources/read" => {
                let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                    return Some(error(id, -32602, "`uri` is required and must be a string"));
                };
                match crate::guides::read_resource(uri) {
                    Some(res) => res,
                    None => return Some(error(id, -32002, &format!("unknown resource {uri:?}"))),
                }
            }
            "tools/list" => json!({ "tools": tools() }),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = match params.get("arguments") {
                    None | Some(Value::Null) => json!({}),
                    Some(v) => v.clone(),
                };
                match self.call(name, &args) {
                    Ok(result) => result,
                    Err(Some((code, message))) => json!({
                        "content": [{ "type": "text", "text": json!({ "code": code, "message": message }).to_string() }],
                        "isError": true,
                    }),
                    Err(None) => return Some(error(id, -32602, &format!("unknown tool {name:?}"))),
                }
            }
            _ => return Some(error(id, -32601, &format!("method {method:?} not found"))),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    /// A tool's result; `Err(None)` for a tool that does not exist.
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, ToolErr> {
        let Some(obj) = args.as_object() else {
            return if is_known_tool(name) {
                Err(fail("invalid_arguments", "`arguments` must be an object"))
            } else {
                Err(None)
            };
        };

        match name {
            "compile_and_diagnose" => self.tool_compile_and_diagnose(obj),
            "render_page_png" => self.tool_render_page_png(obj),
            "export_pdf" => self.tool_export_pdf(obj),
            "list_templates" => self.tool_list_templates(obj),
            "add_template" => self.tool_add_template(obj),
            "search_problems" => self.tool_search_problems(obj),
            "manage_groups" => self.tool_manage_groups(obj),
            "batch_update_problems" => self.tool_batch_update_problems(obj),
            "batch_delete_problems" => self.tool_batch_delete_problems(obj),
            "get_problem" => self.tool_get_problem(obj),
            "get_contest" => self.tool_get_contest(obj),
            "write_problem" => self.tool_write_problem(obj),
            "duplicate_problem" => self.tool_duplicate_problem(obj),
            "compose_contest" => self.tool_compose_contest(obj),
            "set_override" => self.tool_set_override(obj),
            "set_template_options" => self.tool_set_template_options(obj),
            "freeze_contest" => self.tool_freeze_contest(obj),
            "archive_contest" => self.tool_set_contest_archived(obj, true),
            "unarchive_contest" => self.tool_set_contest_archived(obj, false),
            "inspect_package" => self.tool_inspect_package(obj),
            "inspect_test_case" => self.tool_inspect_test_case(obj),
            "init_package" => self.tool_init_package(obj),
            "build_package" => self.tool_build_package(obj),
            "stress_package" => self.tool_stress_package(obj),
            "audit_contest" => self.tool_audit_contest(obj),
            "run_external_solution" => self.tool_run_external_solution(obj),
            "import_polygon" => self.tool_import_polygon(obj),
            "import_xcpc_package" => self.tool_import_xcpc_package(obj),
            "export_oj_package" => self.tool_export_oj_package(obj),
            "export_xcpc_package" => self.tool_export_xcpc_package(obj),
            "get_training_dashboard" => self.tool_get_training_dashboard(obj),
            "get_training_progression" => self.tool_get_training_progression(obj),
            "set_skill_status" => self.tool_set_skill_status(obj),
            "set_domain_skill_status" => self.tool_set_domain_skill_status(obj),
            "list_problem_sheets" => self.tool_list_problem_sheets(obj),
            "get_problem_sheet" => self.tool_get_problem_sheet(obj),
            "upsert_problem_sheet" => self.tool_upsert_problem_sheet(obj),
            "add_problem_sheet_item" => self.tool_add_problem_sheet_item(obj),
            "set_training_status" => self.tool_set_training_status(obj),
            "ingest_problem" => self.tool_ingest_problem(obj),
            "log_training_record" => self.tool_log_training_record(obj),
            "get_oj_platforms_metadata" => self.tool_get_oj_platforms_metadata(obj),
            "set_training_difficulty" => self.tool_set_training_difficulty(obj),
            "get_practice_view" => self.tool_get_practice_view(obj),
            "bind_practice" => self.tool_bind_practice(obj),
            "list_training_submissions" => self.tool_list_training_submissions(obj),
            "list_upcoming_contests" => self.tool_list_upcoming_contests(obj),
            "search_snippets" => self.tool_search_snippets(obj),
            "get_snippet" => self.tool_get_snippet(obj),
            "get_trd" => self.tool_get_trd(obj),
            "bundle_code" => self.tool_bundle_code(obj),
            "verify_snippet" => self.tool_verify_snippet(obj),
            "write_snippet" => self.tool_write_snippet(obj),
            "compose_trd" => self.tool_compose_trd(obj),
            "freeze_trd" => self.tool_freeze_trd(obj),
            "info_list_sources" => self.tool_info_list_sources(obj),
            "info_list_items" => self.tool_info_list_items(obj),
            "info_get_item" => self.tool_info_get_item(obj),
            "info_list_nav" => self.tool_info_list_nav(obj),
            "info_list_boards" => self.tool_info_list_boards(obj),
            "info_get_board_summary" => self.tool_info_get_board_summary(obj),
            "info_list_vp_sessions" => self.tool_info_list_vp_sessions(obj),
            "info_get_vp_detail" => self.tool_info_get_vp_detail(obj),
            "wiki_search" => self.tool_wiki_search(obj),
            "wiki_get_toc" => self.tool_wiki_get_toc(obj),
            "wiki_get_section" => self.tool_wiki_get_section(obj),
            "list_notes" => self.tool_list_notes(obj),
            "read_note" => self.tool_read_note(obj),
            "write_note" => self.tool_write_note(obj),
            "wiki_resolve_skill" => self.tool_wiki_resolve_skill(obj),
            _ => Err(None),
        }
    }

    fn tool_compile_and_diagnose(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let what = What::parse(args).map_err(|m| fail("invalid_arguments", m))?;
        let report = match what.target {
            McpTarget::Trd(id) => {
                let statuses = xcpc_judge::all_snippet_verify_statuses(&self.ws)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                let (_, _, report) = publish::check_trd(&self.ws, &mut self.engine, &id, &statuses)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                report
            }
            McpTarget::Publish(target) => {
                let (_, _, report) = publish::check(
                    &self.ws,
                    &mut self.engine,
                    &target,
                    what.kind,
                    what.language,
                    None,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                report
            }
        };
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    fn tool_render_page_png(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let what = What::parse(args).map_err(|m| fail("invalid_arguments", m))?;
        let page = match args.get("page") {
            None | Some(Value::Null) => 1usize,
            Some(v) => v
                .as_u64()
                .ok_or_else(|| fail("invalid_arguments", "`page` must be a positive integer"))?
                as usize,
        };
        let scale = match args.get("scale") {
            None | Some(Value::Null) => 1.5_f32,
            Some(v) => {
                let s = v
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| fail("invalid_arguments", "`scale` must be a finite number"))?;
                s.clamp(0.5, 4.0) as f32
            }
        };
        let (compiled, report) = match what.target {
            McpTarget::Trd(id) => {
                let (compiled, _, report) = publish::compile_trd(&self.ws, &mut self.engine, &id)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                (compiled, report)
            }
            McpTarget::Publish(target) => {
                let (compiled, _, report) = publish::check(
                    &self.ws,
                    &mut self.engine,
                    &target,
                    what.kind,
                    what.language,
                    None,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                (compiled, report)
            }
        };
        let Some(compiled) = compiled else {
            return Ok(structured(
                serde_json::to_value(&report).expect("serializable"),
            ));
        };
        let png = page
            .checked_sub(1)
            .and_then(|p| compiled.render_png(p, scale))
            .ok_or_else(|| {
                fail(
                    "no_such_page",
                    format!("page {page} of {}", compiled.page_count()),
                )
            })?;
        Ok(json!({
            "content": [
                { "type": "image", "mimeType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(png) },
                { "type": "text", "text": format!("page {page} of {}", compiled.page_count()) },
            ],
        }))
    }

    fn tool_export_pdf(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let what = What::parse(args).map_err(|m| fail("invalid_arguments", m))?;
        match what.target {
            McpTarget::Trd(id) => {
                let output = opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))?;
                let out_path = output.as_deref().map(Path::new);
                let (written, report) =
                    publish::export_trd_pdf(&self.ws, &mut self.engine, &id, out_path)
                        .map_err(|e| fail(e.code(), e.to_string()))?;
                let mut value = serde_json::to_value(&report).expect("serializable");
                if let Some(rel) = written {
                    value["output"] = json!(rel);
                }
                Ok(structured(value))
            }
            McpTarget::Publish(target) => {
                let output =
                    match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
                        Some(path) => path,
                        None => publish::default_output(&self.ws, &target, what.kind),
                    };
                self.ws
                    .check_writable(&output)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                let (compiled, _, report) = publish::check(
                    &self.ws,
                    &mut self.engine,
                    &target,
                    what.kind,
                    what.language,
                    None,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                let mut value = serde_json::to_value(&report).expect("serializable");
                if let (Some(compiled), true) = (compiled, report.ok) {
                    let pdf = compiled.pdf().map_err(|e| {
                        fail(
                            "pdf_failed",
                            e.first().map(|d| d.message.clone()).unwrap_or_default(),
                        )
                    })?;
                    self.ws
                        .write(&output, &pdf)
                        .map_err(|e| fail(e.code(), e.to_string()))?;
                    value["output"] = json!(output);
                }
                Ok(structured(value))
            }
        }
    }

    fn tool_search_problems(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let query = opt_str(args, "query").map_err(|m| fail("invalid_arguments", m))?;
        let text = opt_str(args, "text").map_err(|m| fail("invalid_arguments", m))?;
        let tags = opt_str_vec(args, "tags").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty_min =
            opt_difficulty(args, "difficulty_min").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty_max =
            opt_difficulty(args, "difficulty_max").map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform").map_err(|m| fail("invalid_arguments", m))?;
        let group = opt_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let ungrouped = opt_bool(args, "ungrouped").map_err(|m| fail("invalid_arguments", m))?;

        if group.is_some() && ungrouped == Some(true) {
            return Err(fail(
                "invalid_arguments",
                "specify only one of `group` or `ungrouped`",
            ));
        }
        let group_filter = if ungrouped == Some(true) {
            Some(GroupFilter::Ungrouped)
        } else {
            group.map(GroupFilter::Named)
        };

        let index = WorkspaceIndex::scan(&self.ws).map_err(|e| fail(e.code(), e.to_string()))?;
        let search = SearchQuery {
            text: query.or(text),
            tags,
            difficulty_min,
            difficulty_max,
            platform,
            group: group_filter,
        };
        let problems = index.search_problems(&search);
        Ok(structured(json!({
            "ok": true,
            "problems": problems,
        })))
    }

    fn tool_manage_groups(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(
            args,
            &["action", "name", "new_name", "order"],
            "manage_groups",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let action = req_str(args, "action").map_err(|m| fail("invalid_arguments", m))?;
        match action.as_str() {
            "list" => {
                let (groups, ungrouped_count) = self
                    .ws
                    .list_groups()
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "groups": groups,
                    "ungrouped_count": ungrouped_count,
                })))
            }
            "create" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let name = req_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
                let norm = self
                    .ws
                    .create_group(&name)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "name": norm,
                })))
            }
            "rename" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let name = req_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
                let new_name =
                    req_str(args, "new_name").map_err(|m| fail("invalid_arguments", m))?;
                let report = self
                    .ws
                    .rename_group(&name, &new_name)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "old_name": report.old_name,
                    "new_name": report.new_name,
                    "updated_problems": report.updated_problems,
                })))
            }
            "delete" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let name = req_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
                let report = self
                    .ws
                    .delete_group(&name)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "name": report.name,
                    "ungrouped_problems": report.ungrouped_problems,
                })))
            }
            "reorder" => {
                if self.ws.is_read_only() {
                    return Err(fail("read_only", "the workspace is open read-only"));
                }
                let order = req_str_vec(args, "order").map_err(|m| fail("invalid_arguments", m))?;
                let groups = self
                    .ws
                    .reorder_groups(&order)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "groups": groups,
                })))
            }
            other => Err(fail(
                "invalid_arguments",
                format!(
                    "unknown action {other:?}: expected \"list\", \"create\", \"rename\", \"delete\", or \"reorder\""
                ),
            )),
        }
    }

    fn tool_batch_update_problems(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["ids", "group", "tags_add", "tags_remove", "difficulty"],
            "batch_update_problems",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
        let group = patch_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let tags_add = opt_str_vec(args, "tags_add").map_err(|m| fail("invalid_arguments", m))?;
        let tags_remove =
            opt_str_vec(args, "tags_remove").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty =
            patch_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;

        let report = self
            .ws
            .batch_update_problems(&ids, &group, &tags_add, &tags_remove, &difficulty)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    fn tool_batch_delete_problems(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["ids"], "batch_delete_problems")
            .map_err(|m| fail("invalid_arguments", m))?;
        let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
        let report = self
            .ws
            .batch_delete_problems(&ids)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    fn tool_get_problem(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let detail =
            views::problem_detail(&self.ws, &id).map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&detail).expect("serializable"),
        ))
    }

    fn tool_get_contest(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        match id {
            None => {
                let contests =
                    views::list_contests(&self.ws).map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "contests": contests,
                })))
            }
            Some(id) => {
                let detail = views::contest_detail(&self.ws, &mut self.engine, &id)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(
                    serde_json::to_value(&detail).expect("serializable"),
                ))
            }
        }
    }

    fn tool_write_problem(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let files_obj = args
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                fail(
                    "invalid_arguments",
                    "`files` is required and must be an object mapping relative paths to strings",
                )
            })?;
        let mut files = BTreeMap::new();
        for (k, v) in files_obj {
            let content = v.as_str().ok_or_else(|| {
                fail(
                    "invalid_arguments",
                    format!("`files[{k:?}]` must be a string"),
                )
            })?;
            files.insert(k.clone(), content.to_owned());
        }
        let expected_hash =
            opt_str(args, "expected_hash").map_err(|m| fail("invalid_arguments", m))?;

        let hashes = self
            .ws
            .write_problem_files(&id, &files, expected_hash.as_deref())
            .map_err(|e| fail(e.code(), e.to_string()))?;

        let touches_statement_or_meta = files.keys().any(|k| {
            k == "problem.toml"
                || k == "editorial.md"
                || (k.starts_with("statement") && k.ends_with(".md"))
                || k.starts_with("samples/")
        });

        let mut payload = json!({
            "ok": true,
            "id": id,
            "hashes": hashes,
        });
        if touches_statement_or_meta {
            let lint_opts = xcpc_lint::LintOptions {
                skip_package_freshness: true,
                ..xcpc_lint::LintOptions::default()
            };
            if let Ok(findings) = xcpc_lint::lint_problem(&self.ws, &id, &lint_opts)
                && !findings.is_empty()
            {
                payload["warnings"] = serde_json::to_value(&findings).expect("serializable");
            }
        }
        Ok(structured(payload))
    }

    fn tool_compose_contest(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        const ALLOWED_KEYS: &[&str] = &[
            "id",
            "problems",
            "name",
            "location",
            "date",
            "author",
            "language",
            "template",
            "show-metadata",
            "show_metadata",
            "cover",
            "blank-pages",
            "blank_pages",
        ];
        reject_unknown_keys(args, ALLOWED_KEYS, "compose_contest")
            .map_err(|m| fail("invalid_arguments", m))?;

        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let problems = req_str_vec(args, "problems").map_err(|m| fail("invalid_arguments", m))?;

        let name = opt_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
        let location = patch_str(args, "location").map_err(|m| fail("invalid_arguments", m))?;
        let date = patch_str(args, "date").map_err(|m| fail("invalid_arguments", m))?;
        let author = patch_str(args, "author").map_err(|m| fail("invalid_arguments", m))?;
        let language = match opt_str(args, "language").map_err(|m| fail("invalid_arguments", m))? {
            None => None,
            Some(l) => Some(
                Language::parse(&l)
                    .ok_or_else(|| fail("invalid_arguments", format!("unknown language {l:?}")))?,
            ),
        };
        let template = patch_str(args, "template").map_err(|m| fail("invalid_arguments", m))?;
        let show_metadata = opt_bool_alias(args, "show-metadata", "show_metadata")
            .map_err(|m| fail("invalid_arguments", m))?;
        let cover = patch_bool(args, "cover").map_err(|m| fail("invalid_arguments", m))?;
        let blank_pages = opt_bool_alias(args, "blank-pages", "blank_pages")
            .map_err(|m| fail("invalid_arguments", m))?;

        let patch = ContestMetaPatch {
            name,
            location,
            date,
            author,
            language,
            template,
            show_metadata,
            cover,
            blank_pages,
            ..Default::default()
        };
        let has_patch = patch != ContestMetaPatch::default();
        let contest = self
            .ws
            .compose_contest(&id, &problems, has_patch.then_some(&patch))
            .map_err(|e| fail(e.code(), e.to_string()))?;

        Ok(structured(json!({
            "ok": true,
            "id": contest.id,
            "dir": contest.dir,
            "meta": contest.meta,
        })))
    }

    fn tool_set_override(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let contest_id = req_str(args, "contest").map_err(|m| fail("invalid_arguments", m))?;
        let label = req_str(args, "label").map_err(|m| fail("invalid_arguments", m))?;
        let fields = args
            .get("fields")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                fail(
                    "invalid_arguments",
                    "`fields` is required and must be an object",
                )
            })?;
        reject_unknown_keys(
            fields,
            &[
                "title",
                "limits",
                "show-metadata",
                "show_metadata",
                "options",
            ],
            "fields",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let title = patch_str(fields, "title").map_err(|m| fail("invalid_arguments", m))?;
        let show_metadata = patch_bool_alias(fields, "show-metadata", "show_metadata")
            .map_err(|m| fail("invalid_arguments", m))?;
        let limits = match fields.get("limits") {
            None => LimitsPatch::default(),
            Some(Value::Null) => LimitsPatch::clear_all(),
            Some(Value::Object(lim_obj)) => {
                reject_unknown_keys(lim_obj, &["time", "memory", "input", "output"], "limits")
                    .map_err(|m| fail("invalid_arguments", m))?;
                LimitsPatch {
                    time: patch_str(lim_obj, "time").map_err(|m| fail("invalid_arguments", m))?,
                    memory: patch_str(lim_obj, "memory")
                        .map_err(|m| fail("invalid_arguments", m))?,
                    input: patch_str(lim_obj, "input").map_err(|m| fail("invalid_arguments", m))?,
                    output: patch_str(lim_obj, "output")
                        .map_err(|m| fail("invalid_arguments", m))?,
                }
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`fields.limits` must be an object or null",
                ));
            }
        };
        let options = match fields.get("options") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(outer)) => {
                parse_namespaced_options_patch(outer).map_err(|m| fail("invalid_arguments", m))?
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`fields.options` must be an object mapping template IDs to option patches",
                ));
            }
        };

        let patch = OverridePatch {
            title,
            limits,
            show_metadata,
            options,
        };
        let contest = self
            .ws
            .set_override(&contest_id, &label, &patch)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let item = contest.meta.problems.iter().find(|p| p.label == label);

        Ok(structured(json!({
            "ok": true,
            "contest": contest.id,
            "label": label,
            "item": item,
            "meta": contest.meta,
        })))
    }

    fn tool_list_templates(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &[], "list_templates")
            .map_err(|m| fail("invalid_arguments", m))?;
        self.engine.reset_files();
        let templates = publish::list_templates(&self.ws, &self.engine);
        let presets = xcpc_engine::list_presets();
        let default_tpl = self
            .ws
            .default_template()
            .unwrap_or_else(|| "olymp-classic".into());
        let default_editorial_tpl = self.ws.default_editorial_template();
        let workspace_options = self.ws.workspace_template_options();
        Ok(structured(json!({
            "ok": true,
            "default": default_tpl,
            "default_editorial": default_editorial_tpl,
            "workspace_options": workspace_options,
            "templates": templates,
            "presets": presets,
        })))
    }

    fn tool_add_template(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &["preset", "name"], "add_template")
            .map_err(|m| fail("invalid_arguments", m))?;
        let preset = req_str(args, "preset").map_err(|m| fail("invalid_arguments", m))?;
        let name = opt_str(args, "name").map_err(|m| fail("invalid_arguments", m))?;
        let rel = self
            .ws
            .install_preset_template(&preset, name.as_deref())
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let id = name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(preset.as_str())
            .to_owned();
        self.engine.reset_files();
        Ok(structured(json!({
            "ok": true,
            "preset": preset,
            "id": id,
            "path": rel,
        })))
    }

    fn tool_set_template_options(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(
            args,
            &["scope", "id", "template", "editorial_template", "options"],
            "set_template_options",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let scope = req_str(args, "scope").map_err(|m| fail("invalid_arguments", m))?;
        let template_patch =
            patch_str(args, "template").map_err(|m| fail("invalid_arguments", m))?;
        let editorial_template_patch =
            patch_str(args, "editorial_template").map_err(|m| fail("invalid_arguments", m))?;
        let options_patch = match args.get("options") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(outer)) => {
                parse_namespaced_options_patch(outer).map_err(|m| fail("invalid_arguments", m))?
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`options` must be an object mapping template IDs to option patches",
                ));
            }
        };

        match scope.as_str() {
            "workspace" => {
                self.ws
                    .update_workspace_templates(
                        &template_patch,
                        &editorial_template_patch,
                        &options_patch,
                    )
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "scope": "workspace",
                    "default": self.ws.default_template().unwrap_or_else(|| "olymp-classic".into()),
                    "default_editorial": self.ws.default_editorial_template(),
                    "workspace_options": self.ws.workspace_template_options(),
                })))
            }
            "contest" => {
                let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
                let patch = ContestMetaPatch {
                    template: template_patch,
                    editorial_template: editorial_template_patch,
                    template_options: options_patch,
                    ..Default::default()
                };
                let meta = self
                    .ws
                    .update_contest_meta(&id, &patch)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "scope": "contest",
                    "id": id,
                    "meta": meta,
                })))
            }
            "problem" => {
                let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
                let patch = ProblemMetaPatch {
                    template_options: options_patch,
                    ..Default::default()
                };
                let meta = self
                    .ws
                    .update_problem_meta(&id, &patch)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
                Ok(structured(json!({
                    "ok": true,
                    "scope": "problem",
                    "id": id,
                    "meta": meta,
                })))
            }
            other => Err(fail(
                "invalid_arguments",
                format!(
                    "unknown scope {other:?}: expected \"workspace\", \"contest\", or \"problem\""
                ),
            )),
        }
    }

    fn tool_duplicate_problem(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &["source_id", "new_id", "title"], "duplicate_problem")
            .map_err(|m| fail("invalid_arguments", m))?;
        let source_id = req_str(args, "source_id").map_err(|m| fail("invalid_arguments", m))?;
        let new_id = req_str(args, "new_id").map_err(|m| fail("invalid_arguments", m))?;
        let title = opt_str(args, "title").map_err(|m| fail("invalid_arguments", m))?;
        let problem = self
            .ws
            .duplicate_problem(&source_id, &new_id, title.as_deref())
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let statements: Vec<String> = problem
            .statements
            .iter()
            .map(|s| s.file.path.clone())
            .collect();
        Ok(structured(json!({
            "ok": true,
            "source_id": source_id,
            "id": problem.id,
            "title": problem.meta.title,
            "path": problem.dir,
            "statements": statements,
            "samples": problem.samples.len(),
            "has_editorial": problem.editorial.is_some(),
        })))
    }

    fn tool_set_contest_archived(
        &mut self,
        args: &Map<String, Value>,
        archived: bool,
    ) -> Result<Value, ToolErr> {
        let tool_name = if archived {
            "archive_contest"
        } else {
            "unarchive_contest"
        };
        reject_unknown_keys(args, &["id"], tool_name).map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let meta = self
            .ws
            .set_contest_archived(&id, archived)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(json!({
            "ok": true,
            "id": id,
            "archived": meta.archived,
            "frozen": meta.frozen,
        })))
    }

    fn tool_freeze_contest(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let outcome = publish::freeze_contest(&self.ws, &mut self.engine, &id)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&outcome.report).expect("serializable");
        value["id"] = json!(id);
        value["frozen"] = json!(outcome.frozen);
        value["outputs"] = json!(outcome.outputs);
        value["ok"] = json!(outcome.frozen);
        Ok(structured(value))
    }

    fn tool_inspect_package(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &["id"], "inspect_package")
            .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let insp = xcpc_judge::inspect_package(&self.ws, &id)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&insp).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_inspect_test_case(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(
            args,
            &["id", "test", "head_lines", "tail_lines"],
            "inspect_test_case",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let selector = match args.get("test") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) if n.as_u64().is_some() => n.as_u64().unwrap().to_string(),
            _ => {
                return Err(fail(
                    "invalid_arguments",
                    "`test` is required and must be a test name or 1-based index",
                ));
            }
        };
        let head_lines = opt_u32(args, "head_lines")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(20) as usize;
        let tail_lines = opt_u32(args, "tail_lines")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(20) as usize;
        let preview =
            xcpc_judge::inspect_test_case(&self.ws, &id, &selector, head_lines, tail_lines)
                .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&preview).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_init_package(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "id",
                "grader",
                "sample_grader",
                "interactive",
                "runs",
                "subtasks",
            ],
            "init_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let grader = opt_bool(args, "grader")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let sample_grader = opt_bool(args, "sample_grader")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        if sample_grader && !grader {
            return Err(fail(
                "invalid_arguments",
                "`sample_grader` requires `grader: true`",
            ));
        }
        let interactive = opt_bool(args, "interactive")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let runs = opt_u32(args, "runs").map_err(|m| fail("invalid_arguments", m))?;
        let subtasks = opt_bool(args, "subtasks")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let opts = xcpc_judge::InitPackageOptions {
            interactive,
            grader,
            sample_grader,
            runs,
            subtasks,
        };
        let res = xcpc_judge::init_package_with_options(&self.ws, &id, &opts).map_err(|e| {
            if e.code() == "not_found" {
                fail(
                    "not_found",
                    format!(
                        "problem {id:?} does not exist yet (problems/{id}/problem.toml not found). \
                         Call `write_problem` first to create `problem.toml` (with `title` and `[limits]`), \
                         `statement.md`, and `samples/`, then call `init_package`."
                    ),
                )
            } else {
                fail(e.code(), e.to_string())
            }
        })?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_build_package(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["id", "mode", "tests", "solutions", "jobs", "contest"],
            "build_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let mode_raw = opt_str(args, "mode").map_err(|m| fail("invalid_arguments", m))?;
        let tests = opt_str_vec(args, "tests").map_err(|m| fail("invalid_arguments", m))?;
        let solutions = opt_str_vec(args, "solutions").map_err(|m| fail("invalid_arguments", m))?;
        let jobs = opt_u32(args, "jobs")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|n| n.max(1) as usize);
        let contest = opt_str(args, "contest").map_err(|m| fail("invalid_arguments", m))?;

        if mode_raw.as_deref() == Some("sanitize") {
            let opts = xcpc_judge::SanitizeOptions {
                tests,
                solutions,
                jobs,
                ..Default::default()
            };
            let report = xcpc_judge::sanitize_package(&self.ws, &id, &opts, None, None)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            return Ok(structured(
                serde_json::to_value(&report).expect("serializable"),
            ));
        }

        let mode = match mode_raw.as_deref() {
            None | Some("debug") => xcpc_judge::BuildMode::Debug,
            Some("verify") => xcpc_judge::BuildMode::Verify,
            Some(other) => {
                return Err(fail(
                    "invalid_arguments",
                    format!(
                        "unknown mode {other:?}: expected \"debug\", \"verify\", or \"sanitize\""
                    ),
                ));
            }
        };

        let opts = xcpc_judge::BuildOptions {
            mode,
            tests,
            solutions,
            jobs,
            solution_jobs: jobs,
            contest,
            ..Default::default()
        };
        let report = xcpc_judge::build_package(&self.ws, &id, &opts, None, None)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(
            serde_json::to_value(&report).expect("serializable"),
        ))
    }

    fn tool_audit_contest(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &["id"], "audit_contest")
            .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let report = views::audit_contest_with_lint(&self.ws, &id)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&report).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_run_external_solution(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(
            args,
            &["target", "id", "path", "paths", "auto_build", "jobs"],
            "run_external_solution",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let target = req_str(args, "target").map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let auto_build = opt_bool(args, "auto_build")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        if auto_build && self.ws.is_read_only() {
            return Err(fail(
                "read_only",
                "cannot auto-build problem packages when the workspace is open read-only",
            ));
        }
        let jobs = opt_u32(args, "jobs")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|n| n.max(1) as usize);
        let opts = xcpc_judge::ExternalRunOptions {
            auto_build,
            jobs,
            ..Default::default()
        };

        let single_path = opt_str(args, "path").map_err(|m| fail("invalid_arguments", m))?;
        let has_paths = args.get("paths").is_some_and(|v| !v.is_null());

        match target.as_str() {
            "problem" => {
                if single_path.is_some() && has_paths {
                    return Err(fail(
                        "invalid_arguments",
                        "specify only one of `path` or `paths`",
                    ));
                }
                let raw_paths: Vec<String> = if let Some(p) = single_path {
                    vec![p]
                } else if has_paths {
                    let v = req_str_vec(args, "paths").map_err(|m| fail("invalid_arguments", m))?;
                    if v.is_empty() {
                        return Err(fail("invalid_arguments", "`paths` must not be empty"));
                    }
                    v
                } else {
                    return Err(fail(
                        "invalid_arguments",
                        "specify `path` or `paths` when `target` is \"problem\"",
                    ));
                };

                let mut resolved_files = Vec::with_capacity(raw_paths.len());
                for p in &raw_paths {
                    let raw = Path::new(p);
                    if !is_supported_source_path(p) {
                        return Err(fail(
                            "invalid_arguments",
                            format!(
                                "unsupported external source file (expected C/C++ source): {p:?}"
                            ),
                        ));
                    }
                    let resolved: PathBuf = if raw.is_absolute() {
                        raw.to_path_buf()
                    } else {
                        self.ws
                            .resolve(p)
                            .map_err(|e| fail(e.code(), e.to_string()))?
                    };
                    resolved_files.push(resolved);
                }

                let report = xcpc_judge::run_external_solutions_for_problem(
                    &self.ws,
                    &id,
                    &resolved_files,
                    &opts,
                    None,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                let mut value = serde_json::to_value(&report).expect("serializable");
                value["ok"] = json!(true);
                Ok(structured(value))
            }
            "contest" => {
                if has_paths {
                    return Err(fail(
                        "invalid_arguments",
                        "use `path` (a directory) when `target` is \"contest\"",
                    ));
                }
                let dir_str = single_path.ok_or_else(|| {
                    fail(
                        "invalid_arguments",
                        "`path` (directory) is required when `target` is \"contest\"",
                    )
                })?;
                let raw = Path::new(&dir_str);
                let resolved_dir: PathBuf = if raw.is_absolute() {
                    raw.to_path_buf()
                } else {
                    self.ws
                        .resolve(&dir_str)
                        .map_err(|e| fail(e.code(), e.to_string()))?
                };
                let report = xcpc_judge::run_external_solutions_for_contest(
                    &self.ws,
                    &id,
                    &resolved_dir,
                    &opts,
                    None,
                )
                .map_err(|e| fail(e.code(), e.to_string()))?;
                let mut value = serde_json::to_value(&report).expect("serializable");
                value["ok"] = json!(true);
                Ok(structured(value))
            }
            other => Err(fail(
                "invalid_arguments",
                format!("unknown target {other:?}: expected \"problem\" or \"contest\""),
            )),
        }
    }

    fn tool_stress_package(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["id", "gen", "args", "solutions", "max_iter", "timeout"],
            "stress_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let generator = req_str(args, "gen").map_err(|m| fail("invalid_arguments", m))?;
        let gen_args = opt_str(args, "args")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or_default();
        let solutions = opt_str_vec(args, "solutions").map_err(|m| fail("invalid_arguments", m))?;
        let max_iter = opt_u32(args, "max_iter")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(100);
        let timeout_secs = opt_u32(args, "timeout")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(u64::from)
            .unwrap_or(30);

        let opts = xcpc_judge::StressOptions {
            generator,
            args: gen_args,
            solutions,
            max_iter,
            timeout_secs,
            ..Default::default()
        };
        let res = xcpc_judge::stress_package(&self.ws, &id, &opts, None)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_import_polygon(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["zip_path", "id", "group", "no_auto_group"],
            "import_polygon",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let zip_path = req_str(args, "zip_path").map_err(|m| fail("invalid_arguments", m))?;
        let target_id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let group = opt_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let no_auto_group = opt_bool(args, "no_auto_group")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        // Security boundary (docs/architecture.md §7.3): strictly require a `.zip` extension
        // before opening any external file; all writes remain confined to the workspace.
        let raw_path = Path::new(&zip_path);
        let is_zip = !zip_path.ends_with('/')
            && !zip_path.ends_with('\\')
            && raw_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            return Err(fail(
                "invalid_arguments",
                format!("`zip_path` must point to a .zip file (got {zip_path:?})"),
            ));
        }

        let resolved_zip: PathBuf = if raw_path.is_absolute() {
            raw_path.to_path_buf()
        } else {
            self.ws
                .resolve(&zip_path)
                .map_err(|e| fail(e.code(), e.to_string()))?
        };

        let opts = xcpc_packages::PolygonImportOptions {
            target_id,
            group,
            no_auto_group,
            ..Default::default()
        };
        let res = xcpc_packages::import_polygon(&self.ws, &resolved_zip, &opts)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_export_oj_package(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["format", "target", "id", "ids", "output", "force"],
            "export_oj_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let format_raw = req_str(args, "format").map_err(|m| fail("invalid_arguments", m))?;
        let format = xcpc_packages::OjFormat::parse(&format_raw).ok_or_else(|| {
            fail(
                "invalid_arguments",
                format!("unknown format {format_raw:?}: expected \"domjudge\" or \"hydro\""),
            )
        })?;
        let target_raw = req_str(args, "target").map_err(|m| fail("invalid_arguments", m))?;
        let force = opt_bool(args, "force")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        if target_raw == "problems" {
            if args.get("id").is_some_and(|v| !v.is_null()) {
                return Err(fail(
                    "invalid_arguments",
                    "use `ids` (not `id`) when `target` is \"problems\"",
                ));
            }
            let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
            if ids.is_empty() {
                return Err(fail("invalid_arguments", "`ids` must not be empty"));
            }
            let output_rel =
                match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
                    Some(rel) => rel,
                    None => xcpc_packages::default_batch_export_dir(format)
                        .to_string_lossy()
                        .into_owned(),
                };
            self.ws
                .check_writable(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let output_path = self
                .ws
                .resolve(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let build_root = self.ws.root().join("build");
            if !output_path.starts_with(&build_root) {
                return Err(fail(
                    "path_escape",
                    format!(
                        "`output` for batch export must stay inside `build/` (got {output_rel:?})"
                    ),
                ));
            }
            let opts = xcpc_packages::ExportOjOptions {
                format,
                output_path,
                force,
                language: None,
            };
            let res = xcpc_packages::export_oj_packages_batch(&self.ws, &ids, &opts, None, None)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            return Ok(structured(
                serde_json::to_value(&res).expect("serializable"),
            ));
        }

        if args.get("ids").is_some_and(|v| !v.is_null()) {
            return Err(fail(
                "invalid_arguments",
                "`ids` is only valid when `target` is \"problems\"",
            ));
        }
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let target = match target_raw.as_str() {
            "problem" => xcpc_packages::ExportTarget::Problem(id.clone()),
            "contest" => xcpc_packages::ExportTarget::Contest(id.clone()),
            other => {
                return Err(fail(
                    "invalid_arguments",
                    format!(
                        "unknown target {other:?}: expected \"problem\", \"contest\", or \"problems\""
                    ),
                ));
            }
        };
        let output_rel = match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
            Some(rel) => rel,
            None => match &target {
                xcpc_packages::ExportTarget::Problem(slug) => {
                    format!("build/{slug}-{}.zip", format.as_str())
                }
                xcpc_packages::ExportTarget::Contest(cid) => {
                    format!("build/{cid}-{}", format.as_str())
                }
            },
        };
        self.ws
            .check_writable(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let output_path = self
            .ws
            .resolve(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;

        let opts = xcpc_packages::ExportOjOptions {
            format,
            output_path,
            force,
            language: None,
        };
        let res = xcpc_packages::export_oj_package(&self.ws, &target, &opts)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_import_xcpc_package(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["zip_path", "id", "group", "no_auto_group"],
            "import_xcpc_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let zip_path = req_str(args, "zip_path").map_err(|m| fail("invalid_arguments", m))?;
        let target_id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let group = opt_str(args, "group").map_err(|m| fail("invalid_arguments", m))?;
        let no_auto_group = opt_bool(args, "no_auto_group")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        let raw_path = Path::new(&zip_path);
        let is_zip = !zip_path.ends_with('/')
            && !zip_path.ends_with('\\')
            && raw_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            return Err(fail(
                "invalid_arguments",
                format!("`zip_path` must point to a .zip file (got {zip_path:?})"),
            ));
        }

        let resolved_zip: PathBuf = if raw_path.is_absolute() {
            raw_path.to_path_buf()
        } else {
            self.ws
                .resolve(&zip_path)
                .map_err(|e| fail(e.code(), e.to_string()))?
        };

        let opts = xcpc_packages::ImportXcpcOptions {
            target_id,
            group,
            no_auto_group,
            ..Default::default()
        };
        let res = xcpc_packages::import_xcpc_package(&self.ws, &resolved_zip, &opts)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_export_xcpc_package(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["target", "id", "ids", "output"],
            "export_xcpc_package",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let target_raw = req_str(args, "target").map_err(|m| fail("invalid_arguments", m))?;

        if target_raw == "problems" {
            if args.get("id").is_some_and(|v| !v.is_null()) {
                return Err(fail(
                    "invalid_arguments",
                    "use `ids` (not `id`) when `target` is \"problems\"",
                ));
            }
            let ids = req_str_vec(args, "ids").map_err(|m| fail("invalid_arguments", m))?;
            if ids.is_empty() {
                return Err(fail("invalid_arguments", "`ids` must not be empty"));
            }
            let output_rel =
                match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
                    Some(rel) => rel,
                    None => xcpc_packages::default_batch_xcpc_export_dir()
                        .to_string_lossy()
                        .into_owned(),
                };
            self.ws
                .check_writable(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let output_path = self
                .ws
                .resolve(&output_rel)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let build_root = self.ws.root().join("build");
            if !output_path.starts_with(&build_root) {
                return Err(fail(
                    "path_escape",
                    format!(
                        "`output` for batch export must stay inside `build/` (got {output_rel:?})"
                    ),
                ));
            }
            let res =
                xcpc_packages::export_xcpc_packages_batch(&self.ws, &ids, &output_path, None, None)
                    .map_err(|e| fail(e.code(), e.to_string()))?;
            return Ok(structured(
                serde_json::to_value(&res).expect("serializable"),
            ));
        }

        if args.get("ids").is_some_and(|v| !v.is_null()) {
            return Err(fail(
                "invalid_arguments",
                "`ids` is only valid when `target` is \"problems\"",
            ));
        }
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let target = match target_raw.as_str() {
            "problem" => xcpc_packages::ExportTarget::Problem(id.clone()),
            "contest" => xcpc_packages::ExportTarget::Contest(id.clone()),
            other => {
                return Err(fail(
                    "invalid_arguments",
                    format!(
                        "unknown target {other:?}: expected \"problem\", \"contest\", or \"problems\""
                    ),
                ));
            }
        };
        let output_rel = match opt_str(args, "output").map_err(|m| fail("invalid_arguments", m))? {
            Some(rel) => rel,
            None => xcpc_packages::default_xcpc_export_path(&target)
                .to_string_lossy()
                .into_owned(),
        };
        self.ws
            .check_writable(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let output_path = self
            .ws
            .resolve(&output_rel)
            .map_err(|e| fail(e.code(), e.to_string()))?;

        let opts = xcpc_packages::ExportXcpcOptions { output_path };
        let res = xcpc_packages::export_xcpc_package(&self.ws, &target, &opts)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_get_training_dashboard(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(
            args,
            &["window", "heatmap_year", "tag_min_difficulty"],
            "get_training_dashboard",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let window = match opt_str(args, "window").map_err(|m| fail("invalid_arguments", m))? {
            None => xcpc_sync::TimeWindow::All,
            Some(raw) => raw
                .parse::<xcpc_sync::TimeWindow>()
                .map_err(|m| fail("invalid_arguments", m))?,
        };
        let heatmap_year =
            opt_i32(args, "heatmap_year").map_err(|m| fail("invalid_arguments", m))?;
        let tag_min_difficulty =
            opt_difficulty(args, "tag_min_difficulty").map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let config = xcpc_sync::SyncConfig::load(&data_dir).map_err(sync_err)?;
        let query = xcpc_sync::TrainingDashboardQuery {
            window,
            heatmap_year,
            tag_min_difficulty,
            platform: None,
            now_unix: None,
        };
        let resolver = xcpc_sync::DifficultyResolver::from_data_dir(&data_dir);
        let dashboard = xcpc_sync::compute_training_dashboard_with_resolver(
            &db,
            &config,
            Some(&self.ws),
            &query,
            &resolver,
        )
        .map_err(sync_err)?;
        let mut value = serde_json::to_value(&dashboard).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_get_training_progression(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &["preset"], "get_training_progression")
            .map_err(|m| fail("invalid_arguments", m))?;
        let preset = opt_str(args, "preset")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let (plugin_presets, plugin_overlays, plugin_sheets) =
            crate::load_plugin_progression_packs(&data_dir);
        let difficulty_resolver = Some(xcpc_sync::DifficultyResolver::from_data_dir(&data_dir));
        let opts = xcpc_sync::ProgressionOptions {
            preset_override: preset,
            workspace_key: Some(crate::progression_workspace_key(Some(&self.ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(crate::local_tz_offset_secs()),
            now_unix: Some(crate::current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver,
            ..Default::default()
        };
        let progression =
            xcpc_sync::compute_progression(&db, Some(&self.ws), &opts).map_err(sync_err)?;
        let learning_nodes: Vec<&xcpc_sync::SkillNodeState> = progression
            .nodes
            .iter()
            .filter(|n| n.level == xcpc_domain::MasteryLevel::Learning)
            .collect();
        let recommended_next: Vec<&xcpc_sync::SkillNodeState> = progression
            .nodes
            .iter()
            .filter(|n| n.recommended_next)
            .collect();

        let mut value = serde_json::to_value(&progression).expect("serializable");
        value["ok"] = json!(true);
        value["learning_nodes"] = serde_json::to_value(&learning_nodes).expect("serializable");
        value["recommended_next"] = serde_json::to_value(&recommended_next).expect("serializable");
        Ok(structured(value))
    }

    fn tool_set_skill_status(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["node_id", "status"], "set_skill_status")
            .map_err(|m| fail("invalid_arguments", m))?;

        let node_id = req_str(args, "node_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if node_id.is_empty() {
            return Err(fail("invalid_arguments", "node_id cannot be empty"));
        }
        let status_raw = req_str(args, "status").map_err(|m| fail("invalid_arguments", m))?;
        let parsed_status = status_raw
            .trim()
            .parse::<xcpc_domain::SkillManualStatus>()
            .map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let (plugin_presets, plugin_overlays, plugin_sheets) =
            crate::load_plugin_progression_packs(&data_dir);
        let ws_config = xcpc_sync::read_progression_config(&self.ws).map_err(sync_err)?;
        let resolved = xcpc_sync::resolve_progression_definitions(
            None,
            &plugin_presets,
            &plugin_overlays,
            &ws_config,
        )
        .map_err(sync_err)?;
        let known_node = resolved.tree.nodes.iter().any(|n| n.id == node_id)
            || plugin_presets
                .iter()
                .any(|p| p.tree.nodes.iter().any(|n| n.id == node_id));
        if !known_node {
            return Err(fail(
                "not_found",
                format!("unknown skill node '{node_id}' in active skill tree"),
            ));
        }

        xcpc_sync::set_skill_node_manual_status(&self.ws, &node_id, parsed_status)
            .map_err(sync_err)?;

        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let opts = xcpc_sync::ProgressionOptions {
            preset_override: None,
            workspace_key: Some(crate::progression_workspace_key(Some(&self.ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(crate::local_tz_offset_secs()),
            now_unix: Some(crate::current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver: None,
            ..Default::default()
        };
        let progression =
            xcpc_sync::compute_progression(&db, Some(&self.ws), &opts).map_err(sync_err)?;
        let updated_node = progression.nodes.iter().find(|n| n.id == node_id).cloned();

        Ok(structured(json!({
            "ok": true,
            "node_id": node_id,
            "status": parsed_status.to_string(),
            "node": updated_node,
            "tree_summary": progression.tree_summary,
        })))
    }

    fn tool_list_problem_sheets(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &[], "list_problem_sheets")
            .map_err(|m| fail("invalid_arguments", m))?;
        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let (plugin_presets, plugin_overlays, plugin_sheets) =
            crate::load_plugin_progression_packs(&data_dir);
        let opts = xcpc_sync::ProgressionOptions {
            preset_override: None,
            workspace_key: Some(crate::progression_workspace_key(Some(&self.ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(crate::local_tz_offset_secs()),
            now_unix: Some(crate::current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver: None,
            ..Default::default()
        };
        let progression =
            xcpc_sync::compute_progression(&db, Some(&self.ws), &opts).map_err(sync_err)?;
        Ok(structured(json!({
            "ok": true,
            "count": progression.sheets.len(),
            "sheets": progression.sheets,
        })))
    }

    fn tool_get_problem_sheet(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &["sheet_id"], "get_problem_sheet")
            .map_err(|m| fail("invalid_arguments", m))?;
        let sheet_id = req_str(args, "sheet_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if sheet_id.is_empty() {
            return Err(fail("invalid_arguments", "sheet_id cannot be empty"));
        }
        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let (plugin_presets, plugin_overlays, plugin_sheets) =
            crate::load_plugin_progression_packs(&data_dir);
        let opts = xcpc_sync::ProgressionOptions {
            preset_override: None,
            workspace_key: Some(crate::progression_workspace_key(Some(&self.ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(crate::local_tz_offset_secs()),
            now_unix: Some(crate::current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver: None,
            ..Default::default()
        };
        let progression =
            xcpc_sync::compute_progression(&db, Some(&self.ws), &opts).map_err(sync_err)?;
        let Some(sheet) = progression.sheets.into_iter().find(|s| s.id == sheet_id) else {
            return Err(fail(
                "not_found",
                format!("problem sheet '{sheet_id}' not found"),
            ));
        };
        Ok(structured(json!({
            "ok": true,
            "sheet": sheet,
        })))
    }

    fn tool_upsert_problem_sheet(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["id", "name", "description", "attribution", "sections"],
            "upsert_problem_sheet",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let sheet: xcpc_domain::ProblemSheetDef =
            serde_json::from_value(Value::Object(args.clone()))
                .map_err(|e| fail("invalid_arguments", format!("invalid problem sheet: {e}")))?;
        xcpc_sync::save_workspace_sheet(&self.ws, &sheet).map_err(sync_err)?;

        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let (plugin_presets, plugin_overlays, plugin_sheets) =
            crate::load_plugin_progression_packs(&data_dir);
        let opts = xcpc_sync::ProgressionOptions {
            preset_override: None,
            workspace_key: Some(crate::progression_workspace_key(Some(&self.ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(crate::local_tz_offset_secs()),
            now_unix: Some(crate::current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver: None,
            ..Default::default()
        };
        let progression =
            xcpc_sync::compute_progression(&db, Some(&self.ws), &opts).map_err(sync_err)?;
        let derived = progression.sheets.into_iter().find(|s| s.id == sheet.id);
        Ok(structured(json!({
            "ok": true,
            "sheet_id": sheet.id,
            "sheet": derived,
        })))
    }

    fn tool_set_training_status(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["problem_id", "status", "platform", "source_id"],
            "set_training_status",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let problem_id = req_str(args, "problem_id").map_err(|m| fail("invalid_arguments", m))?;
        let status_raw = req_str(args, "status").map_err(|m| fail("invalid_arguments", m))?;
        let log_status = status_raw
            .parse::<TrainingLogStatus>()
            .map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let source_id = opt_str(args, "source_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        if let Some(board) = parse_board_problem_ref(&problem_id) {
            if platform.is_some() || source_id.is_some() {
                return Err(fail(
                    "invalid_arguments",
                    "`platform` / `source_id` do not apply to a `board:` problem",
                ));
            }
            let entry = TrainingLogEntry::for_problem(
                xcpc_sync::now_rfc3339_utc(),
                None,
                Some(board.clone()),
                log_status,
            );
            self.ws
                .append_training_log(&entry)
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let logs = self
                .ws
                .read_training_logs()
                .map_err(|e| fail(e.code(), e.to_string()))?;
            let status =
                resolve_manual_status(&logs, "", std::slice::from_ref(&board)).unwrap_or_default();
            return Ok(structured(json!({
                "ok": true,
                "problem_id": format!("board:{}", board.id),
                "recorded": log_status,
                "status": status,
                "at": entry.at,
            })));
        }

        let problem = self
            .ws
            .load_problem(&problem_id)
            .map_err(|e| fail(e.code(), e.to_string()))?;

        let source = match (platform, source_id) {
            (Some(p), Some(sid)) => {
                let existing_url = problem
                    .meta
                    .sources
                    .iter()
                    .find(|s| s.matches(&p, &sid))
                    .and_then(|s| s.url.clone());
                Some(ProblemSource {
                    platform: p,
                    id: sid,
                    url: existing_url,
                    difficulty: None,
                })
            }
            (None, None) => problem.meta.sources.first().cloned(),
            _ => {
                return Err(fail(
                    "invalid_arguments",
                    "specify both `platform` and `source_id`, or omit both",
                ));
            }
        };

        let entry = TrainingLogEntry::for_problem(
            xcpc_sync::now_rfc3339_utc(),
            Some(problem.id.clone()),
            source,
            log_status,
        );
        self.ws
            .append_training_log(&entry)
            .map_err(|e| fail(e.code(), e.to_string()))?;

        let synced = match mcp_data_dir() {
            Ok(data_dir) if xcpc_sync::SyncDb::db_path(&data_dir).is_file() => {
                xcpc_sync::SyncDb::open(&data_dir)
                    .map_err(sync_err)?
                    .get_problem_sync_status(&problem.meta.sources)
                    .map_err(sync_err)?
            }
            _ => SyncedProblemStatus::default(),
        };
        let derived = self
            .ws
            .derive_problem_training_status(&problem.id, &problem.meta.sources, synced)
            .map_err(|e| fail(e.code(), e.to_string()))?;

        Ok(structured(json!({
            "ok": true,
            "problem_id": problem.id,
            "recorded": log_status,
            "status": derived,
            "synced": {
                "ac": synced.ac,
                "attempted": synced.attempted,
            },
            "at": entry.at,
        })))
    }

    fn tool_ingest_problem(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "url",
                "platform",
                "problem_key",
                "id",
                "title",
                "tags",
                "difficulty",
                "initial_status",
            ],
            "ingest_problem",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let url = opt_str(args, "url").map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform").map_err(|m| fail("invalid_arguments", m))?;
        let problem_key = opt_str(args, "problem_key").map_err(|m| fail("invalid_arguments", m))?;
        let id = opt_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;
        let title = opt_str(args, "title").map_err(|m| fail("invalid_arguments", m))?;
        let tags = opt_str_vec_present(args, "tags").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty =
            opt_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let initial_status =
            match opt_str(args, "initial_status").map_err(|m| fail("invalid_arguments", m))? {
                None => None,
                Some(raw) => Some(
                    raw.parse::<TrainingLogStatus>()
                        .map_err(|m| fail("invalid_arguments", m))?,
                ),
            };

        let data_dir = mcp_data_dir()?;
        let req = xcpc_sync::IngestProblemRequest {
            url,
            platform,
            problem_key,
            id,
            title,
            tags,
            difficulty,
            initial_status,
        };
        let res = xcpc_sync::ingest_problem(&self.ws, &data_dir, None, &req).map_err(sync_err)?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_log_training_record(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "problem_id",
                "title",
                "url",
                "platform",
                "difficulty",
                "tags",
                "status",
                "at",
                "note",
            ],
            "log_training_record",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let problem_id = opt_str(args, "problem_id").map_err(|m| fail("invalid_arguments", m))?;
        let title = opt_str(args, "title").map_err(|m| fail("invalid_arguments", m))?;
        let url = opt_str(args, "url").map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform").map_err(|m| fail("invalid_arguments", m))?;
        let difficulty =
            opt_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let tags = opt_str_vec(args, "tags").map_err(|m| fail("invalid_arguments", m))?;
        let status = match opt_str(args, "status").map_err(|m| fail("invalid_arguments", m))? {
            None => TrainingLogStatus::Ac,
            Some(raw) => raw
                .parse::<TrainingLogStatus>()
                .map_err(|m| fail("invalid_arguments", m))?,
        };
        let at = opt_str(args, "at").map_err(|m| fail("invalid_arguments", m))?;
        let note = opt_str(args, "note").map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let req = xcpc_sync::ManualLogRequest {
            problem_id,
            title,
            url,
            platform,
            difficulty,
            tags,
            status,
            at,
            note,
            ..Default::default()
        };
        let res =
            xcpc_sync::log_training_record(&self.ws, &data_dir, None, &req).map_err(sync_err)?;
        let mut value = serde_json::to_value(&res).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_get_oj_platforms_metadata(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &[], "get_oj_platforms_metadata")
            .map_err(|m| fail("invalid_arguments", m))?;
        let data_dir = mcp_data_dir()?;
        let pm = xcpc_plugin::PluginManager::new(&data_dir);
        let plugins = pm
            .list_plugins()
            .map_err(|e| fail(e.code(), e.to_string()))?;
        let platforms: Vec<Value> = plugins
            .into_iter()
            .filter(|p| {
                p.manifest
                    .has_capability(xcpc_plugin::PluginCapability::OjSource)
            })
            .map(|p| {
                let meta = p.manifest.oj_metadata();
                json!({
                    "plugin_id": meta.plugin_id,
                    "name": meta.name,
                    "enabled": p.enabled,
                    "pending_trust": p.pending_trust,
                    "difficulty": meta.difficulty,
                    "rating": meta.rating,
                    "oj": meta.oj,
                })
            })
            .collect();
        Ok(structured(json!({
            "ok": true,
            "count": platforms.len(),
            "platforms": platforms,
        })))
    }

    fn tool_set_training_difficulty(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["keys", "difficulty"], "set_training_difficulty")
            .map_err(|m| fail("invalid_arguments", m))?;
        let keys = req_str_vec(args, "keys").map_err(|m| fail("invalid_arguments", m))?;
        if !args.contains_key("difficulty") {
            return Err(fail(
                "invalid_arguments",
                "`difficulty` is required (1..=5, or null to clear)",
            ));
        }
        let difficulty =
            opt_difficulty(args, "difficulty").map_err(|m| fail("invalid_arguments", m))?;
        self.ws
            .set_training_difficulty(&keys, difficulty)
            .map_err(|e| fail(e.code(), e.to_string()))?;
        Ok(structured(json!({
            "ok": true,
            "keys": keys,
            "difficulty": difficulty,
        })))
    }

    fn tool_get_practice_view(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(args, &[], "get_practice_view")
            .map_err(|m| fail("invalid_arguments", m))?;
        let data_dir = mcp_data_dir()?;
        let info_db_path = crate::info_mcp::resolve_info_db_path()?;
        let svc =
            xcpc_info::InfoService::open(&info_db_path).map_err(|e| fail("db", e.to_string()))?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let resolver = xcpc_sync::DifficultyResolver::from_data_dir(&data_dir);
        let view = xcpc_app::practice::practice_view_with_resolver(&svc, &self.ws, &db, &resolver)
            .map_err(|(code, msg)| fail(&code, msg))?;
        let mut value = serde_json::to_value(&view).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_bind_practice(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &["contest_id", "contest_url", "problems"],
            "bind_practice",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let contest_id = req_str(args, "contest_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if contest_id.is_empty() {
            return Err(fail("invalid_arguments", "contest_id cannot be empty"));
        }
        let contest_url = opt_str(args, "contest_url").map_err(|m| fail("invalid_arguments", m))?;
        let problem_entries: Vec<(String, String)> = match args.get("problems") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(arr)) => {
                let mut out = Vec::with_capacity(arr.len());
                for (idx, item) in arr.iter().enumerate() {
                    let Some(obj) = item.as_object() else {
                        return Err(fail(
                            "invalid_arguments",
                            format!("`problems[{idx}]` must be an object"),
                        ));
                    };
                    reject_unknown_keys(obj, &["label", "url"], "bind_practice.problems[]")
                        .map_err(|m| fail("invalid_arguments", m))?;
                    let label = req_str(obj, "label")
                        .map_err(|m| fail("invalid_arguments", m))?
                        .trim()
                        .to_owned();
                    if label.is_empty() {
                        return Err(fail(
                            "invalid_arguments",
                            format!("`problems[{idx}].label` cannot be empty"),
                        ));
                    }
                    let url = req_str(obj, "url").map_err(|m| fail("invalid_arguments", m))?;
                    out.push((label, url));
                }
                out
            }
            Some(_) => {
                return Err(fail(
                    "invalid_arguments",
                    "`problems` must be an array of { label, url } objects",
                ));
            }
        };

        if contest_url.is_none() && problem_entries.is_empty() {
            return Err(fail(
                "invalid_arguments",
                "specify at least one of `contest_url` or non-empty `problems`",
            ));
        }

        let data_dir = mcp_data_dir()?;
        let pm = xcpc_plugin::PluginManager::new(&data_dir);
        let mut contest_result: Option<xcpc_app::practice::BindContestResult> = None;
        let mut latest_bindings: Option<xcpc_domain::TrainingBindings> = None;

        if let Some(ref url) = contest_url {
            let info_db_path = crate::info_mcp::resolve_info_db_path()?;
            let svc = xcpc_info::InfoService::open(&info_db_path)
                .map_err(|e| fail("db", e.to_string()))?;
            let (bindings, report) = xcpc_app::practice::bind_contest_with_report(
                &svc,
                &self.ws,
                &pm,
                &data_dir,
                &contest_id,
                url,
            )
            .map_err(|(code, msg)| fail(&code, msg))?;
            latest_bindings = Some(bindings);
            contest_result = Some(report);
        }

        let problems_updated = problem_entries.len();
        for (label, url) in &problem_entries {
            let bindings =
                xcpc_app::practice::bind_problem(&self.ws, &pm, &data_dir, &contest_id, label, url)
                    .map_err(|(code, msg)| fail(&code, msg))?;
            latest_bindings = Some(bindings);
        }

        let binding = latest_bindings
            .as_ref()
            .and_then(|b| b.contests.get(&contest_id))
            .cloned();

        Ok(structured(json!({
            "ok": true,
            "contest_id": contest_id,
            "contest_result": contest_result,
            "problems_updated": problems_updated,
            "binding": binding,
        })))
    }

    fn tool_list_training_submissions(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<Value, ToolErr> {
        reject_unknown_keys(
            args,
            &[
                "by_problem",
                "unsolved_only",
                "platform",
                "verdict",
                "min_difficulty",
                "max_difficulty",
                "tag",
                "search",
                "limit",
                "offset",
            ],
            "list_training_submissions",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let by_problem = opt_bool(args, "by_problem")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let unsolved_only = opt_bool(args, "unsolved_only")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let platform = opt_str(args, "platform")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let verdict = opt_str(args, "verdict")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let min_difficulty =
            opt_difficulty(args, "min_difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let max_difficulty =
            opt_difficulty(args, "max_difficulty").map_err(|m| fail("invalid_arguments", m))?;
        let tag = opt_str(args, "tag")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let search = opt_str(args, "search")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let limit = crate::info_mcp::opt_usize(args, "limit")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(50)
            .clamp(1, 200);
        let offset =
            crate::info_mcp::opt_usize(args, "offset").map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let resolver = xcpc_sync::DifficultyResolver::from_data_dir(&data_dir);
        let query = xcpc_sync::SubmissionsQuery {
            by_problem,
            platform,
            problem_key: None,
            verdict,
            unsolved_only,
            min_difficulty,
            max_difficulty,
            tag,
            search,
            limit: Some(limit),
            offset,
        };
        let page =
            xcpc_sync::query_submissions_with_resolver(&db, Some(&self.ws), &query, &resolver)
                .map_err(sync_err)?;
        let mut value = serde_json::to_value(&page).expect("serializable");
        value["ok"] = json!(true);
        Ok(structured(value))
    }

    fn tool_list_upcoming_contests(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        reject_unknown_keys(
            args,
            &["platform", "include_finished"],
            "list_upcoming_contests",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let platform = opt_str(args, "platform")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let include_finished = opt_bool(args, "include_finished")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let query = xcpc_sync::ContestsQuery {
            platform,
            include_finished,
            now_unix: None,
        };
        let contests = xcpc_sync::query_contests(&db, &query).map_err(sync_err)?;
        Ok(structured(json!({
            "ok": true,
            "count": contests.len(),
            "contests": contests,
        })))
    }

    fn tool_add_problem_sheet_item(&mut self, args: &Map<String, Value>) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(
            args,
            &[
                "sheet_id",
                "section_id",
                "section_name",
                "section_skill_nodes",
                "items",
            ],
            "add_problem_sheet_item",
        )
        .map_err(|m| fail("invalid_arguments", m))?;

        let sheet_id = req_str(args, "sheet_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if sheet_id.is_empty() {
            return Err(fail("invalid_arguments", "sheet_id cannot be empty"));
        }
        let section_id = req_str(args, "section_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if section_id.is_empty() {
            return Err(fail("invalid_arguments", "section_id cannot be empty"));
        }
        let section_name: Option<xcpc_domain::LocalizedText> =
            match args.get("section_name") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value(v.clone()).map_err(|e| {
                    fail("invalid_arguments", format!("invalid `section_name`: {e}"))
                })?),
            };
        let section_skill_nodes =
            opt_str_vec(args, "section_skill_nodes").map_err(|m| fail("invalid_arguments", m))?;
        let new_items: Vec<xcpc_domain::ProblemSheetItemDef> = match args.get("items") {
            Some(Value::Array(arr)) if !arr.is_empty() => {
                serde_json::from_value(Value::Array(arr.clone()))
                    .map_err(|e| fail("invalid_arguments", format!("invalid `items`: {e}")))?
            }
            _ => {
                return Err(fail(
                    "invalid_arguments",
                    "`items` must be a non-empty array of problem sheet item objects",
                ));
            }
        };

        let mut sheet = xcpc_sync::read_workspace_sheet(&self.ws, &sheet_id)
            .map_err(sync_err)?
            .ok_or_else(|| {
                fail(
                    "not_found",
                    format!("workspace problem sheet '{sheet_id}' not found"),
                )
            })?;

        let sec = if let Some(existing) = sheet.sections.iter_mut().find(|s| s.id == section_id) {
            existing
        } else if let Some(name) = section_name {
            sheet.sections.push(xcpc_domain::ProblemSheetSectionDef {
                id: section_id.clone(),
                name,
                description: None,
                skill_nodes: section_skill_nodes,
                items: Vec::new(),
            });
            sheet.sections.last_mut().expect("section just pushed")
        } else {
            return Err(fail(
                "not_found",
                format!(
                    "section '{section_id}' not found in workspace sheet '{sheet_id}' (pass `section_name` to create it)"
                ),
            ));
        };

        let mut added = 0usize;
        let mut skipped = 0usize;
        for item in new_items {
            let duplicate = sec.items.iter().any(|existing| {
                let same_external = match (
                    existing.platform.as_deref(),
                    existing.problem_key.as_deref(),
                    item.platform.as_deref(),
                    item.problem_key.as_deref(),
                ) {
                    (Some(ep), Some(ek), Some(ip), Some(ik)) => {
                        ep.trim().eq_ignore_ascii_case(ip.trim())
                            && ek.trim().eq_ignore_ascii_case(ik.trim())
                    }
                    _ => false,
                };
                let same_local = match (existing.problem_id.as_deref(), item.problem_id.as_deref())
                {
                    (Some(el), Some(il)) => el.trim() == il.trim(),
                    _ => false,
                };
                same_external || same_local
            });
            if duplicate {
                skipped += 1;
            } else {
                sec.items.push(item);
                added += 1;
            }
        }

        xcpc_sync::save_workspace_sheet(&self.ws, &sheet).map_err(sync_err)?;

        let data_dir = mcp_data_dir()?;
        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let (plugin_presets, plugin_overlays, plugin_sheets) =
            crate::load_plugin_progression_packs(&data_dir);
        let opts = xcpc_sync::ProgressionOptions {
            preset_override: None,
            workspace_key: Some(crate::progression_workspace_key(Some(&self.ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(crate::local_tz_offset_secs()),
            now_unix: Some(crate::current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver: None,
            ..Default::default()
        };
        let progression =
            xcpc_sync::compute_progression(&db, Some(&self.ws), &opts).map_err(sync_err)?;
        let derived = progression.sheets.into_iter().find(|s| s.id == sheet.id);

        Ok(structured(json!({
            "ok": true,
            "sheet_id": sheet.id,
            "section_id": section_id,
            "added": added,
            "skipped": skipped,
            "sheet": derived,
        })))
    }

    fn tool_set_domain_skill_status(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<Value, ToolErr> {
        if self.ws.is_read_only() {
            return Err(fail("read_only", "the workspace is open read-only"));
        }
        reject_unknown_keys(args, &["domain_id", "status"], "set_domain_skill_status")
            .map_err(|m| fail("invalid_arguments", m))?;

        let domain_id = req_str(args, "domain_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if domain_id.is_empty() {
            return Err(fail("invalid_arguments", "domain_id cannot be empty"));
        }
        let status_raw = req_str(args, "status").map_err(|m| fail("invalid_arguments", m))?;
        let parsed_status = status_raw
            .trim()
            .parse::<xcpc_domain::SkillManualStatus>()
            .map_err(|m| fail("invalid_arguments", m))?;

        let data_dir = mcp_data_dir()?;
        let (plugin_presets, plugin_overlays, plugin_sheets) =
            crate::load_plugin_progression_packs(&data_dir);
        let ws_config = xcpc_sync::read_progression_config(&self.ws).map_err(sync_err)?;
        let resolved = xcpc_sync::resolve_progression_definitions(
            None,
            &plugin_presets,
            &plugin_overlays,
            &ws_config,
        )
        .map_err(sync_err)?;
        if !resolved.tree.domains.iter().any(|d| d.id == domain_id) {
            return Err(fail(
                "not_found",
                format!("unknown skill domain '{domain_id}' in active skill tree"),
            ));
        }

        let db = xcpc_sync::SyncDb::open(&data_dir).map_err(sync_err)?;
        let opts = xcpc_sync::ProgressionOptions {
            preset_override: None,
            workspace_key: Some(crate::progression_workspace_key(Some(&self.ws))),
            plugin_presets,
            plugin_overlays,
            plugin_sheets,
            tz_offset_secs: Some(crate::local_tz_offset_secs()),
            now_unix: Some(crate::current_unix_secs()),
            verified_snippets_override: None,
            difficulty_resolver: None,
            ..Default::default()
        };
        let current_nodes = if parsed_status == xcpc_domain::SkillManualStatus::Proficient {
            Some(
                xcpc_sync::compute_progression(&db, Some(&self.ws), &opts)
                    .map_err(sync_err)?
                    .nodes,
            )
        } else {
            None
        };
        let (_states, affected) = xcpc_sync::set_domain_skill_status(
            &self.ws,
            &resolved.tree,
            current_nodes.as_deref(),
            &domain_id,
            parsed_status,
        )
        .map_err(sync_err)?;
        let progression =
            xcpc_sync::compute_progression(&db, Some(&self.ws), &opts).map_err(sync_err)?;

        Ok(structured(json!({
            "ok": true,
            "domain_id": domain_id,
            "status": parsed_status.to_string(),
            "affected_nodes": affected,
            "tree_summary": progression.tree_summary,
        })))
    }
}

fn mcp_data_dir() -> Result<PathBuf, ToolErr> {
    xcpc_sync::default_data_dir().ok_or_else(|| {
        fail(
            "invalid_data_dir",
            "could not determine XCPC data directory; set XCPC_DATA_DIR",
        )
    })
}

fn sync_err(e: xcpc_sync::SyncError) -> ToolErr {
    match e {
        xcpc_sync::SyncError::Storage(se) => fail(se.code(), se.to_string()),
        xcpc_sync::SyncError::Plugin(pe) => fail(pe.code(), pe.to_string()),
        xcpc_sync::SyncError::PlatformNotFound(m) => fail(
            "platform_not_found",
            format!("platform not found or disabled: {m}"),
        ),
        xcpc_sync::SyncError::InvalidDataDir(m) => {
            fail("invalid_data_dir", format!("invalid data directory: {m}"))
        }
        xcpc_sync::SyncError::InvalidInput(m) => fail("invalid_arguments", m),
        xcpc_sync::SyncError::Io(err) => fail("io", err.to_string()),
        xcpc_sync::SyncError::Json(err) => fail("json", err.to_string()),
        xcpc_sync::SyncError::Sqlite(err) => fail("sqlite", err.to_string()),
        xcpc_sync::SyncError::ProgressionValidation(err) => {
            fail("invalid_progression", err.to_string())
        }
        xcpc_sync::SyncError::ConfigFile(issue) => fail("invalid_config", issue.to_string()),
    }
}

fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "compile_and_diagnose"
            | "render_page_png"
            | "export_pdf"
            | "list_templates"
            | "add_template"
            | "search_problems"
            | "manage_groups"
            | "batch_update_problems"
            | "batch_delete_problems"
            | "get_problem"
            | "get_contest"
            | "write_problem"
            | "duplicate_problem"
            | "compose_contest"
            | "set_override"
            | "set_template_options"
            | "freeze_contest"
            | "archive_contest"
            | "unarchive_contest"
            | "inspect_package"
            | "inspect_test_case"
            | "init_package"
            | "build_package"
            | "stress_package"
            | "audit_contest"
            | "run_external_solution"
            | "import_polygon"
            | "import_xcpc_package"
            | "export_oj_package"
            | "export_xcpc_package"
            | "get_training_dashboard"
            | "get_training_progression"
            | "set_skill_status"
            | "set_domain_skill_status"
            | "list_problem_sheets"
            | "get_problem_sheet"
            | "upsert_problem_sheet"
            | "add_problem_sheet_item"
            | "set_training_status"
            | "ingest_problem"
            | "log_training_record"
            | "get_oj_platforms_metadata"
            | "set_training_difficulty"
            | "get_practice_view"
            | "bind_practice"
            | "list_training_submissions"
            | "list_upcoming_contests"
            | "search_snippets"
            | "get_snippet"
            | "get_trd"
            | "bundle_code"
            | "verify_snippet"
            | "write_snippet"
            | "compose_trd"
            | "freeze_trd"
            | "info_list_sources"
            | "info_list_items"
            | "info_get_item"
            | "info_list_nav"
            | "info_list_boards"
            | "info_get_board_summary"
            | "info_list_vp_sessions"
            | "info_get_vp_detail"
            | "wiki_search"
            | "wiki_get_toc"
            | "wiki_get_section"
            | "list_notes"
            | "read_note"
            | "write_note"
            | "wiki_resolve_skill"
    )
}

fn is_supported_source_path(raw: &str) -> bool {
    if raw.ends_with('/') || raw.ends_with('\\') {
        return false;
    }
    Path::new(raw)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("cpp")
                || ext.eq_ignore_ascii_case("cc")
                || ext.eq_ignore_ascii_case("cxx")
                || ext.eq_ignore_ascii_case("c")
        })
}

fn parse_option_value(v: &Value) -> Result<TemplateOptionValue, String> {
    match v {
        Value::Bool(b) => Ok(TemplateOptionValue::Bool(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(TemplateOptionValue::Int(i))
            } else if let Some(f) = n.as_f64() {
                Ok(TemplateOptionValue::Float(f))
            } else {
                Err("invalid numeric template option value".into())
            }
        }
        Value::String(s) => Ok(TemplateOptionValue::String(s.clone())),
        Value::Array(arr) => {
            let mut lines = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item.as_str().ok_or_else(|| {
                    "array template option values must contain strings".to_owned()
                })?;
                lines.push(s.to_owned());
            }
            Ok(TemplateOptionValue::Lines(lines))
        }
        _ => Err(
            "template option value must be a boolean, number, string, array of strings, or null"
                .into(),
        ),
    }
}

fn parse_namespaced_options_patch(
    outer: &Map<String, Value>,
) -> Result<BTreeMap<String, TemplateOptionsPatch>, String> {
    let mut out = BTreeMap::new();
    for (tpl, val) in outer {
        let Some(inner) = val.as_object() else {
            return Err(format!("`options[{tpl:?}]` must be an object"));
        };
        let mut fields = TemplateOptionsPatch::new();
        for (key, fv) in inner {
            if fv.is_null() {
                fields.insert(key.clone(), Patch::Clear);
            } else {
                fields.insert(key.clone(), Patch::Set(parse_option_value(fv)?));
            }
        }
        out.insert(tpl.clone(), fields);
    }
    Ok(out)
}

/// A result carrying `value` both as structured content and as text.
pub(crate) fn structured(value: Value) -> Value {
    let failed = value.get("ok") == Some(&json!(false));
    json!({
        "content": [{ "type": "text", "text": serde_json::to_string_pretty(&value).expect("serializable") }],
        "structuredContent": value,
        "isError": failed,
    })
}

pub(crate) fn reject_unknown_keys(
    obj: &Map<String, Value>,
    allowed: &[&str],
    context: &str,
) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown field {key:?} in {context}"));
        }
    }
    Ok(())
}

pub(crate) fn req_str(obj: &Map<String, Value>, key: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("`{key}` is required and must be a string"))
}

pub(crate) fn opt_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

pub(crate) fn opt_bool(obj: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("`{key}` must be a boolean")),
    }
}

fn opt_u32(obj: &Map<String, Value>, key: &str) -> Result<Option<u32>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_u64()
                .ok_or_else(|| format!("`{key}` must be a non-negative integer"))?;
            u32::try_from(n)
                .map(Some)
                .map_err(|_| format!("`{key}` is out of range"))
        }
    }
}

fn opt_i64(obj: &Map<String, Value>, key: &str) -> Result<Option<i64>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be an integer")),
    }
}

fn opt_i32(obj: &Map<String, Value>, key: &str) -> Result<Option<i32>, String> {
    match opt_i64(obj, key)? {
        None => Ok(None),
        Some(n) => i32::try_from(n)
            .map(Some)
            .map_err(|_| format!("`{key}` is out of range")),
    }
}

fn opt_str_vec_present(obj: &Map<String, Value>, key: &str) -> Result<Option<Vec<String>>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("`{key}` must be an array of strings"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(format!("`{key}` must be an array of strings")),
    }
}

fn opt_difficulty(obj: &Map<String, Value>, key: &str) -> Result<Option<Difficulty>, String> {
    match opt_u32(obj, key)? {
        None => Ok(None),
        Some(n) => Difficulty::from_level(i64::from(n))
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be 1..=5")),
    }
}

fn patch_difficulty(obj: &Map<String, Value>, key: &str) -> Result<Patch<Difficulty>, String> {
    match obj.get(key) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(_) => opt_difficulty(obj, key).map(|d| d.map_or(Patch::Keep, Patch::Set)),
    }
}

fn opt_bool_alias(
    obj: &Map<String, Value>,
    primary: &str,
    alias: &str,
) -> Result<Option<bool>, String> {
    let p = obj.get(primary);
    let a = obj.get(alias);
    if p.is_some() && a.is_some() {
        return Err(format!("specify only one of `{primary}` or `{alias}`"));
    }
    match p.or(a) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("`{primary}` must be a boolean")),
    }
}

fn patch_str(obj: &Map<String, Value>, key: &str) -> Result<Patch<String>, String> {
    match obj.get(key) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(Value::String(s)) => Ok(Patch::Set(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string or null")),
    }
}

fn patch_bool(obj: &Map<String, Value>, key: &str) -> Result<Patch<bool>, String> {
    match obj.get(key) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(Value::Bool(b)) => Ok(Patch::Set(*b)),
        Some(_) => Err(format!("`{key}` must be a boolean or null")),
    }
}

fn patch_bool_alias(
    obj: &Map<String, Value>,
    primary: &str,
    alias: &str,
) -> Result<Patch<bool>, String> {
    let p = obj.get(primary);
    let a = obj.get(alias);
    if p.is_some() && a.is_some() {
        return Err(format!("specify only one of `{primary}` or `{alias}`"));
    }
    match p.or(a) {
        None => Ok(Patch::Keep),
        Some(Value::Null) => Ok(Patch::Clear),
        Some(Value::Bool(b)) => Ok(Patch::Set(*b)),
        Some(_) => Err(format!("`{primary}` must be a boolean or null")),
    }
}

pub(crate) fn opt_str_vec(obj: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("`{key}` must be an array of strings"))
            })
            .collect(),
        Some(_) => Err(format!("`{key}` must be an array of strings")),
    }
}

fn req_str_vec(obj: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    let arr = obj
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("`{key}` is required and must be an array of strings"))?;
    arr.iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("`{key}` must be an array of strings"))
        })
        .collect()
}

enum McpTarget {
    Publish(Target),
    Trd(String),
}

struct What {
    target: McpTarget,
    kind: Kind,
    language: Option<Language>,
}

impl What {
    fn parse(args: &Map<String, Value>) -> Result<Self, String> {
        let id = req_str(args, "id")?;
        let target = match args.get("target").and_then(Value::as_str) {
            Some("problem") => McpTarget::Publish(Target::Problem(id)),
            Some("contest") => McpTarget::Publish(Target::Contest(id)),
            Some("trd") => McpTarget::Trd(id),
            _ => return Err("`target` must be \"problem\", \"contest\", or \"trd\"".into()),
        };
        let kind = match opt_str(args, "book")?.as_deref() {
            None | Some("statements") => Kind::Statements,
            Some("editorial") => Kind::Editorial,
            Some(other) => return Err(format!("unknown book {other:?}")),
        };
        let language = match opt_str(args, "language")?.as_deref() {
            None => None,
            Some(l) => Some(Language::parse(l).ok_or_else(|| format!("unknown language {l:?}"))?),
        };
        Ok(Self {
            target,
            kind,
            language,
        })
    }
}

fn tools() -> Value {
    let what = json!({
        "target": { "type": "string", "enum": ["problem", "contest", "trd"], "description": "What to typeset (`problem`, `contest`, or `trd`)." },
        "id": { "type": "string", "description": "The problem's, contest's, or TRD's ID: its directory name under problems/, contests/, or trds/." },
        "book": { "type": "string", "enum": ["statements", "editorial"], "description": "The statements (default) or the A4 editorial book (ignored for `trd`)." },
        "language": { "type": "string", "enum": ["chinese", "english"], "description": "For a single problem: the language to set it in. A contest or TRD has its own." },
    });
    let with = |extra: Value| {
        let mut props = what.clone();
        props
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({ "type": "object", "properties": props, "required": ["target", "id"], "additionalProperties": false })
    };
    let base = json!([
        {
            "name": "compile_and_diagnose",
            "title": "Compile and diagnose",
            "description": "Typeset a problem or contest and report compile errors, preflight lint findings \
                (missing problem/image errors; sample, I/O section, editorial, and overflow warnings) with \
                workspace file locations, total page count, and pages per problem. Writes nothing.",
            "inputSchema": with(json!({})),
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "render_page_png",
            "title": "Render a page",
            "description": "Typeset a problem or contest and return one page as a PNG image, to check how it looks. Writes nothing.",
            "inputSchema": with(json!({
                "page": { "type": "integer", "minimum": 1, "description": "The page, 1-based (default 1). A contest's cover is page 1." },
                "scale": { "type": "number", "minimum": 0.5, "maximum": 4, "description": "Pixels per point (default 1.5)." },
            })),
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "export_pdf",
            "title": "Export PDF",
            "description": "Typeset a problem (single statement), a contest (the whole book with its cover) or either's editorial \
                book, and write the PDF into the workspace. Nothing is written when there are compile or lint errors.",
            "inputSchema": with(json!({
                "output": { "type": "string", "description": "Where to write it, relative to the workspace (default build/<title>.pdf, build/<contest>-试题册.pdf, or build/<title>-题解.pdf)." },
            })),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "list_templates",
            "title": "List templates and schemas",
            "description": "List all workspace Typst templates (`templates/*.typ`) together with their declarative `#let schema` fields, groups, defaults, current workspace defaults, and installable preset seeds.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "add_template",
            "title": "Install preset template",
            "description": "Install a bundled preset seed (`olymp-classic`, `cnoi-classic`, or `minimal`) as an editable template file under `templates/<name>.typ`. Refuses to overwrite an existing file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset": { "type": "string", "description": "Preset seed ID (`olymp-classic`, `cnoi-classic`, or `minimal`)." },
                    "name": { "type": "string", "description": "Optional target template slug under `templates/<name>.typ` (defaults to `preset`)." },
                },
                "required": ["preset"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "search_problems",
            "title": "Search problems",
            "description": "Search the workspace problem library by optional text, tags, difficulty range (1-5), source platform, or persistent group. \
                Returns metadata summaries only (ID, title, group, difficulty, tags, sources, editorial/solution presence; no statement body).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Free-text query matched against ID, title, author, tags, sources, statements, and editorial." },
                    "text": { "type": "string", "description": "Alias for `query`." },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Required tags (a problem must have all listed tags)." },
                    "difficulty_min": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Minimum difficulty 1-5 (inclusive)." },
                    "difficulty_max": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Maximum difficulty 1-5 (inclusive)." },
                    "platform": { "type": "string", "description": "Filter by external source platform (e.g. codeforces, atcoder, luogu)." },
                    "group": { "type": "string", "description": "Filter by exact persistent group name (mutually exclusive with `ungrouped: true`)." },
                    "ungrouped": { "type": "boolean", "description": "When true, only return problems without a group (mutually exclusive with `group`)." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "manage_groups",
            "title": "Manage persistent problem groups",
            "description": "List, create, rename, delete, or reorder persistent problem groups stored in `workspace.toml` and `problem.toml`. \
                Only `action=\"list\"` is allowed under `--read-only`; deleting a group moves member problems to ungrouped without deleting problems.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "create", "rename", "delete", "reorder"], "description": "Group operation to perform." },
                    "name": { "type": "string", "description": "Group name (required for create, rename, delete)." },
                    "new_name": { "type": "string", "description": "New group name (required for rename)." },
                    "order": { "type": "array", "items": { "type": "string" }, "description": "Complete ordered list of declared group names (required for reorder)." },
                },
                "required": ["action"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "batch_update_problems",
            "title": "Batch update problem metadata",
            "description": "Atomically update `group`, `tags` (`tags_add`/`tags_remove`), and/or `difficulty` (1-5) across multiple problems in a single call. \
                Pass `null` for `group` or `difficulty` to clear the field; omit to keep unchanged. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs to update." },
                    "group": { "type": ["string", "null"], "description": "Set persistent group name, or null to clear." },
                    "tags_add": { "type": "array", "items": { "type": "string" }, "description": "Tags to append if absent." },
                    "tags_remove": { "type": "array", "items": { "type": "string" }, "description": "Tags to remove (case-insensitive)." },
                    "difficulty": { "type": ["integer", "null"], "minimum": 1, "maximum": 5, "description": "Set difficulty 1 (very easy) to 5 (very hard), or null to clear." },
                },
                "required": ["ids"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "batch_delete_problems",
            "title": "Batch delete problems",
            "description": "Delete multiple problems from `problems/<id>/`. Problems referenced by any unfrozen contest are skipped with \
                `code=\"problem_referenced\"` and `referencing_contests`. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs to delete." },
                },
                "required": ["ids"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false },
        },
        {
            "name": "get_problem",
            "title": "Get problem",
            "description": "Read a problem's parsed metadata, full text and SHA-256 content hashes of statement*.md and editorial.md, \
                samples, and solutions/ filenames.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (directory name under problems/)." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "get_contest",
            "title": "Get contest",
            "description": "List all contests when `id` is omitted, or return one contest's metadata, frozen state, \
                problem list (label, ID, effective title, overrides, compiled page start/count), and difficulty/tag statistics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID (directory name under contests/). Omit to list all contests." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "write_problem",
            "title": "Write problem files",
            "description": "Atomically create or update whitelisted files inside problems/<id>/ (problem.toml, statement*.md, \
                editorial.md, samples/*, solutions/*, generators/*, tests/*, checker.{cpp,17.cpp,20.cpp,23.cpp}, \
                validator.{cpp,17.cpp,20.cpp,23.cpp}, interactor.{cpp,17.cpp,20.cpp,23.cpp}, \
                grader/grader.{cpp,17.cpp,20.cpp,23.cpp}, grader/sample_grader.{cpp,17.cpp,20.cpp,23.cpp}, grader/<name>.{h,hpp}). \
                Call this FIRST to create a new problem (`problem.toml`, `statement.md`, `samples/01.in`, `samples/01.ans`) \
                before calling `init_package`. Statement rules: do NOT write an H1 `# Title` (rendered automatically from `problem.toml`), \
                use H2 `##` headings (`## 输入格式`/`## Input`, `## 输出格式`/`## Output`, `## 提示`/`## Note`), and put sample I/O in \
                `samples/01.in` & `samples/01.ans` (NOT code blocks in `statement.md`). Replaces each listed file in full — read \
                `problem.toml` first if updating after `init_package` so `[[test]]` / `[solutions.*]` are preserved. Validates \
                `problem.toml` syntax, optionally checks `expected_hash`, and returns lightweight static lint `warnings` when \
                writing statement/metadata/sample files. See MCP resource `xcpc://guides/statement-format` for details.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "files": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Map of problem-relative file paths to full UTF-8 contents.",
                    },
                    "expected_hash": { "type": "string", "description": "Optional expected SHA-256 hex digest of the primary target file on disk (empty string if missing)." },
                },
                "required": ["id", "files"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "duplicate_problem",
            "title": "Duplicate problem",
            "description": "Recursively copy an existing problem directory (`problems/<source_id>/`) into a new problem slug (`problems/<new_id>/`), optionally updating its title while preserving `problem.toml` comments and unknown fields.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source_id": { "type": "string", "description": "Existing source problem ID." },
                    "new_id": { "type": "string", "description": "New problem ID (lowercase slug under problems/)." },
                    "title": { "type": "string", "description": "Optional new problem title (defaults to source title)." },
                },
                "required": ["source_id", "new_id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "compose_contest",
            "title": "Compose contest",
            "description": "Create or update a contest's ordered problem list (max 26, labelled A..Z) and optional metadata. \
                Preserves existing overrides on kept problems and removes dropped problems. Refuses frozen contests.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID (slug under contests/). Created if absent." },
                    "problems": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Ordered problem IDs (max 26).",
                    },
                    "name": { "type": "string", "description": "Contest display name." },
                    "location": { "type": ["string", "null"], "description": "Contest location (null to clear)." },
                    "date": { "type": ["string", "null"], "description": "Contest date (null to clear)." },
                    "author": { "type": ["string", "null"], "description": "Cover author line (null to clear)." },
                    "language": { "type": "string", "enum": ["chinese", "english"], "description": "Contest language." },
                    "template": { "type": ["string", "null"], "description": "Template ID (e.g. olymp-classic, cnoi-classic, or custom; null to inherit workspace default)." },
                    "show-metadata": { "type": "boolean", "description": "Show limits table by default." },
                    "cover": { "type": ["boolean", "null"], "description": "Show cover page (null for default: >= 2 problems)." },
                    "blank-pages": { "type": "boolean", "description": "Start every problem on an odd page." },
                },
                "required": ["id", "problems"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_override",
            "title": "Set contest problem override",
            "description": "Set or clear metadata overrides (title, limits, show-metadata) for one problem in a contest. \
                Pass null for a field to delete its override; matching the library's original value also clears the override.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contest": { "type": "string", "description": "Contest ID." },
                    "label": { "type": "string", "description": "Problem label in the contest (e.g. A, B, C)." },
                    "fields": {
                        "type": "object",
                        "description": "Override fields to update; null removes the override.",
                        "properties": {
                            "title": { "type": ["string", "null"], "description": "Override title, or null to clear." },
                            "show-metadata": { "type": ["boolean", "null"], "description": "Override limits-table visibility, or null to clear." },
                            "limits": {
                                "type": ["object", "null"],
                                "description": "Override limit fields, or null to clear all limit overrides.",
                                "properties": {
                                    "time": { "type": ["string", "null"] },
                                    "memory": { "type": ["string", "null"] },
                                    "input": { "type": ["string", "null"] },
                                    "output": { "type": ["string", "null"] },
                                },
                                "additionalProperties": false,
                            },
                            "options": {
                                "type": ["object", "null"],
                                "description": "Problem-scoped template option overrides, namespaced by template ID ({ \"<template>\": { \"<key>\": value | null } }).",
                            },
                        },
                        "additionalProperties": false,
                    },
                },
                "required": ["contest", "label", "fields"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_template_options",
            "title": "Set template and template options",
            "description": "Update template selection and namespaced template schema options at workspace, contest, or problem scope. Use namespace \"local\" when a contest has its own `contests/<id>/template.typ`. Pass null for an option key to clear it and inherit from the parent scope.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "enum": ["workspace", "contest", "problem"], "description": "Target scope to update." },
                    "id": { "type": "string", "description": "Contest ID or problem ID (required when scope is \"contest\" or \"problem\")." },
                    "template": { "type": ["string", "null"], "description": "Statement template ID to select (workspace or contest scope; null clears to default)." },
                    "editorial_template": { "type": ["string", "null"], "description": "Optional editorial-specific template ID (workspace or contest scope; null clears to inherit statement template)." },
                    "options": {
                        "type": ["object", "null"],
                        "description": "Namespaced option patch: { \"<template-id>\": { \"<key>\": value | null } }.",
                    },
                },
                "required": ["scope"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "freeze_contest",
            "title": "Freeze contest",
            "description": "Validate, compile, export snapshot PDFs, and freeze a contest into a read-only archive. \
                Refuses to freeze if any compile or lint error exists; warnings do not block freezing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID to freeze." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "archive_contest",
            "title": "Archive contest",
            "description": "Mark a contest as archived (read-only until unarchived; orthogonal to frozen status). Idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID to archive." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "unarchive_contest",
            "title": "Unarchive contest",
            "description": "Remove the archived flag from a contest, restoring its previous editable or frozen state. Idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID to unarchive." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
    ]);
    let mut all = base.as_array().cloned().unwrap_or_default();
    if let Some(pkg) = package_tools().as_array() {
        all.extend(pkg.iter().cloned());
    }
    if let Some(tr) = training_tools().as_array() {
        all.extend(tr.iter().cloned());
    }
    if let Some(trd) = crate::trd_mcp::trd_tools().as_array() {
        all.extend(trd.iter().cloned());
    }
    if let Some(info) = crate::info_mcp::info_tools().as_array() {
        all.extend(info.iter().cloned());
    }
    if let Some(notes) = crate::notes_mcp::notes_tools().as_array() {
        all.extend(notes.iter().cloned());
    }
    Value::Array(all)
}

fn training_tools() -> Value {
    json!([
        {
            "name": "get_training_dashboard",
            "title": "Get training dashboard",
            "description": "Read-only personal training analytics aggregated from synced OJ cache (`oj_sync.db`) and the workspace: \
                per-platform ratings, KPIs (today/week/month/window/total AC & submissions, streak), heatmap, \
                rating trajectories, the distribution of solved problems by the user's own 1-5 difficulty, tag distribution, \
                unsolved attempted problems, and workspace backlog (`todo`/`attempted`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "window": { "type": "string", "enum": ["30d", "90d", "year", "all"], "description": "Global time window (default \"all\")." },
                    "heatmap_year": { "type": "integer", "description": "Calendar year for the daily heatmap (default current year)." },
                    "tag_min_difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional minimum difficulty (1-5) for the tag distribution." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "get_training_progression",
            "title": "Get training progression",
            "description": "Read-only full-history algorithm skill tree (0-100 proficiency), active problem sheets, concrete \
                recommended problems, and milestone achievements derived from `oj_sync.db`, `training/logs.jsonl`, \
                workspace editorials, and verified snippets.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset": { "type": "string", "description": "Optional skill tree preset ID (e.g. \"builtin:xcpc-default\" or \"plugin:<id>/<tree>\")." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "set_skill_status",
            "title": "Set skill node status",
            "description": "Atomically set or clear a manual status override (`auto`, `learning`, or `proficient`) for a skill tree node \
                in `training/skill-states.toml` (never modifies `problem.toml`) and return the updated node state. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "Skill node ID in the active skill tree (e.g. \"dsu\", \"bbst\", \"dp-mono\")." },
                    "status": { "type": "string", "enum": ["auto", "learning", "proficient"], "description": "Manual status override (`auto` clears the override)." },
                },
                "required": ["node_id", "status"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "list_problem_sheets",
            "title": "List problem sheets",
            "description": "Read-only list of all active problem sheets (built-in, enabled training-pack plugins, and workspace `training/sheets/*.toml`) \
                with section/item completion progress and attribution metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "get_problem_sheet",
            "title": "Get problem sheet",
            "description": "Read-only full detail for one active problem sheet by `sheet_id`, including all sections, problem AC statuses \
                (derived from `oj_sync.db`, workspace library, and `training/logs.jsonl`), and attribution/license metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sheet_id": { "type": "string", "description": "Active problem sheet ID (e.g. \"builtin:sfoi-luogu\")." },
                },
                "required": ["sheet_id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "upsert_problem_sheet",
            "title": "Upsert workspace problem sheet",
            "description": "Atomically create or replace a validated workspace problem sheet in `training/sheets/<id>.toml` \
                (never modifies `problem.toml`) and return its derived state. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Sheet ID matching `^[a-z0-9][a-z0-9:_-]{0,63}$`." },
                    "name": { "description": "Localized display name (plain string or `{ zh, en }` object)." },
                    "description": { "description": "Optional localized description." },
                    "attribution": { "type": "object", "description": "Optional attribution/license metadata." },
                    "sections": { "type": "array", "description": "Ordered list of sheet sections (`id`, `name`, `skill_nodes`, `items`)." },
                },
                "required": ["id", "name"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_training_status",
            "title": "Set training status",
            "description": "Append a personal training status change (`todo`, `attempted`, `ac`, or `clear`) to `training/logs.jsonl` \
                and return the updated derived status (never writes training status into `problem.toml`). Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "problem_id": { "type": "string", "description": "Workspace problem ID (slug under problems/), or `board:<board_contest_id>/<label>` for a VP problem." },
                    "status": { "type": "string", "enum": ["todo", "attempted", "ac", "clear"], "description": "Training status to record." },
                    "platform": { "type": "string", "description": "Optional external OJ platform (must be paired with `source_id`; defaults to problem's first `[[source]]`)." },
                    "source_id": { "type": "string", "description": "Optional external problem key/ID (must be paired with `platform`)." },
                },
                "required": ["problem_id", "status"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "ingest_problem",
            "title": "Ingest external OJ problem",
            "description": "Ingest an external OJ problem (by URL or `(platform, problem_key)`) into the workspace problem library, \
                automatically deduplicating by `[[source]]`, enriching title/tags from `oj_sync.db` (the native rating only goes to `[[source]].difficulty`), and optionally recording \
                an initial training status in `training/logs.jsonl`. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "External OJ problem URL (e.g. Codeforces or AtCoder)." },
                    "platform": { "type": "string", "description": "External OJ platform ID (e.g. codeforces, atcoder)." },
                    "problem_key": { "type": "string", "description": "External OJ problem key (e.g. 1999A, abc350_d)." },
                    "id": { "type": "string", "description": "Optional explicit problem slug under `problems/<id>/`." },
                    "title": { "type": "string", "description": "Optional explicit problem title override." },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Optional explicit tags list." },
                    "difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional difficulty 1-5 for `problem.toml`, only when the user gave one." },
                    "initial_status": { "type": "string", "enum": ["todo", "attempted", "ac", "clear"], "description": "Optional initial training status to append to `training/logs.jsonl`." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "log_training_record",
            "title": "Log manual training record",
            "description": "Append a manual training record (workspace problem check-in or standalone external/offline problem) \
                to `training/logs.jsonl`, optionally enriching from offline URL parsing / `oj_sync.db`. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "problem_id": { "type": "string", "description": "Optional existing workspace problem ID (slug under problems/), or `board:<board_contest_id>/<label>` for a VP problem." },
                    "title": { "type": "string", "description": "Problem title (required for standalone logs unless resolved from URL or problem_id)." },
                    "url": { "type": "string", "description": "Optional external problem URL (offline-resolved via enabled plugins when recognized)." },
                    "platform": { "type": "string", "description": "Optional platform label (e.g. codeforces, luogu, local)." },
                    "difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional difficulty 1-5, only when the user gave one." },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Optional tags list." },
                    "status": { "type": "string", "enum": ["todo", "attempted", "ac", "clear"], "description": "Training status to record (default \"ac\")." },
                    "at": { "type": "string", "description": "Optional RFC 3339 timestamp (defaults to current UTC time)." },
                    "note": { "type": "string", "description": "Optional short note for this training entry." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "get_oj_platforms_metadata",
            "title": "Get OJ platforms metadata",
            "description": "Read-only list of discovered `oj_source` plugins with their declared native `[difficulty]`, \
                effective `[rating]` and `[oj]` metadata. Native difficulty is a reference only; the app groups and \
                aggregates by the user's own 1-5 difficulty.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "set_training_difficulty",
            "title": "Set training difficulty",
            "description": "Sets (or clears with `null`) the user's own difficulty rating, 1 (very easy) to 5 (very hard), \
                for training problems in the workspace `training/difficulty.toml`. Keys are training keys such as \
                `codeforces:1999a`, `atcoder:abc350_g` or `board:<contest>/<label>`. Only set what the user asked for. \
                Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "keys": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Training keys (`<platform>:<problem_key>`)." },
                    "difficulty": { "type": ["integer", "null"], "minimum": 1, "maximum": 5, "description": "1 very easy, 2 easy, 3 medium, 4 hard, 5 very hard; null clears." },
                },
                "required": ["keys", "difficulty"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_domain_skill_status",
            "title": "Set skill domain status",
            "description": "Batch-update manual status overrides (`auto`, `learning`, or `proficient`) for all nodes in a skill domain \
                in `training/skill-states.toml` (never modifies `problem.toml`) and return affected node IDs and updated tree summary. \
                Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "domain_id": { "type": "string", "description": "Skill domain ID in the active skill tree (e.g. \"intro\", \"basic\", \"ds\", \"graph\")." },
                    "status": { "type": "string", "enum": ["auto", "learning", "proficient"], "description": "Manual status override (`auto` clears domain overrides)." },
                },
                "required": ["domain_id", "status"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "add_problem_sheet_item",
            "title": "Append items to workspace problem sheet",
            "description": "Incrementally append one or more problem items to a section of an existing workspace problem sheet \
                (`training/sheets/<id>.toml`) without overwriting existing items; skips exact duplicates in the same section. \
                Pass `section_name` to create the section if it does not yet exist. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sheet_id": { "type": "string", "description": "Existing workspace problem sheet ID." },
                    "section_id": { "type": "string", "description": "Target section ID inside the sheet." },
                    "section_name": { "description": "Optional localized name (string or `{ zh, en }`) to create the section if `section_id` does not yet exist." },
                    "section_skill_nodes": { "type": "array", "items": { "type": "string" }, "description": "Optional skill node IDs when creating a new section." },
                    "items": {
                        "type": "array",
                        "minItems": 1,
                        "description": "Non-empty list of problem items to append (each must specify `platform`+`problem_key` or `problem_id`, plus optional `title`, `url`, `required`, `note`).",
                        "items": { "type": "object" },
                    },
                },
                "required": ["sheet_id", "section_id", "items"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "get_practice_view",
            "title": "Get practice queue view",
            "description": "Read-only aggregated view of the user's training practice queue: active and past VP contest upsolve groups, \
                contest groups, open loose problems (`todo`/`attempted`), solved loose problems (`ac`), \
                derived contest groupings, and custom practice groups.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "bind_practice",
            "title": "Bind VP contest or problems to OJ URLs",
            "description": "Bind (or unbind with empty URL) a board VP contest and/or individual problem labels to external OJ URLs \
                in `training/bindings.json`, enabling automatic upsolve verification from synced OJ submissions. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contest_id": { "type": "string", "description": "Board contest ID (`<source_id>::<contest_key>`)." },
                    "contest_url": { "type": "string", "description": "Optional OJ contest URL to bind all labels (empty string `\"\"` unbinds the contest)." },
                    "problems": {
                        "type": "array",
                        "description": "Optional list of individual `{ label, url }` problem bindings (empty `url` unbinds that label).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "label": { "type": "string", "description": "Board problem label (e.g. \"A\", \"B\")." },
                                "url": { "type": "string", "description": "External OJ problem URL (empty string `\"\"` unbinds)." },
                            },
                            "required": ["label", "url"],
                            "additionalProperties": false,
                        },
                    },
                },
                "required": ["contest_id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "list_training_submissions",
            "title": "List synced OJ training submissions",
            "description": "Read-only query over synced OJ submissions in `oj_sync.db` (enriched with workspace self-rated 1-5 difficulty), \
                with optional per-problem deduplication, unsolved-only filter, platform/verdict/tag/search/difficulty filters, and pagination.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "by_problem": { "type": "boolean", "description": "When true, deduplicate by problem (latest attempt, attempt count, solved status)." },
                    "unsolved_only": { "type": "boolean", "description": "When true, return only problems not yet solved." },
                    "platform": { "type": "string", "description": "Optional OJ platform ID filter (e.g. \"codeforces\", \"atcoder\")." },
                    "verdict": { "type": "string", "description": "Optional normalized verdict filter (e.g. \"AC\", \"WA\", \"TLE\")." },
                    "min_difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional minimum self-rated difficulty (1-5, inclusive)." },
                    "max_difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional maximum self-rated difficulty (1-5, inclusive)." },
                    "tag": { "type": "string", "description": "Optional problem tag filter (case-insensitive)." },
                    "search": { "type": "string", "description": "Optional free-text search across problem key, title, and contest ID." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Maximum number of rows to return (default 50, max 200)." },
                    "offset": { "type": "integer", "minimum": 0, "description": "Number of rows to skip for pagination (default 0)." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "list_upcoming_contests",
            "title": "List upcoming OJ contests",
            "description": "Read-only list of aggregated upcoming/running (and optionally finished) contests cached from synced OJ platforms in `oj_sync.db`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "platform": { "type": "string", "description": "Optional OJ platform ID filter (e.g. \"codeforces\", \"atcoder\")." },
                    "include_finished": { "type": "boolean", "description": "When true, include already finished contests (default false)." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
    ])
}

fn package_tools() -> Value {
    json!([
        {
            "name": "inspect_package",
            "title": "Inspect problem package",
            "description": "Read-only overview of a problem's local package: file inventory (including interactor.cpp, \
                `grader`, `sample_grader`, and `grader_headers`), interactive/multi-run flags (`interactive`, `runs`), \
                OI `subtasks` summary & `total_score`, per-solution expectations (`score`, `subtasks`), statically expanded tests, \
                package content hash, static freshness status (not_a_package / verified_fresh / stale / unverified / failed), \
                dirty-input issues, latest build report, per-gate status, and dynamic next_steps. Never compiles or executes code.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "inspect_test_case",
            "title": "Inspect test case preview",
            "description": "Safely inspect one expanded test case's generator command, file size, line count, and bounded head/tail preview \
                without overflowing context. Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "test": { "type": ["string", "integer"], "description": "Test selector: 1-based test index or test name (e.g. \"sample-01\" or 1)." },
                    "head_lines": { "type": "integer", "minimum": 1, "description": "Maximum leading lines to include (default 20)." },
                    "tail_lines": { "type": "integer", "minimum": 1, "description": "Maximum trailing lines to include (default 20)." },
                },
                "required": ["id", "test"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "init_package",
            "title": "Initialize problem package scaffold",
            "description": "Scaffold a problem package inside an EXISTING problem directory problems/<id>/ (validator.cpp, \
                generators/gen_random.cpp, solutions/std.cpp, validator self-tests, and initial [[test]] / [solutions.std] \
                appended to problem.toml) without overwriting existing files. PREREQUISITE: `problems/<id>/problem.toml` MUST \
                already exist — call `write_problem` first to create the problem before calling `init_package`. \
                Supports optional `grader` (functional interactive grader scaffold under `grader/`), `sample_grader` (generates `grader/sample_grader.cpp`; \
                requires `grader: true`), `interactive` (generates interactor.cpp with flush/deadlock best practices; combinable with `grader` for dual-process), \
                `runs` (multi-run pass count >= 2), and `subtasks` (OI [[subtask]] scaffold). See MCP resource `xcpc://guides/package-workflow`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "grader": { "type": "boolean", "description": "Generate functional grader scaffold (`grader/grader.cpp`, `grader/<slug_ident>.h`, functional `std.cpp` and `wa.cpp`)." },
                    "sample_grader": { "type": "boolean", "description": "Also generate `grader/sample_grader.cpp` (requires `grader: true`)." },
                    "interactive": { "type": "boolean", "description": "Generate interactive problem scaffold (`interactor.cpp` + interactive `std.cpp`, or dual-process stub when combined with `grader: true`)." },
                    "runs": { "type": "integer", "minimum": 1, "description": "Optional multi-run communication pass count (`>= 2` writes `[package].runs = N`)." },
                    "subtasks": { "type": "boolean", "description": "Generate OI `[[subtask]]` scaffold in `problem.toml`." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "build_package",
            "title": "Build and verify problem package",
            "description": "Compile validator/interactor/checker/generators/solutions (auto-linking with `grader/grader.*` and `-I grader/` when present), \
                run self-tests, generate and validate tests, and execute the tests × solutions matrix (including interactive dual-pipe proxy with bounded `transcript`, \
                multi-run `runs`, and OI `subtasks` / per-solution `total_score` & `subtask_scores`). Supports mode \"debug\" (default, allows subset filtering via tests/solutions, \
                never issues verified=true), mode \"verify\" (full strict acceptance including `sample_grader_compile` gate when `grader/sample_grader.*` exists; issues verified=true \
                only when all hard gates pass), and mode \"sanitize\" (isolated ASan/UBSan undefined-behavior check with relaxed time limits that writes only sanitizer-report.json \
                and never overwrites report.json or verified status).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "mode": { "type": "string", "enum": ["debug", "verify", "sanitize"], "description": "Build mode: \"debug\" (default), \"verify\" (strict full acceptance), or \"sanitize\" (isolated ASan/UBSan UB check)." },
                    "tests": { "type": "array", "items": { "type": "string" }, "description": "Optional subset of tests (1-based index, name, or tag); debug/sanitize mode." },
                    "solutions": { "type": "array", "items": { "type": "string" }, "description": "Optional subset of solution names; debug/sanitize mode." },
                    "jobs": { "type": "integer", "minimum": 1, "description": "Optional parallel worker count override." },
                    "contest": { "type": "string", "description": "Optional contest ID: check under that contest's overridden time and memory limits (needed before freezing a contest that overrides limits)." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "stress_package",
            "title": "Stress test problem package",
            "description": "Run bounded differential stress testing (supporting traditional, interactive, functional `grader/` linked, and multi-run packages) with a generator against std \
                and one or more target solutions. Saves the first counterexample to tests/stress-<n>.in without modifying problem.toml, and returns seed, \
                gen_cmd, truncated input/outputs, checker diagnostic, `grader`/`sample_grader`/`grader_headers`, and bounded interactive `transcript` when applicable.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "gen": { "type": "string", "description": "Generator name under generators/<name>.cpp." },
                    "args": { "type": "string", "description": "Generator arguments template ({i} or {seed} replaced by iteration number)." },
                    "solutions": { "type": "array", "items": { "type": "string" }, "description": "Target solution names to compare against std (default: all non-main solutions)." },
                    "max_iter": { "type": "integer", "minimum": 1, "description": "Maximum iterations to run (default 100)." },
                    "timeout": { "type": "integer", "minimum": 1, "description": "Time budget in seconds (default 30)." },
                },
                "required": ["id", "gen"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "audit_contest",
            "title": "Audit contest readiness",
            "description": "Read-only contest-wide readiness audit across all problems in a contest: verification freshness, time-limit safety margins \
                (std ratio & AC-vs-TLE margin), max test file sizes, cumulative std runtime, solution coverage, validator/checker self-tests, sanitizer \
                UB check status, xcpc-lint statement/editorial/sample/image counts, actionable risk flags, and next_steps. Safe under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID (directory name under contests/)." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "run_external_solution",
            "title": "Run external tester solution(s)",
            "description": "Evaluate external C/C++ submission file(s) against a single problem (`target=\"problem\"`, using `path` or `paths`) or a \
                single-level / multi-tester directory against an entire contest (`target=\"contest\"`, using `path`). Compiles and executes strictly \
                in a temporary directory without modifying `solutions/` or `problem.toml`. Allowed under `--read-only` when `auto_build` is false.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["problem", "contest"], "description": "Evaluate against a single problem or an entire contest." },
                    "id": { "type": "string", "description": "Problem ID or contest ID." },
                    "path": { "type": "string", "description": "Local absolute or workspace-relative path to a C/C++ file (for problem) or directory (for contest)." },
                    "paths": { "type": "array", "items": { "type": "string" }, "description": "Array of local C/C++ file paths (only when target is \"problem\")." },
                    "auto_build": { "type": "boolean", "description": "Automatically build missing test data in debug mode before running (default false; refused under --read-only)." },
                    "jobs": { "type": "integer", "minimum": 1, "description": "Optional parallel worker count when auto_build triggers a build." },
                },
                "required": ["target", "id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "import_polygon",
            "title": "Import Polygon ZIP archive",
            "description": "Import a Polygon problem or contest `.zip` archive into the workspace. Auto-detects single problem \
                (`problem.xml`) vs contest (`contest.xml`), converts statements/samples/generators/validator/checker/solutions, \
                enforces Zip Slip and decompression limits, and refuses overwriting existing slugs. Accepts any local absolute or \
                workspace-relative `.zip` path (non-`.zip` paths are rejected before opening); all writes stay inside the workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "zip_path": { "type": "string", "description": "Local absolute or workspace-relative path to a Polygon `.zip` archive." },
                    "id": { "type": "string", "description": "Optional target problem slug or contest ID override." },
                    "group": { "type": "string", "description": "Optional persistent group name to assign to imported problem(s) (overrides auto-grouping)." },
                    "no_auto_group": { "type": "boolean", "description": "When true, disables automatic grouping by contest name for Polygon contest imports." },
                },
                "required": ["zip_path"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "export_oj_package",
            "title": "Export OJ package (DOMjudge / Hydro)",
            "description": "Export a strictly verified problem, contest, or batch of problems to minimal-set DOMjudge or Hydro ZIP package(s) inside the workspace. \
                Never compiles or executes C++ code; requires prior `build_package` with mode=\"verify\" unless `force` is true \
                (which still requires built testdata under `build/problems/<slug>/tests/`). Batch export (`target=\"problems\"`) confines output to `build/`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "format": { "type": "string", "enum": ["domjudge", "hydro"], "description": "Target OJ package format." },
                    "target": { "type": "string", "enum": ["problem", "contest", "problems"], "description": "Whether to export a single problem, an entire contest, or a batch of problems." },
                    "id": { "type": "string", "description": "Problem ID or contest ID (required when target is \"problem\" or \"contest\")." },
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs (required when target is \"problems\")." },
                    "output": { "type": "string", "description": "Optional workspace-relative output path (`.zip` for problem, directory for contest or problems; batch export must stay inside `build/`)." },
                    "force": { "type": "boolean", "description": "Bypass strict verification check (default false; built testdata is still required)." },
                },
                "required": ["format", "target"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "import_xcpc_package",
            "title": "Import XCPC native package ZIP",
            "description": "Import a lossless XCPC Workstation native standard package (`.xcpc.zip` / `.zip` with `xcpc-package.toml`) for a single problem or an entire contest into the workspace. \
                Refuses on any ID conflict without partial writes; blocked in read-only workspaces.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "zip_path": { "type": "string", "description": "Local absolute or workspace-relative path to an XCPC `.zip` archive." },
                    "id": { "type": "string", "description": "Optional target problem slug or contest ID override." },
                    "group": { "type": "string", "description": "Optional persistent group name to assign to imported problem(s) (overrides auto-grouping)." },
                    "no_auto_group": { "type": "boolean", "description": "When true, disables automatic grouping by contest name for contest imports." },
                },
                "required": ["zip_path"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "export_xcpc_package",
            "title": "Export XCPC native package ZIP",
            "description": "Export a problem, an entire contest (including contest templates, assets, referenced problems, and frozen snapshot), or a batch of problems to lossless source-only XCPC native `.xcpc.zip` package(s) inside the workspace. \
                Does not require prior strict verification and excludes `build/` artifacts. Batch export (`target=\"problems\"`) confines output to `build/`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["problem", "contest", "problems"], "description": "Whether to export a single problem, an entire contest, or a batch of problems." },
                    "id": { "type": "string", "description": "Problem ID or contest ID (required when target is \"problem\" or \"contest\")." },
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs (required when target is \"problems\")." },
                    "output": { "type": "string", "description": "Optional workspace-relative output path (`.zip` for problem/contest, directory inside `build/` for problems)." },
                },
                "required": ["target"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample_workspace(read_only: bool) -> (tempfile::TempDir, Server) {
        let dir = tempfile::tempdir().unwrap();
        xcpc_storage::init_workspace(dir.path()).unwrap();
        let prob = dir.path().join("problems/a-plus-b");
        fs::create_dir_all(prob.join("samples")).unwrap();
        fs::write(
            prob.join("problem.toml"),
            "title = \"A + B\"\nrating = 800\ntags = [\"math\"]\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n",
        )
        .unwrap();
        fs::write(
            prob.join("statement.md"),
            "Compute $a + b$.\n\n## Input\n\nTwo integers.\n\n## Output\n\nTheir sum.\n",
        )
        .unwrap();
        fs::write(prob.join("samples/01.in"), "1 2\n").unwrap();
        fs::write(prob.join("samples/01.ans"), "3\n").unwrap();
        let ws = Workspace::open(dir.path(), read_only).unwrap();
        let fonts = FontOptions::from_env();
        let engine = publish::engine(&ws, &fonts);
        (dir, Server { ws, engine })
    }

    #[test]
    fn initialize_and_list_all_ten_tools_without_unfreeze() {
        let (_dir, mut server) = sample_workspace(false);
        let init = server
            .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-11-25" } }))
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-11-25");

        let list = server
            .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec![
                "compile_and_diagnose",
                "render_page_png",
                "export_pdf",
                "list_templates",
                "add_template",
                "search_problems",
                "manage_groups",
                "batch_update_problems",
                "batch_delete_problems",
                "get_problem",
                "get_contest",
                "write_problem",
                "duplicate_problem",
                "compose_contest",
                "set_override",
                "set_template_options",
                "freeze_contest",
                "archive_contest",
                "unarchive_contest",
                "inspect_package",
                "inspect_test_case",
                "init_package",
                "build_package",
                "stress_package",
                "audit_contest",
                "run_external_solution",
                "import_polygon",
                "export_oj_package",
                "import_xcpc_package",
                "export_xcpc_package",
                "get_training_dashboard",
                "get_training_progression",
                "set_skill_status",
                "list_problem_sheets",
                "get_problem_sheet",
                "upsert_problem_sheet",
                "set_training_status",
                "ingest_problem",
                "log_training_record",
                "get_oj_platforms_metadata",
                "set_training_difficulty",
                "set_domain_skill_status",
                "add_problem_sheet_item",
                "get_practice_view",
                "bind_practice",
                "list_training_submissions",
                "list_upcoming_contests",
                "search_snippets",
                "get_snippet",
                "get_trd",
                "bundle_code",
                "verify_snippet",
                "write_snippet",
                "compose_trd",
                "freeze_trd",
                "info_list_sources",
                "info_list_items",
                "info_get_item",
                "info_list_nav",
                "info_list_boards",
                "info_get_board_summary",
                "info_list_vp_sessions",
                "info_get_vp_detail",
                "wiki_search",
                "wiki_get_toc",
                "wiki_get_section",
                "wiki_resolve_skill",
                "list_notes",
                "read_note",
                "write_note",
            ]
        );
        assert!(
            !names.iter().any(|n| n.contains("unfreeze")),
            "MCP must never expose any unfreeze tool: {names:?}"
        );

        // Calling an unfreeze tool name directly must return JSON-RPC unknown tool (-32602).
        for forbidden in ["unfreeze_contest", "unfreeze_trd"] {
            let unfreeze = server
                .handle(&json!({
                    "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                    "params": { "name": forbidden, "arguments": { "id": "any" } }
                }))
                .unwrap();
            assert_eq!(unfreeze["error"]["code"], -32602);
        }
    }

    #[test]
    fn compile_render_and_export_respect_sandbox_and_read_only() {
        let (dir, mut server) = sample_workspace(false);
        let diag = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": "compile_and_diagnose", "arguments": { "target": "problem", "id": "a-plus-b" } }
            }))
            .unwrap();
        assert_ne!(diag["result"]["isError"], true);
        assert_eq!(diag["result"]["structuredContent"]["pages"], 1);

        let png = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": "render_page_png", "arguments": { "target": "problem", "id": "a-plus-b", "page": 1 } }
            }))
            .unwrap();
        assert_ne!(png["result"]["isError"], true);
        assert_eq!(png["result"]["content"][0]["mimeType"], "image/png");

        let exported = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": { "name": "export_pdf", "arguments": { "target": "problem", "id": "a-plus-b" } }
            }))
            .unwrap();
        assert_ne!(exported["result"]["isError"], true);
        assert!(dir.path().join("build/A + B.pdf").is_file());

        // Path traversal must be refused.
        let escape = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": { "name": "export_pdf", "arguments": { "target": "problem", "id": "a-plus-b", "output": "../escape.pdf" } }
            }))
            .unwrap();
        assert_eq!(escape["result"]["isError"], true);

        // Read-only workspace must refuse export_pdf.
        let (_ro_dir, mut ro_server) = sample_workspace(true);
        let ro_export = ro_server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 5, "method": "tools/call",
                "params": { "name": "export_pdf", "arguments": { "target": "problem", "id": "a-plus-b" } }
            }))
            .unwrap();
        assert_eq!(ro_export["result"]["isError"], true);
    }

    #[test]
    fn export_and_import_xcpc_package_round_trip() {
        let (dir, mut server) = sample_workspace(false);

        let exported = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {
                    "name": "export_xcpc_package",
                    "arguments": { "target": "problem", "id": "a-plus-b" }
                }
            }))
            .unwrap();
        assert_ne!(exported["result"]["isError"], true);
        let zip_file = dir.path().join("build/a-plus-b.xcpc.zip");
        assert!(zip_file.is_file());

        // Path escape must be refused.
        let escape = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {
                    "name": "export_xcpc_package",
                    "arguments": { "target": "problem", "id": "a-plus-b", "output": "../escape.zip" }
                }
            }))
            .unwrap();
        assert_eq!(escape["result"]["isError"], true);

        // Import into the same workspace under a new ID.
        let imported = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": {
                    "name": "import_xcpc_package",
                    "arguments": {
                        "zip_path": "build/a-plus-b.xcpc.zip",
                        "id": "a-plus-b-copy",
                        "group": "RoundTrip"
                    }
                }
            }))
            .unwrap();
        assert_ne!(imported["result"]["isError"], true);
        assert!(
            dir.path()
                .join("problems/a-plus-b-copy/problem.toml")
                .is_file()
        );

        // Importing with conflicting ID must fail.
        let conflict = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": {
                    "name": "import_xcpc_package",
                    "arguments": { "zip_path": "build/a-plus-b.xcpc.zip" }
                }
            }))
            .unwrap();
        assert_eq!(conflict["result"]["isError"], true);

        // Read-only workspace must refuse both export and import.
        let (_ro_dir, mut ro_server) = sample_workspace(true);
        let ro_import = ro_server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 5, "method": "tools/call",
                "params": {
                    "name": "import_xcpc_package",
                    "arguments": { "zip_path": zip_file.to_string_lossy() }
                }
            }))
            .unwrap();
        assert_eq!(ro_import["result"]["isError"], true);
    }
}
