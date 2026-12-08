//! `xcpc mcp`: thin stdio JSON-RPC 2.0 shell over [`xcpc_agent::dispatcher`].
//!
//! All tool schemas, guides, and execution logic live in the shared `xcpc-agent` dispatcher
//! (default features only — no async/HTTP `client` stack).

use std::io::{BufRead, Write};

use anyhow::Result;
use serde_json::{Value, json};
use xcpc_agent::dispatcher::{self, ToolDispatcher, guides};
use xcpc_engine::FontOptions;
use xcpc_storage::Workspace;

/// The protocol revisions this server speaks, newest first.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn serve(ws: Workspace, fonts: FontOptions) -> Result<()> {
    let mut server = Server {
        dispatcher: ToolDispatcher::with_fonts(ws, &fonts),
    };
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

struct Server {
    dispatcher: ToolDispatcher,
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
                    "instructions": guides::MCP_INSTRUCTIONS,
                })
            }
            "ping" => json!({}),
            "resources/list" => json!({ "resources": guides::list_resources() }),
            "resources/read" => {
                let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                    return Some(error(id, -32602, "`uri` is required and must be a string"));
                };
                match guides::read_resource(uri) {
                    Some(res) => res,
                    None => return Some(error(id, -32002, &format!("unknown resource {uri:?}"))),
                }
            }
            "tools/list" => json!({ "tools": dispatcher::list_tools() }),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = match params.get("arguments") {
                    None | Some(Value::Null) => json!({}),
                    Some(v) => v.clone(),
                };
                let read_only = self.dispatcher.workspace().is_read_only();
                match self
                    .dispatcher
                    .call_tool(name, &args, read_only, None)
                    .into_mcp_result()
                {
                    Ok(result) => result,
                    Err(unknown) => {
                        return Some(error(id, -32602, &format!("unknown tool {unknown:?}")));
                    }
                }
            }
            _ => return Some(error(id, -32601, &format!("method {method:?} not found"))),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use xcpc_convert::publish;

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
        (
            dir,
            Server {
                dispatcher: ToolDispatcher::new(ws, engine),
            },
        )
    }

    #[test]
    fn initialize_and_list_all_tools_without_unfreeze() {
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
                "run_practice",
                "stress_practice",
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
