//! Shared synchronous XCPC tool dispatcher (Phase 12A).
//!
//! Extracted from `xcpc-mcp` so both `xcpc mcp` (stdio JSON-RPC 2.0 shell) and the built-in AI
//! Agent's in-process `xcpc` gateway execute the exact same Core tool suite with identical
//! semantics, security boundaries, and cancellation support.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};
use xcpc_convert::publish;
use xcpc_engine::{Engine, FontOptions};
use xcpc_storage::Workspace;

mod core;
pub mod guides;
mod info_mcp;
pub mod notes_mcp;
mod practice;
mod trd_mcp;
pub mod views;

pub use self::core::is_known_tool;

/// Optional rendered image payload attached to a tool result (e.g. `render_page_png`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolImage {
    pub mime_type: String,
    pub base64_data: String,
    pub caption: String,
}

/// Structured outcome of executing a shared XCPC tool via [`ToolDispatcher::call_tool`].
#[derive(Debug, Clone)]
pub enum ToolCallOutcome {
    /// Tool ran and returned structured JSON (plus an optional rendered image).
    /// `is_error` is true when `structured["ok"] == false` (e.g., lint/compile failure).
    Success {
        structured: Value,
        image: Option<ToolImage>,
        is_error: bool,
    },
    /// Tool failed with a structured error code and message (MCP `isError: true`).
    ToolError { code: String, message: String },
    /// Tool name is not registered in the dispatcher (MCP JSON-RPC `-32602`).
    UnknownTool { name: String },
}

impl ToolCallOutcome {
    /// Convert into the MCP `tools/call` `result` JSON object, or `Err(unknown_tool_name)` for
    /// JSON-RPC `-32602`.
    pub fn into_mcp_result(self) -> Result<Value, String> {
        match self {
            ToolCallOutcome::Success {
                structured,
                image: Some(img),
                ..
            } => {
                let _ = structured;
                Ok(json!({
                    "content": [
                        { "type": "image", "mimeType": img.mime_type, "data": img.base64_data },
                        { "type": "text", "text": img.caption },
                    ],
                }))
            }
            ToolCallOutcome::Success {
                structured,
                image: None,
                is_error,
            } => Ok(json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&structured).expect("serializable"),
                }],
                "structuredContent": structured,
                "isError": is_error,
            })),
            ToolCallOutcome::ToolError { code, message } => Ok(json!({
                "content": [{
                    "type": "text",
                    "text": json!({ "code": code, "message": message }).to_string(),
                }],
                "isError": true,
            })),
            ToolCallOutcome::UnknownTool { name } => Err(name),
        }
    }
}

/// Construct a Typst [`Engine`] for `ws` with any installed plugin template mounts attached.
pub fn engine_with_plugins(ws: &Workspace, font_opts: &FontOptions) -> Engine {
    let mut engine = publish::engine(ws, font_opts);
    if let Some(data_dir) = xcpc_sync::default_data_dir() {
        let mounts = xcpc_plugin::PluginManager::new(data_dir).list_plugin_template_mounts();
        if !mounts.is_empty() {
            engine.set_plugin_mounts(mounts);
        }
    }
    engine
}

/// Shared synchronous tool execution engine bound to an open [`Workspace`] and warm [`Engine`].
pub struct ToolDispatcher {
    pub(crate) ws: Workspace,
    pub(crate) engine: Engine,
}

impl ToolDispatcher {
    /// Create a dispatcher from an already-constructed [`Workspace`] and [`Engine`].
    pub fn new(ws: Workspace, engine: Engine) -> Self {
        Self { ws, engine }
    }

    /// Create a dispatcher from a [`Workspace`] and [`FontOptions`], loading plugin template mounts.
    pub fn with_fonts(ws: Workspace, fonts: &FontOptions) -> Self {
        let engine = engine_with_plugins(&ws, fonts);
        Self { ws, engine }
    }

    /// Borrow the underlying workspace.
    pub fn workspace(&self) -> &Workspace {
        &self.ws
    }

    /// Borrow the underlying Typst engine.
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Mutably borrow the underlying Typst engine.
    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// Execute one XCPC tool synchronously.
    ///
    /// - `read_only`: when `true` (e.g. Agent `Ask` mode or `--read-only`), all mutating tools
    ///   are rejected with `ToolCallOutcome::ToolError { code: "read_only", .. }` even if the
    ///   workspace itself is open read-write.
    /// - `cancel`: optional atomic cancellation flag checked by long-running tools
    ///   (`run_practice`, `stress_practice`, `stress_package`).
    pub fn call_tool(
        &mut self,
        name: &str,
        args: &Value,
        read_only: bool,
        cancel: Option<Arc<AtomicBool>>,
    ) -> ToolCallOutcome {
        self.dispatch(name, args, read_only, cancel)
    }
}

/// Return all MCP tool definitions (names, titles, descriptions, JSON schemas, annotations).
pub fn list_tools() -> Vec<Value> {
    core::list_tools_vec()
}

/// Return `true` if the tool is declared read-only (`annotations.readOnlyHint == true`).
pub fn is_tool_read_only(name: &str) -> bool {
    list_tools().iter().any(|t| {
        t.get("name").and_then(Value::as_str) == Some(name)
            && t.get("annotations")
                .and_then(|a| a.get("readOnlyHint"))
                .and_then(Value::as_bool)
                == Some(true)
    })
}

/// Return `true` if the tool is permitted inside the built-in AI Agent's `xcpc` gateway (§3.3).
///
/// Explicitly excludes:
/// - contest/TRD unfreeze (not registered at all)
/// - deleting problems or contests (`batch_delete_problems`, plus any unknown delete tool)
/// - plugin install / trust / uninstall (not registered)
/// - active external network sync (not registered; `info_*` & `get_training_*` read local DBs only)
pub fn is_tool_allowed_for_agent(name: &str) -> bool {
    is_known_tool(name) && !matches!(name, "batch_delete_problems")
}

struct ToolGroupSpec {
    id: &'static str,
    summary: &'static str,
    tools: &'static [&'static str],
}

const TOOL_GROUPS: &[ToolGroupSpec] = &[
    ToolGroupSpec {
        id: "publish",
        summary: "Typst compilation/linting, page PNG rendering, PDF export, and templates",
        tools: &[
            "compile_and_diagnose",
            "render_page_png",
            "export_pdf",
            "list_templates",
            "add_template",
        ],
    },
    ToolGroupSpec {
        id: "problems",
        summary: "Problem library search, inspection, editing, duplication, groups, and batch metadata update",
        tools: &[
            "search_problems",
            "get_problem",
            "write_problem",
            "duplicate_problem",
            "manage_groups",
            "batch_update_problems",
        ],
    },
    ToolGroupSpec {
        id: "contests",
        summary: "Contest composition, overrides, template options, freezing, and archiving",
        tools: &[
            "get_contest",
            "compose_contest",
            "set_override",
            "set_template_options",
            "freeze_contest",
            "archive_contest",
            "unarchive_contest",
        ],
    },
    ToolGroupSpec {
        id: "package",
        summary: "Problem package authoring, local judge builds, stress testing, audit, and Polygon/OJ/XCPC import/export",
        tools: &[
            "inspect_package",
            "inspect_test_case",
            "init_package",
            "build_package",
            "stress_package",
            "audit_contest",
            "run_external_solution",
            "import_polygon",
            "import_xcpc_package",
            "export_oj_package",
            "export_xcpc_package",
        ],
    },
    ToolGroupSpec {
        id: "practice",
        summary: "Standalone C++ sample execution, 3-file stress testing, practice queue view, and OJ binding",
        tools: &[
            "run_practice",
            "stress_practice",
            "get_practice_view",
            "bind_practice",
        ],
    },
    ToolGroupSpec {
        id: "training",
        summary: "Personal training dashboard, skill tree progression, problem sheets, training logs, submissions, and upcoming contests",
        tools: &[
            "get_training_dashboard",
            "get_training_progression",
            "set_skill_status",
            "set_domain_skill_status",
            "list_problem_sheets",
            "get_problem_sheet",
            "upsert_problem_sheet",
            "add_problem_sheet_item",
            "set_training_status",
            "ingest_problem",
            "log_training_record",
            "get_oj_platforms_metadata",
            "set_training_difficulty",
            "list_training_submissions",
            "list_upcoming_contests",
        ],
    },
    ToolGroupSpec {
        id: "trd",
        summary: "Algorithm snippets, C++ bundler, snippet verification, and Team Reference Document (TRD) composition/freezing",
        tools: &[
            "search_snippets",
            "get_snippet",
            "get_trd",
            "bundle_code",
            "verify_snippet",
            "write_snippet",
            "compose_trd",
            "freeze_trd",
        ],
    },
    ToolGroupSpec {
        id: "info",
        summary: "Read-only local Info Hub feeds, scoreboard/VP analysis, and offline Wiki search/TOC/sections",
        tools: &[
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
        ],
    },
    ToolGroupSpec {
        id: "notes",
        summary: "Workspace notes (`notes/*.md`) listing, reading, and writing",
        tools: &["list_notes", "read_note", "write_note"],
    },
];

/// Compact markdown index of `xcpc` gateway tool groups for the System Prompt (~250 tokens).
pub fn tool_group_index() -> String {
    let mut out = String::new();
    for g in TOOL_GROUPS {
        out.push_str("- `");
        out.push_str(g.id);
        out.push_str("`: ");
        out.push_str(&g.tools.join(", "));
        out.push_str(" — ");
        out.push_str(g.summary);
        out.push('\n');
    }
    out
}

/// Return full JSON tool schemas for one named group (for `load_skill`), filtered to agent-allowed tools.
///
/// Matches group names case-insensitively and accepts common aliases (`snippets` -> `trd`,
/// `wiki` / `boards` -> `info`, `judge` -> `package`, `problem` -> `problems`, `contest` -> `contests`).
pub fn tool_schemas_for_group(group: &str) -> Vec<Value> {
    let norm = group.trim().to_ascii_lowercase();
    let canonical = match norm.as_str() {
        "snippets" | "snippet" => "trd",
        "wiki" | "boards" | "vp" => "info",
        "judge" | "packages" => "package",
        "problem" => "problems",
        "contest" => "contests",
        "note" => "notes",
        other => other,
    };
    let Some(spec) = TOOL_GROUPS.iter().find(|g| g.id == canonical) else {
        return Vec::new();
    };
    let all = list_tools();
    spec.tools
        .iter()
        .filter(|name| is_tool_allowed_for_agent(name))
        .filter_map(|name| {
            all.iter()
                .find(|t| t.get("name").and_then(Value::as_str) == Some(*name))
                .cloned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample_workspace(read_only: bool) -> (tempfile::TempDir, ToolDispatcher) {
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
        (dir, ToolDispatcher::new(ws, engine))
    }

    #[test]
    fn agent_allowlist_and_groups_cover_all_allowed_tools() {
        let tools = list_tools();
        assert!(
            tools.len() >= 71,
            "expected >= 71 tools, got {}",
            tools.len()
        );
        assert!(!is_tool_allowed_for_agent("batch_delete_problems"));
        assert!(!is_tool_allowed_for_agent("unfreeze_contest"));
        assert!(!is_tool_allowed_for_agent("delete_contest"));
        assert!(!is_tool_allowed_for_agent("install_plugin"));
        assert!(is_tool_allowed_for_agent("run_practice"));
        assert!(is_tool_allowed_for_agent("stress_practice"));
        assert!(is_tool_read_only("run_practice"));
        assert!(!is_tool_read_only("stress_practice"));
        assert!(is_tool_read_only("compile_and_diagnose"));
        assert!(!is_tool_read_only("write_problem"));

        // Every agent-allowed tool must belong to at least one group.
        let mut grouped = std::collections::HashSet::new();
        for g in TOOL_GROUPS {
            for t in tool_schemas_for_group(g.id) {
                let name = t["name"].as_str().unwrap().to_owned();
                grouped.insert(name);
            }
        }
        for t in &tools {
            let name = t["name"].as_str().unwrap();
            if is_tool_allowed_for_agent(name) {
                assert!(
                    grouped.contains(name),
                    "agent-allowed tool `{name}` missing from TOOL_GROUPS"
                );
            } else {
                assert!(
                    !grouped.contains(name),
                    "disallowed tool `{name}` must not appear in TOOL_GROUPS"
                );
            }
        }

        let idx = tool_group_index();
        assert!(idx.contains("`practice`"));
        assert!(idx.contains("run_practice"));
        assert!(idx.contains("stress_practice"));
        assert!(!idx.contains("batch_delete_problems"));
        assert!(!tool_schemas_for_group("snippets").is_empty());
        assert!(tool_schemas_for_group("nonexistent").is_empty());
    }

    #[test]
    fn guides_expose_all_five_resources_and_raw_text() {
        let list = guides::list_resources();
        let arr = list.as_array().unwrap();
        assert_eq!(arr.len(), 5);
        for item in arr {
            let uri = item["uri"].as_str().unwrap();
            let res = guides::read_resource(uri).expect("resource exists");
            assert!(res["contents"][0]["text"].as_str().unwrap().len() > 100);
            assert!(guides::read_guide_text(uri).is_some());
        }
        assert!(guides::read_guide_text("statement-format").is_some());
        assert!(guides::read_guide_text("unknown").is_none());
    }

    #[test]
    fn read_only_flag_blocks_mutations_even_on_writable_workspace() {
        let (_dir, mut dispatcher) = sample_workspace(false);
        let outcome = dispatcher.call_tool(
            "write_problem",
            &json!({ "id": "new-prob", "files": { "statement.md": "hi" } }),
            true,
            None,
        );
        match outcome {
            ToolCallOutcome::ToolError { code, .. } => assert_eq!(code, "read_only"),
            other => panic!("expected read_only error, got {other:?}"),
        }

        // Read-only tools still succeed when `read_only = true`.
        let ro_ok = dispatcher.call_tool("search_problems", &json!({}), true, None);
        match ro_ok {
            ToolCallOutcome::Success {
                structured,
                is_error,
                ..
            } => {
                assert!(!is_error);
                assert_eq!(structured["ok"], true);
            }
            other => panic!("expected success, got {other:?}"),
        }
    }

    #[test]
    fn run_practice_compiles_runs_samples_captures_stderr_and_respects_cancel() {
        let (dir, mut dispatcher) = sample_workspace(false);
        let pdir = dir.path().join("practice/a-plus-b");
        fs::create_dir_all(pdir.join("samples")).unwrap();
        fs::write(
            pdir.join("meta.toml"),
            "platform = \"custom\"\nkey = \"a-plus-b\"\ntitle = \"A+B\"\ntime_limit_ms = 2000\nmemory_limit_mb = 256\nchecker = \"wcmp\"\n",
        )
        .unwrap();
        fs::write(
            pdir.join("main.cpp"),
            r#"#include <iostream>
int main() {
    long long a, b;
    if (!(std::cin >> a >> b)) return 0;
    std::cerr << "debug_sum=" << (a + b) << "\n";
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        fs::write(pdir.join("samples/01.in"), "3 4\n").unwrap();
        fs::write(pdir.join("samples/01.ans"), "7\n").unwrap();

        // 1. Run samples via `practice_dir` (allowed even with `read_only = true`).
        let outcome = dispatcher.call_tool(
            "run_practice",
            &json!({
                "practice_dir": "practice/a-plus-b",
                "use_pch": false,
                "inline_cases": [
                    { "name": "extra", "input": "10 20\n", "expected": "30\n" }
                ]
            }),
            true,
            None,
        );
        match outcome {
            ToolCallOutcome::Success {
                structured,
                is_error,
                ..
            } => {
                assert!(!is_error, "{structured}");
                assert_eq!(structured["ok"], true);
                assert_eq!(structured["passed"], true);
                assert_eq!(structured["verdict"], "AC");
                assert_eq!(structured["total_cases"], 2);
                assert_eq!(structured["passed_cases"], 2);
                let cases = structured["report"]["cases"].as_array().unwrap();
                assert_eq!(cases.len(), 2);
                assert_eq!(cases[0]["verdict"], "AC");
                assert!(cases[0]["stderr"].as_str().unwrap().contains("debug_sum=7"));
                assert_eq!(cases[1]["name"], "extra");
                assert!(
                    cases[1]["stderr"]
                        .as_str()
                        .unwrap()
                        .contains("debug_sum=30")
                );
            }
            other => panic!("expected run_practice success, got {other:?}"),
        }

        // 2. Pre-cancelled token aborts cleanly with `cancelled`.
        let cancel = Arc::new(AtomicBool::new(true));
        let cancelled = dispatcher.call_tool(
            "run_practice",
            &json!({ "practice_dir": "practice/a-plus-b", "use_pch": false }),
            true,
            Some(cancel),
        );
        match cancelled {
            ToolCallOutcome::ToolError { code, .. } => assert_eq!(code, "cancelled"),
            other => panic!("expected cancelled error, got {other:?}"),
        }

        // 3. Sandbox escape is rejected.
        let escape = dispatcher.call_tool(
            "run_practice",
            &json!({ "source_file": "../../etc/passwd" }),
            true,
            None,
        );
        match escape {
            ToolCallOutcome::ToolError { code, .. } => assert_eq!(code, "sandbox_violation"),
            other => panic!("expected sandbox_violation, got {other:?}"),
        }
    }

    #[test]
    fn stress_practice_finds_counterexample_saves_to_samples_and_respects_cancel_and_ro() {
        let (dir, mut dispatcher) = sample_workspace(false);
        let pdir = dir.path().join("practice/buggy");
        fs::create_dir_all(pdir.join("stress")).unwrap();
        fs::write(
            pdir.join("meta.toml"),
            "platform = \"custom\"\nkey = \"buggy\"\ntitle = \"Buggy\"\ntime_limit_ms = 2000\nmemory_limit_mb = 256\nchecker = \"wcmp\"\n",
        )
        .unwrap();
        // Buggy solution fails when a == 5.
        fs::write(
            pdir.join("main.cpp"),
            r#"#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cerr << "sol_a=" << a << "\n";
    if (a == 5) std::cout << (a + b + 1) << "\n";
    else std::cout << (a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        fs::write(
            pdir.join("stress/brute.cpp"),
            r#"#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
        // Deterministic generator: outputs `seed 1` so seed 5 triggers the bug.
        fs::write(
            pdir.join("stress/gen.cpp"),
            r#"#include <cstdlib>
#include <iostream>
int main(int argc, char** argv) {
    int seed = argc > 1 ? std::atoi(argv[1]) : 1;
    std::cout << seed << " 1\n";
    return 0;
}
"#,
        )
        .unwrap();

        // 1. Read-only mode blocks `save_to_samples`.
        let ro_save = dispatcher.call_tool(
            "stress_practice",
            &json!({
                "practice_dir": "practice/buggy",
                "max_iterations": 10,
                "save_to_samples": true,
                "use_pch": false
            }),
            true,
            None,
        );
        match ro_save {
            ToolCallOutcome::ToolError { code, .. } => assert_eq!(code, "read_only"),
            other => panic!("expected read_only error, got {other:?}"),
        }

        // 2. Pre-cancelled token aborts with `cancelled`.
        let cancel = Arc::new(AtomicBool::new(true));
        let cancelled = dispatcher.call_tool(
            "stress_practice",
            &json!({
                "practice_dir": "practice/buggy",
                "max_iterations": 10,
                "use_pch": false
            }),
            false,
            Some(cancel),
        );
        match cancelled {
            ToolCallOutcome::ToolError { code, .. } => assert_eq!(code, "cancelled"),
            other => panic!("expected cancelled error, got {other:?}"),
        }

        // 3. Finds counterexample on seed 5 and saves it to `samples/`.
        let outcome = dispatcher.call_tool(
            "stress_practice",
            &json!({
                "practice_dir": "practice/buggy",
                "max_iterations": 10,
                "save_to_samples": true,
                "use_pch": false
            }),
            false,
            None,
        );
        match outcome {
            ToolCallOutcome::Success {
                structured,
                is_error,
                ..
            } => {
                assert!(!is_error, "{structured}");
                assert_eq!(structured["ok"], true);
                assert_eq!(structured["found_counterexample"], true);
                assert_eq!(structured["iterations_run"], 5);
                let summary = &structured["counterexample_summary"];
                assert_eq!(summary["seed"], 5);
                assert_eq!(summary["verdict"], "WA");
                assert!(
                    summary["solution_stderr"]
                        .as_str()
                        .unwrap()
                        .contains("sol_a=5")
                );
                assert!(summary["saved_input_path"].as_str().is_some());
                assert!(summary["saved_answer_path"].as_str().is_some());
                assert!(pdir.join("samples/01.in").is_file());
                assert!(pdir.join("samples/01.ans").is_file());
            }
            other => panic!("expected stress_practice success, got {other:?}"),
        }
    }

    #[test]
    fn concurrent_tool_add_problem_sheet_items_and_sync_add_item_preserve_all_items() {
        let dir = tempfile::tempdir().unwrap();
        let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
        let sheet_id = "concurrent-sheet";
        let section_id = "sec-main";
        xcpc_sync::create_workspace_sheet(
            &ws,
            sheet_id,
            xcpc_domain::LocalizedText::Plain("Concurrent Sheet".to_owned()),
            None,
        )
        .unwrap();
        xcpc_sync::upsert_workspace_sheet_section(
            &ws,
            sheet_id,
            xcpc_domain::ProblemSheetSectionDef {
                id: section_id.to_owned(),
                name: xcpc_domain::LocalizedText::Plain("Main".to_owned()),
                description: None,
                skill_nodes: Vec::new(),
                items: Vec::new(),
            },
        )
        .unwrap();

        let ws_path = dir.path().to_path_buf();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let agent_count = 12usize;
        let sync_count = 12usize;

        let p1 = ws_path.clone();
        let b1 = std::sync::Arc::clone(&barrier);
        let t1 = std::thread::spawn(move || {
            let ws = Workspace::open(&p1, false).unwrap();
            let fonts = FontOptions::from_env();
            let engine = publish::engine(&ws, &fonts);
            let mut dispatcher = ToolDispatcher::new(ws, engine);
            b1.wait();
            for i in 0..agent_count {
                let outcome = dispatcher.call_tool(
                    "add_problem_sheet_item",
                    &json!({
                        "sheet_id": sheet_id,
                        "section_id": section_id,
                        "items": [{
                            "platform": "codeforces",
                            "problem_key": format!("2000A{i}"),
                            "title": format!("Agent Problem {i}")
                        }]
                    }),
                    false,
                    None,
                );
                match outcome {
                    ToolCallOutcome::Success {
                        is_error,
                        structured,
                        ..
                    } => assert!(
                        !is_error,
                        "agent add_problem_sheet_items failed: {structured}"
                    ),
                    other => panic!("unexpected tool outcome: {other:?}"),
                }
            }
        });

        let p2 = ws_path.clone();
        let b2 = std::sync::Arc::clone(&barrier);
        let t2 = std::thread::spawn(move || {
            let ws = Workspace::open(&p2, false).unwrap();
            b2.wait();
            for i in 0..sync_count {
                xcpc_sync::add_workspace_sheet_item(
                    &ws,
                    sheet_id,
                    section_id,
                    xcpc_domain::ProblemSheetItemDef {
                        problem_id: None,
                        platform: Some("codeforces".to_owned()),
                        problem_key: Some(format!("2000B{i}")),
                        title: Some(format!("Sync Problem {i}")),
                        url: None,
                        note: None,
                        rating: None,
                        required: true,
                    },
                )
                .unwrap();
            }
        });

        t1.join().unwrap();
        t2.join().unwrap();

        let final_sheet = xcpc_sync::read_workspace_sheet(&ws, sheet_id)
            .unwrap()
            .unwrap();
        let sec = final_sheet
            .sections
            .iter()
            .find(|s| s.id == section_id)
            .unwrap();
        assert_eq!(
            sec.items.len(),
            agent_count + sync_count,
            "every item from both agent and sync writers must be preserved"
        );
        let keys: std::collections::BTreeSet<String> = sec
            .items
            .iter()
            .filter_map(|item| item.problem_key.clone())
            .collect();
        for i in 0..agent_count {
            assert!(keys.contains(&format!("2000A{i}")), "missing 2000A{i}");
        }
        for i in 0..sync_count {
            assert!(keys.contains(&format!("2000B{i}")), "missing 2000B{i}");
        }
    }

    #[test]
    fn ask_mode_and_read_only_workspace_block_verify_snippet() {
        let dir = tempfile::tempdir().unwrap();
        xcpc_storage::init_example_workspace(dir.path()).unwrap();

        assert!(
            !is_tool_read_only("verify_snippet"),
            "verify_snippet must not be marked read-only"
        );

        // 1. Ask mode (`read_only = true` on a writable workspace) rejects verify_snippet upfront.
        let ws_rw = Workspace::open(dir.path(), false).unwrap();
        let fonts = FontOptions::from_env();
        let engine = publish::engine(&ws_rw, &fonts);
        let mut dispatcher_rw = ToolDispatcher::new(ws_rw, engine);
        let outcome =
            dispatcher_rw.call_tool("verify_snippet", &json!({ "slug": "modint" }), true, None);
        match outcome {
            ToolCallOutcome::ToolError { code, .. } => assert_eq!(code, "read_only"),
            other => panic!("expected read_only error in Ask mode, got {other:?}"),
        }
        assert!(
            !dir.path().join(".xcpc/snippet-verify").exists(),
            "Ask mode must not persist snippet-verify reports"
        );

        // 2. Read-only workspace (`ws.is_read_only() == true`) rejects verify_snippet even when
        //    dispatcher `read_only` flag is false.
        let ws_ro = Workspace::open(dir.path(), true).unwrap();
        let engine_ro = publish::engine(&ws_ro, &fonts);
        let mut dispatcher_ro = ToolDispatcher::new(ws_ro, engine_ro);
        let outcome_ro =
            dispatcher_ro.call_tool("verify_snippet", &json!({ "slug": "modint" }), false, None);
        match outcome_ro {
            ToolCallOutcome::ToolError { code, .. } => assert_eq!(code, "read_only"),
            other => panic!("expected read_only error on read-only workspace, got {other:?}"),
        }
        assert!(
            !dir.path().join(".xcpc/snippet-verify").exists(),
            "read-only workspace must not persist snippet-verify reports"
        );
    }
}
