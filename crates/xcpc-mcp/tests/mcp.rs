//! End-to-end integration tests for all 10 MCP tools over real stdio JSON-RPC (`xcpc mcp`).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use xcpc_storage::content_hash;

/// Minimal valid 1x1 transparent PNG bytes.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn spawn(workspace: &Path, read_only: bool) -> Self {
        Self::spawn_inner(workspace, None, read_only)
    }

    fn spawn_with_data_dir(workspace: &Path, data_dir: &Path, read_only: bool) -> Self {
        Self::spawn_inner(workspace, Some(data_dir), read_only)
    }

    fn spawn_inner(workspace: &Path, data_dir: Option<&Path>, read_only: bool) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_xcpc"));
        if let Some(dd) = data_dir {
            cmd.env("XCPC_DATA_DIR", dd);
        }
        cmd.arg("-w").arg(workspace);
        if read_only {
            cmd.arg("--read-only");
        }
        cmd.arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = cmd.spawn().expect("spawn xcpc mcp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).unwrap();
        assert!(n > 0, "xcpc mcp closed stdout unexpectedly");
        let reply: Value = serde_json::from_str(&line).expect("valid JSON-RPC reply");
        assert_eq!(reply["id"], id);
        reply
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert!(
            reply.get("error").is_none(),
            "unexpected JSON-RPC error for {name}: {reply}"
        );
        reply["result"].clone()
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn err_code(result: &Value) -> String {
    assert_eq!(result["isError"], true, "expected isError=true: {result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).expect("error content JSON");
    parsed["code"].as_str().unwrap().to_owned()
}

fn setup_workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    xcpc_storage::init_workspace(dir.path()).unwrap();

    // Problem 1: alpha (with editorial + solution + tags + codeforces source + unique body token)
    let p1 = dir.path().join("problems/alpha");
    fs::create_dir_all(p1.join("samples")).unwrap();
    fs::create_dir_all(p1.join("solutions")).unwrap();
    fs::write(
        p1.join("problem.toml"),
        r#"title = "Alpha Sum"
difficulty = 2
tags = ["greedy", "math"]
author = "Alice"

[limits]
time = "1s"
memory = "256MB"

[[source]]
platform = "codeforces"
id = "1999A"
url = "https://codeforces.com/problemset/problem/1999/A"
"#,
    )
    .unwrap();
    fs::write(
        p1.join("statement.md"),
        "SECRET_BODY_TOKEN_ALPHA 给定两个整数 $a, b$。\n\n## 输入格式\n\n一行两个整数。\n\n## 输出格式\n\n输出它们的和。\n",
    )
    .unwrap();
    fs::write(p1.join("editorial.md"), "## 做法\n\n直接输出 $a + b$。\n").unwrap();
    fs::write(p1.join("samples/01.in"), "1 2\n").unwrap();
    fs::write(p1.join("samples/01.ans"), "3\n").unwrap();
    fs::write(p1.join("solutions/std.cpp"), "int main() { return 0; }\n").unwrap();

    // Problem 2: beta (harder, atcoder source, no editorial, no solutions)
    let p2 = dir.path().join("problems/beta");
    fs::create_dir_all(p2.join("samples")).unwrap();
    fs::write(
        p2.join("problem.toml"),
        r#"title = "Beta Tree"
difficulty = 4
tags = ["dp", "trees"]

[limits]
time = "2s"
memory = "512MB"

[[source]]
platform = "atcoder"
id = "abc300_g"
"#,
    )
    .unwrap();
    fs::write(
        p2.join("statement.md"),
        "给定一棵树。\n\n## 输入格式\n\n树边。\n\n## 输出格式\n\n答案。\n",
    )
    .unwrap();
    fs::write(p2.join("samples/01.in"), "2\n1 2\n").unwrap();
    fs::write(p2.join("samples/01.ans"), "1\n").unwrap();

    dir
}

#[test]
fn tools_list_has_all_ten_tools_and_no_unfreeze() {
    let dir = setup_workspace();
    let mut client = McpClient::spawn(dir.path(), false);

    let init = client.request("initialize", json!({ "protocolVersion": "2025-11-25" }));
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25");

    let list = client.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 72);

    let mut read_only_map = std::collections::BTreeMap::new();
    for tool in tools {
        let name = tool["name"].as_str().unwrap().to_owned();
        let ro = tool["annotations"]["readOnlyHint"].as_bool().unwrap();
        assert!(
            !name.to_lowercase().contains("unfreeze"),
            "MCP must never expose unfreeze tool: {name}"
        );
        read_only_map.insert(name, ro);
    }

    for read_tool in [
        "compile_and_diagnose",
        "render_page_png",
        "list_templates",
        "search_problems",
        "get_problem",
        "get_contest",
        "inspect_package",
        "inspect_test_case",
        "audit_contest",
        "run_external_solution",
        "get_training_dashboard",
        "get_training_progression",
        "list_problem_sheets",
        "get_problem_sheet",
        "get_oj_platforms_metadata",
        "get_practice_view",
        "list_training_submissions",
        "list_upcoming_contests",
        "search_snippets",
        "get_snippet",
        "get_trd",
        "bundle_code",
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
        "list_notes",
        "read_note",
        "wiki_resolve_skill",
        "run_practice",
    ] {
        assert_eq!(
            read_only_map.get(read_tool),
            Some(&true),
            "{read_tool} must be readOnlyHint=true"
        );
    }
    for write_tool in [
        "write_note",
        "export_pdf",
        "add_template",
        "manage_groups",
        "batch_update_problems",
        "batch_delete_problems",
        "write_problem",
        "duplicate_problem",
        "compose_contest",
        "set_override",
        "set_template_options",
        "freeze_contest",
        "archive_contest",
        "unarchive_contest",
        "init_package",
        "build_package",
        "stress_package",
        "import_polygon",
        "export_oj_package",
        "import_xcpc_package",
        "export_xcpc_package",
        "set_training_status",
        "set_skill_status",
        "set_domain_skill_status",
        "upsert_problem_sheet",
        "add_problem_sheet_item",
        "bind_practice",
        "ingest_problem",
        "log_training_record",
        "set_training_difficulty",
        "verify_snippet",
        "write_snippet",
        "compose_trd",
        "freeze_trd",
        "stress_practice",
    ] {
        assert_eq!(
            read_only_map.get(write_tool),
            Some(&false),
            "{write_tool} must be readOnlyHint=false"
        );
    }

    // Calling unfreeze_contest directly must fail as JSON-RPC unknown tool (-32602).
    let unknown = client.request(
        "tools/call",
        json!({ "name": "unfreeze_contest", "arguments": { "id": "c1" } }),
    );
    assert_eq!(unknown["error"]["code"], -32602);
}

#[test]
fn search_get_and_write_problem_with_hash_conflict_and_whitelist() {
    let dir = setup_workspace();
    let mut client = McpClient::spawn(dir.path(), false);

    // 1. search_problems by body text (verifying statement body is NOT leaked in metadata result).
    let res = client.call_tool(
        "search_problems",
        json!({ "query": "SECRET_BODY_TOKEN_ALPHA" }),
    );
    assert_ne!(res["isError"], true);
    let body_text = res["content"][0]["text"].as_str().unwrap();
    assert!(
        !body_text.contains("SECRET_BODY_TOKEN_ALPHA"),
        "search_problems must not return statement body"
    );
    let probs = res["structuredContent"]["problems"].as_array().unwrap();
    assert_eq!(probs.len(), 1);
    assert_eq!(probs[0]["id"], "alpha");
    assert_eq!(probs[0]["has_editorial"], true);
    assert_eq!(probs[0]["has_solutions"], true);

    // 2. search_problems by tags, difficulty range, platform, and `text` alias.
    let res_tag = client.call_tool(
        "search_problems",
        json!({ "tags": ["dp", "trees"], "difficulty_min": 4, "difficulty_max": 4, "platform": "atcoder" }),
    );
    let probs_tag = res_tag["structuredContent"]["problems"].as_array().unwrap();
    assert_eq!(probs_tag.len(), 1);
    assert_eq!(probs_tag[0]["id"], "beta");
    assert_eq!(probs_tag[0]["has_editorial"], false);
    assert_eq!(probs_tag[0]["has_solutions"], false);

    let res_alias = client.call_tool("search_problems", json!({ "text": "Beta" }));
    assert_eq!(
        res_alias["structuredContent"]["problems"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 3. get_problem returns metadata, statement/editorial text + SHA-256, samples, solutions.
    let gp = client.call_tool("get_problem", json!({ "id": "alpha" }));
    assert_ne!(gp["isError"], true);
    let sc = &gp["structuredContent"];
    assert_eq!(sc["meta"]["title"], "Alpha Sum");
    assert_eq!(sc["solutions"], json!(["std.cpp"]));
    assert_eq!(sc["samples"].as_array().unwrap().len(), 1);
    let stmt_text = sc["statements"][0]["text"].as_str().unwrap();
    let stmt_hash = sc["statements"][0]["hash"].as_str().unwrap();
    assert_eq!(stmt_hash, content_hash(stmt_text.as_bytes()));
    let ed_text = sc["editorial"]["text"].as_str().unwrap();
    let ed_hash = sc["editorial"]["hash"].as_str().unwrap();
    assert_eq!(ed_hash, content_hash(ed_text.as_bytes()));

    // 4. write_problem: create a new problem with samples & solution.
    let created = client.call_tool(
        "write_problem",
        json!({
            "id": "gamma",
            "files": {
                "problem.toml": "title = \"Gamma\"\ndifficulty = 3\ntags = [\"graph\"]\n",
                "statement.md": "图论题。\n\n## 输入格式\n\n$n, m$。\n\n## 输出格式\n\n答案。\n",
                "samples/01.in": "3 2\n",
                "samples/01.ans": "2\n",
                "solutions/main.cpp": "int main() {}\n"
            }
        }),
    );
    assert_ne!(created["isError"], true);
    let gamma_stmt_hash = created["structuredContent"]["hashes"]["statement.md"]
        .as_str()
        .unwrap()
        .to_owned();

    // 5. write_problem: update with matching expected_hash succeeds.
    let updated = client.call_tool(
        "write_problem",
        json!({
            "id": "gamma",
            "expected_hash": gamma_stmt_hash,
            "files": {
                "statement.md": "更新后的图论题。\n\n## 输入格式\n\n$n, m$。\n\n## 输出格式\n\n答案。\n"
            }
        }),
    );
    assert_ne!(updated["isError"], true);

    // 6. write_problem: stale expected_hash fails with conflict and does not overwrite disk.
    let conflict = client.call_tool(
        "write_problem",
        json!({
            "id": "gamma",
            "expected_hash": gamma_stmt_hash,
            "files": {
                "statement.md": "SHOULD NOT BE WRITTEN"
            }
        }),
    );
    assert_eq!(err_code(&conflict), "conflict");
    let on_disk = fs::read_to_string(dir.path().join("problems/gamma/statement.md")).unwrap();
    assert!(on_disk.contains("更新后的图论题"));

    // 7. write_problem: whitelist & path traversal blocked.
    for bad_path in [
        "../alpha/statement.md",
        "/etc/passwd",
        "assets/image.png",
        "samples/nested/01.in",
        "notes.txt",
    ] {
        let rejected = client.call_tool(
            "write_problem",
            json!({
                "id": "gamma",
                "files": { bad_path: "nope" }
            }),
        );
        assert_eq!(
            err_code(&rejected),
            "disallowed_path",
            "expected disallowed_path for {bad_path}"
        );
    }

    // 8. write_problem: invalid problem.toml rejected without corrupting file.
    let bad_toml = client.call_tool(
        "write_problem",
        json!({
            "id": "gamma",
            "files": { "problem.toml": "this is = [not valid toml" }
        }),
    );
    assert_eq!(err_code(&bad_toml), "invalid_file");

    // 9. write_problem: invalid ID & creating new problem without problem.toml rejected.
    let bad_id = client.call_tool(
        "write_problem",
        json!({
            "id": "../escape",
            "files": { "problem.toml": "title = \"Evil\"\n" }
        }),
    );
    assert_eq!(err_code(&bad_id), "invalid_id");

    let missing_toml = client.call_tool(
        "write_problem",
        json!({
            "id": "delta",
            "files": { "statement.md": "no meta" }
        }),
    );
    assert_eq!(err_code(&missing_toml), "invalid_file");

    // 10. Bilingual statements in get_problem both carry exact SHA-256 hashes.
    let bi = client.call_tool(
        "write_problem",
        json!({
            "id": "bilingual",
            "files": {
                "problem.toml": "title = \"Bi\"\n",
                "statement.zh.md": "中文。\n\n## 输入格式\n\nx\n\n## 输出格式\n\ny\n",
                "statement.en.md": "English.\n\n## Input\n\nx\n\n## Output\n\ny\n"
            }
        }),
    );
    assert_ne!(bi["isError"], true);
    let gp_bi = client.call_tool("get_problem", json!({ "id": "bilingual" }));
    assert_ne!(gp_bi["isError"], true);
    let stmts = gp_bi["structuredContent"]["statements"].as_array().unwrap();
    assert_eq!(stmts.len(), 2);
    for st in stmts {
        let text = st["text"].as_str().unwrap();
        assert_eq!(st["hash"], content_hash(text.as_bytes()));
    }
}

#[test]
fn contest_compose_override_pages_lint_freeze_and_frozen_guard() {
    let dir = setup_workspace();
    let mut client = McpClient::spawn(dir.path(), false);

    // 1. get_contest without id lists empty contests initially.
    let empty_list = client.call_tool("get_contest", json!({}));
    assert_ne!(empty_list["isError"], true);
    assert_eq!(
        empty_list["structuredContent"]["contests"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // 2. compose_contest creates a contest with metadata and A, B labels.
    let composed = client.call_tool(
        "compose_contest",
        json!({
            "id": "regional-2026",
            "problems": ["alpha", "beta"],
            "name": "Regional 2026",
            "location": "Shanghai",
            "date": "2026-11-20",
            "author": "Setters",
            "language": "chinese",
            "cover": true,
            "blank-pages": false,
            "show-metadata": true
        }),
    );
    assert_ne!(composed["isError"], true);
    assert_eq!(
        composed["structuredContent"]["meta"]["problem"][0]["label"],
        "A"
    );
    assert_eq!(
        composed["structuredContent"]["meta"]["problem"][1]["label"],
        "B"
    );

    // 3. compose_contest refuses > 26 problems.
    let too_many: Vec<String> = (0..27).map(|i| format!("p{i}")).collect();
    let over_limit = client.call_tool(
        "compose_contest",
        json!({ "id": "regional-2026", "problems": too_many }),
    );
    assert_eq!(err_code(&over_limit), "too_many_problems");

    // 4. set_override sets title, limits, show-metadata, then clears / auto-cleans on revert.
    let ov1 = client.call_tool(
        "set_override",
        json!({
            "contest": "regional-2026",
            "label": "B",
            "fields": {
                "title": "Beta Custom",
                "show-metadata": false,
                "limits": { "time": "3s", "memory": "1024MB" }
            }
        }),
    );
    assert_ne!(ov1["isError"], true);
    assert_eq!(ov1["structuredContent"]["item"]["title"], "Beta Custom");
    assert_eq!(ov1["structuredContent"]["item"]["limits"]["time"], "3s");
    assert_eq!(ov1["structuredContent"]["item"]["show-metadata"], false);

    // Reverting time back to library value ("2s") and clearing memory via null removes limits override.
    let ov2 = client.call_tool(
        "set_override",
        json!({
            "contest": "regional-2026",
            "label": "B",
            "fields": {
                "limits": { "time": "2s", "memory": null }
            }
        }),
    );
    assert_ne!(ov2["isError"], true);
    assert!(ov2["structuredContent"]["item"].get("limits").is_none());

    // Reject non-metadata override keys (e.g. statement) and support `limits: null`.
    let bad_ov = client.call_tool(
        "set_override",
        json!({
            "contest": "regional-2026",
            "label": "B",
            "fields": { "statement": "cannot override body" }
        }),
    );
    assert_eq!(err_code(&bad_ov), "invalid_arguments");

    let set_lim = client.call_tool(
        "set_override",
        json!({
            "contest": "regional-2026",
            "label": "B",
            "fields": { "limits": { "input": "b.in", "output": "b.out" } }
        }),
    );
    assert_ne!(set_lim["isError"], true);
    assert_eq!(
        set_lim["structuredContent"]["item"]["limits"]["input"],
        "b.in"
    );

    let clear_all_lim = client.call_tool(
        "set_override",
        json!({
            "contest": "regional-2026",
            "label": "B",
            "fields": { "limits": null }
        }),
    );
    assert_ne!(clear_all_lim["isError"], true);
    assert!(
        clear_all_lim["structuredContent"]["item"]
            .get("limits")
            .is_none()
    );

    // Reordering keeps B's remaining overrides when it moves to A!
    let reordered = client.call_tool(
        "compose_contest",
        json!({
            "id": "regional-2026",
            "problems": ["beta", "alpha"]
        }),
    );
    assert_ne!(reordered["isError"], true);
    assert_eq!(
        reordered["structuredContent"]["meta"]["problem"][0]["id"],
        "beta"
    );
    assert_eq!(
        reordered["structuredContent"]["meta"]["problem"][0]["label"],
        "A"
    );
    assert_eq!(
        reordered["structuredContent"]["meta"]["problem"][0]["title"],
        "Beta Custom"
    );

    // 5. get_contest with id returns real compiled page ranges, overrides, and stats.
    let gc = client.call_tool("get_contest", json!({ "id": "regional-2026" }));
    assert_ne!(gc["isError"], true);
    let detail = &gc["structuredContent"];
    assert_eq!(detail["frozen"], false);
    assert!(detail["pages"].as_u64().unwrap() >= 3); // cover + 2 problems
    let items = detail["problems"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["label"], "A");
    assert_eq!(items[0]["title"], "Beta Custom");
    assert_eq!(items[0]["overrides"]["title"], "Beta Custom");
    assert_eq!(items[0]["first"], 2);
    assert!(items[0]["count"].as_u64().unwrap() >= 1);
    assert!(items[1]["first"].as_u64().unwrap() > items[0]["first"].as_u64().unwrap());
    assert_eq!(detail["stats"]["problem_count"], 2);
    assert_eq!(
        detail["stats"]["difficulty_distribution"]["levels"],
        json!([0, 1, 0, 1, 0])
    );

    // 6. get_contest without id lists the contest.
    let listed = client.call_tool("get_contest", json!({}));
    assert_eq!(
        listed["structuredContent"]["contests"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 7. Missing image blocks compile_and_diagnose, export_pdf, AND freeze_contest!
    let break_img = client.call_tool(
        "write_problem",
        json!({
            "id": "alpha",
            "files": {
                "statement.md": "看图 ![图](assets/fig.png)。\n\n## 输入格式\n\n输入。\n\n## 输出格式\n\n输出。\n"
            }
        }),
    );
    assert_ne!(break_img["isError"], true);

    let diag_err = client.call_tool(
        "compile_and_diagnose",
        json!({ "target": "contest", "id": "regional-2026" }),
    );
    assert_eq!(diag_err["isError"], true);
    let diags = diag_err["structuredContent"]["diagnostics"]
        .as_array()
        .unwrap();
    assert!(
        diags
            .iter()
            .any(|d| d["code"] == "missing_image" && d["severity"] == "error"),
        "expected missing_image error in diagnostics: {diags:?}"
    );

    let bad_export = client.call_tool(
        "export_pdf",
        json!({ "target": "contest", "id": "regional-2026" }),
    );
    assert_eq!(bad_export["isError"], true);
    assert!(!dir.path().join("build/regional-2026.pdf").exists());

    let blocked_freeze = client.call_tool("freeze_contest", json!({ "id": "regional-2026" }));
    assert_eq!(blocked_freeze["isError"], true);
    assert_eq!(blocked_freeze["structuredContent"]["frozen"], false);
    assert!(!dir.path().join("contests/regional-2026/snapshot").exists());

    // 8. Fix the missing image -> alpha still has an unverified `solutions/std.cpp`, so freeze_contest rejects!
    fs::create_dir_all(dir.path().join("problems/alpha/assets")).unwrap();
    fs::write(dir.path().join("problems/alpha/assets/fig.png"), TINY_PNG).unwrap();

    let unverified_freeze = client.call_tool("freeze_contest", json!({ "id": "regional-2026" }));
    assert_eq!(unverified_freeze["isError"], true);
    assert_eq!(unverified_freeze["structuredContent"]["frozen"], false);
    assert!(
        unverified_freeze["structuredContent"]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "package_unverified"),
        "expected package_unverified: {unverified_freeze}"
    );

    // Seed a fresh strict-verified report for alpha in contest `regional-2026` -> freeze_contest succeeds even though beta lacks editorial (warning only)!
    seed_verified_report_in(dir.path(), "alpha", Some("regional-2026"));

    let frozen = client.call_tool("freeze_contest", json!({ "id": "regional-2026" }));
    assert_ne!(frozen["isError"], true, "freeze failed: {frozen}");
    assert_eq!(frozen["structuredContent"]["frozen"], true);
    let outputs = frozen["structuredContent"]["outputs"].as_array().unwrap();
    assert_eq!(outputs.len(), 2); // statements PDF + editorial PDF (alpha has editorial)
    assert!(
        dir.path()
            .join("contests/regional-2026/snapshot/regional-2026.pdf")
            .is_file()
    );
    assert!(
        dir.path()
            .join("contests/regional-2026/snapshot/regional-2026-editorial.pdf")
            .is_file()
    );
    // Beta has no editorial, so a non-blocking warning should be reported.
    let freeze_diags = frozen["structuredContent"]["diagnostics"]
        .as_array()
        .unwrap();
    assert!(
        freeze_diags
            .iter()
            .any(|d| d["code"] == "missing_editorial" && d["severity"] == "warning"),
        "expected missing_editorial warning: {freeze_diags:?}"
    );

    // 9. Frozen contest refuses all mutations (compose, override, export into contest dir, re-freeze).
    let frozen_compose = client.call_tool(
        "compose_contest",
        json!({ "id": "regional-2026", "problems": ["alpha"] }),
    );
    assert_eq!(err_code(&frozen_compose), "contest_frozen");

    let frozen_override = client.call_tool(
        "set_override",
        json!({ "contest": "regional-2026", "label": "A", "fields": { "title": "Nope" } }),
    );
    assert_eq!(err_code(&frozen_override), "contest_frozen");

    let frozen_export = client.call_tool(
        "export_pdf",
        json!({
            "target": "contest",
            "id": "regional-2026",
            "output": "contests/regional-2026/snapshot/tamper.pdf"
        }),
    );
    assert_eq!(err_code(&frozen_export), "contest_frozen");

    let refreeze = client.call_tool("freeze_contest", json!({ "id": "regional-2026" }));
    assert_eq!(err_code(&refreeze), "already_frozen");

    // 10. Read tools still work on frozen contest (render_page_png + get_contest), and
    //     invalid page / path traversal on export_pdf are properly rejected.
    let png = client.call_tool(
        "render_page_png",
        json!({ "target": "contest", "id": "regional-2026", "page": 1 }),
    );
    assert_ne!(png["isError"], true);
    assert_eq!(png["content"][0]["mimeType"], "image/png");

    let bad_page = client.call_tool(
        "render_page_png",
        json!({ "target": "contest", "id": "regional-2026", "page": 999 }),
    );
    assert_eq!(err_code(&bad_page), "no_such_page");

    let escape_pdf = client.call_tool(
        "export_pdf",
        json!({ "target": "problem", "id": "alpha", "output": "../escape.pdf" }),
    );
    assert_eq!(err_code(&escape_pdf), "path_escape");

    let gc_frozen = client.call_tool("get_contest", json!({ "id": "regional-2026" }));
    assert_eq!(gc_frozen["structuredContent"]["frozen"], true);

    // 11. Editorial check reports non-blocking missing_editorial warning (`isError: false`).
    let ed_diag = client.call_tool(
        "compile_and_diagnose",
        json!({ "target": "problem", "id": "beta", "book": "editorial" }),
    );
    assert_ne!(ed_diag["isError"], true);
    assert!(
        ed_diag["structuredContent"]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "missing_editorial" && d["severity"] == "warning")
    );
}

#[test]
fn read_only_mode_allows_all_read_tools_and_blocks_all_five_write_tools() {
    let dir = setup_workspace();
    // Create a contest and seed verified report for alpha before launching read-only MCP.
    {
        let ws = xcpc_storage::Workspace::open(dir.path(), false).unwrap();
        ws.compose_contest("c1", &["alpha".into()], None).unwrap();
    }
    seed_verified_report(dir.path(), "alpha");

    let mut client = McpClient::spawn(dir.path(), true);

    // All read tools (including inspect_package & inspect_test_case) succeed under --read-only.
    assert_ne!(
        client.call_tool("search_problems", json!({}))["isError"],
        true
    );
    assert_ne!(
        client.call_tool("get_problem", json!({ "id": "alpha" }))["isError"],
        true
    );
    assert_ne!(
        client.call_tool("get_contest", json!({ "id": "c1" }))["isError"],
        true
    );
    assert_ne!(
        client.call_tool(
            "compile_and_diagnose",
            json!({ "target": "problem", "id": "alpha" })
        )["isError"],
        true
    );
    assert_ne!(
        client.call_tool(
            "render_page_png",
            json!({ "target": "problem", "id": "alpha", "page": 1 })
        )["isError"],
        true
    );
    assert_ne!(
        client.call_tool("inspect_package", json!({ "id": "alpha" }))["isError"],
        true
    );
    assert_ne!(
        client.call_tool("inspect_test_case", json!({ "id": "alpha", "test": 1 }))["isError"],
        true
    );

    // All 5 write tools are refused with code "read_only".
    let w1 = client.call_tool("export_pdf", json!({ "target": "problem", "id": "alpha" }));
    assert_eq!(err_code(&w1), "read_only");

    let w2 = client.call_tool(
        "write_problem",
        json!({ "id": "alpha", "files": { "statement.md": "hack" } }),
    );
    assert_eq!(err_code(&w2), "read_only");

    let w3 = client.call_tool(
        "compose_contest",
        json!({ "id": "c1", "problems": ["alpha", "beta"] }),
    );
    assert_eq!(err_code(&w3), "read_only");

    let w4 = client.call_tool(
        "set_override",
        json!({ "contest": "c1", "label": "A", "fields": { "title": "Hack" } }),
    );
    assert_eq!(err_code(&w4), "read_only");

    let w5 = client.call_tool("freeze_contest", json!({ "id": "c1" }));
    assert_eq!(err_code(&w5), "read_only");

    let w6 = client.call_tool("add_template", json!({ "preset": "minimal" }));
    assert_eq!(err_code(&w6), "read_only");

    let w7 = client.call_tool(
        "duplicate_problem",
        json!({ "source_id": "alpha", "new_id": "alpha-ro" }),
    );
    assert_eq!(err_code(&w7), "read_only");

    let w8 = client.call_tool("archive_contest", json!({ "id": "c1" }));
    assert_eq!(err_code(&w8), "read_only");

    let w9 = client.call_tool("unarchive_contest", json!({ "id": "c1" }));
    assert_eq!(err_code(&w9), "read_only");

    let w10 = client.call_tool("init_package", json!({ "id": "alpha" }));
    assert_eq!(err_code(&w10), "read_only");

    let w11 = client.call_tool("build_package", json!({ "id": "alpha", "mode": "debug" }));
    assert_eq!(err_code(&w11), "read_only");

    let w12 = client.call_tool(
        "stress_package",
        json!({ "id": "alpha", "gen": "gen_random", "args": "-n 5 {i}" }),
    );
    assert_eq!(err_code(&w12), "read_only");

    let w13 = client.call_tool(
        "import_polygon",
        json!({ "zip_path": "/tmp/nonexistent.zip" }),
    );
    assert_eq!(err_code(&w13), "read_only");

    let w14 = client.call_tool(
        "export_oj_package",
        json!({ "format": "domjudge", "target": "problem", "id": "alpha" }),
    );
    assert_eq!(err_code(&w14), "read_only");
}

#[test]
fn template_tools_list_presets_install_and_set_local_options() {
    let dir = setup_workspace();
    let mut client = McpClient::spawn(dir.path(), false);
    client.request("initialize", json!({ "protocolVersion": "2025-11-25" }));

    let listed = client.call_tool("list_templates", json!({}));
    assert_ne!(listed["isError"], true);
    assert_eq!(
        listed["structuredContent"]["presets"]
            .as_array()
            .unwrap()
            .len(),
        5
    );

    let added = client.call_tool(
        "add_template",
        json!({ "preset": "minimal", "name": "custom-min" }),
    );
    assert_ne!(added["isError"], true);
    assert_eq!(
        added["structuredContent"]["path"],
        "templates/custom-min.typ"
    );
    assert!(dir.path().join("templates/custom-min.typ").is_file());

    // Duplicate add_template returns conflict.
    let dup = client.call_tool(
        "add_template",
        json!({ "preset": "minimal", "name": "custom-min" }),
    );
    assert_eq!(err_code(&dup), "conflict");

    // set_template_options supports writing to `"local"` namespace on a contest.
    let _ = client.call_tool(
        "compose_contest",
        json!({ "id": "c-local", "problems": ["alpha"], "name": "Local Round" }),
    );
    let set_local = client.call_tool(
        "set_template_options",
        json!({
            "scope": "contest",
            "id": "c-local",
            "options": { "local": { "cover": "on" } }
        }),
    );
    assert_ne!(set_local["isError"], true);
    assert_eq!(
        set_local["structuredContent"]["meta"]["template-options"]["local"]["cover"],
        "on"
    );
}

#[test]
fn duplicate_problem_and_archive_contest_mcp_tools() {
    let dir = setup_workspace();
    let mut client = McpClient::spawn(dir.path(), false);
    client.request("initialize", json!({ "protocolVersion": "2025-11-25" }));

    // 1. duplicate_problem copies problem and updates title.
    let dup = client.call_tool(
        "duplicate_problem",
        json!({ "source_id": "alpha", "new_id": "alpha-copy", "title": "Alpha Copy" }),
    );
    assert_ne!(dup["isError"], true, "duplicate failed: {dup}");
    assert_eq!(dup["structuredContent"]["id"], "alpha-copy");
    assert_eq!(dup["structuredContent"]["title"], "Alpha Copy");
    assert_eq!(dup["structuredContent"]["path"], "problems/alpha-copy");
    assert_eq!(dup["structuredContent"]["samples"], 1);

    let dup_conflict = client.call_tool(
        "duplicate_problem",
        json!({ "source_id": "alpha", "new_id": "alpha-copy" }),
    );
    assert_eq!(err_code(&dup_conflict), "conflict");

    // 2. Compose contest -> archive -> get_contest shows archived: true -> write blocked.
    let _ = client.call_tool(
        "compose_contest",
        json!({ "id": "arch-cup", "problems": ["alpha"], "name": "Arch Cup" }),
    );
    let arch = client.call_tool("archive_contest", json!({ "id": "arch-cup" }));
    assert_ne!(arch["isError"], true);
    assert_eq!(arch["structuredContent"]["archived"], true);
    assert_eq!(arch["structuredContent"]["frozen"], false);

    let detail = client.call_tool("get_contest", json!({ "id": "arch-cup" }));
    assert_eq!(detail["structuredContent"]["archived"], true);
    let list = client.call_tool("get_contest", json!({}));
    assert_eq!(list["structuredContent"]["contests"][0]["archived"], true);

    let blocked = client.call_tool(
        "compose_contest",
        json!({ "id": "arch-cup", "problems": ["alpha", "alpha-copy"] }),
    );
    assert_eq!(err_code(&blocked), "contest_archived");

    // 3. unarchive_contest restores editability.
    let unarch = client.call_tool("unarchive_contest", json!({ "id": "arch-cup" }));
    assert_ne!(unarch["isError"], true);
    assert_eq!(unarch["structuredContent"]["archived"], false);

    let ok_compose = client.call_tool(
        "compose_contest",
        json!({ "id": "arch-cup", "problems": ["alpha", "alpha-copy"] }),
    );
    assert_ne!(ok_compose["isError"], true);
}

fn seed_verified_report(ws_root: &std::path::Path, slug: &str) {
    seed_verified_report_in(ws_root, slug, None);
}

fn seed_verified_report_in(ws_root: &std::path::Path, slug: &str, contest: Option<&str>) {
    let ws = xcpc_storage::Workspace::open(ws_root, false).unwrap();
    let scope = xcpc_judge::resolve_package_scope(&ws, slug, contest).unwrap();
    let hash = xcpc_judge::inspect_package_in(&ws, slug, contest)
        .unwrap()
        .package_hash;
    let path = scope.build_dir.join("verified_report.json");
    let tests_dir = scope.build_dir.join("tests");
    fs::create_dir_all(&tests_dir).unwrap();
    let sample = b"1 2\n";
    fs::write(tests_dir.join("001.in"), sample).unwrap();
    let report = xcpc_judge::BuildReport {
        problem_id: slug.to_owned(),
        package_hash: hash,
        mode: xcpc_judge::BuildMode::Verify,
        verified: true,
        ok: true,
        subset: false,
        built_at_epoch_secs: 1_700_000_000,
        compiler: None,
        checker: "wcmp".to_owned(),
        interactive: false,
        grader: None,
        sample_grader: None,
        grader_headers: Vec::new(),
        runs: 1,
        subtasks: Vec::new(),
        total_score: None,
        compile_failures: Vec::new(),
        dirty_inputs: Vec::new(),
        self_tests: Vec::new(),
        tests: Vec::new(),
        test_outputs: vec![xcpc_judge::TestOutputEntry {
            relative_name: "001.in".to_owned(),
            size_bytes: sample.len() as u64,
            sha256: xcpc_storage::content_hash(sample),
        }],
        compiled_deps: Some(Vec::new()),
        solutions: Vec::new(),
        matrix: Vec::new(),
        gates: Vec::new(),
        safety_margin: xcpc_judge::SafetyMargin::default(),
        diagnostics: Vec::new(),
        repro_commands: Vec::new(),
        next_steps: Vec::new(),
    };
    fs::write(&path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
}

#[test]
fn package_mcp_tools_inspect_init_build_stress_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("sum", "Sum").unwrap();
    fs::write(
        dir.path().join("problems/sum/statement.md"),
        "Compute $a + b$.\n\n## Input\n\nTwo integers.\n\n## Output\n\nSum.\n",
    )
    .unwrap();
    fs::write(dir.path().join("problems/sum/samples/01.in"), "1 2\n").unwrap();
    fs::write(dir.path().join("problems/sum/samples/01.ans"), "3\n").unwrap();

    let mut client = McpClient::spawn(dir.path(), false);

    // 1. inspect_package on pure publishing problem -> has_package=false, freshness=not_a_package.
    let insp0 = client.call_tool("inspect_package", json!({ "id": "sum" }));
    assert_ne!(insp0["isError"], true, "{insp0}");
    assert_eq!(insp0["structuredContent"]["has_package"], false);
    assert_eq!(
        insp0["structuredContent"]["freshness"]["status"],
        "not_a_package"
    );

    // 2. init_package scaffolds files and updates problem.toml.
    let init = client.call_tool("init_package", json!({ "id": "sum" }));
    assert_ne!(init["isError"], true, "{init}");
    assert_eq!(init["structuredContent"]["updated_problem_toml"], true);

    // 3. inspect_test_case safely previews sample 1 (by index and by name).
    let tc = client.call_tool(
        "inspect_test_case",
        json!({ "id": "sum", "test": "sample-01", "head_lines": 5, "tail_lines": 5 }),
    );
    assert_ne!(tc["isError"], true, "{tc}");
    assert_eq!(tc["structuredContent"]["available_on_disk"], true);
    assert_eq!(tc["structuredContent"]["head"], "1 2");

    // 4. build_package(mode: "debug") with subset runs cleanly without issuing verified=true.
    let dbg = client.call_tool(
        "build_package",
        json!({ "id": "sum", "mode": "debug", "tests": ["sample-01"], "solutions": ["std"] }),
    );
    assert_ne!(dbg["isError"], true, "{dbg}");
    assert_eq!(dbg["structuredContent"]["ok"], true);
    assert_eq!(dbg["structuredContent"]["verified"], false);
    assert_eq!(dbg["structuredContent"]["subset"], true);

    // 5. build_package(mode: "verify") issues verified=true and makes inspect_package report verified_fresh.
    let ver = client.call_tool("build_package", json!({ "id": "sum", "mode": "verify" }));
    assert_ne!(ver["isError"], true, "{ver}");
    assert_eq!(ver["structuredContent"]["ok"], true);
    assert_eq!(ver["structuredContent"]["verified"], true);

    let insp1 = client.call_tool("inspect_package", json!({ "id": "sum" }));
    assert_eq!(
        insp1["structuredContent"]["freshness"]["status"],
        "verified_fresh"
    );

    // 6. Add a wrong solution via write_problem and run stress_package -> finds counterexample.
    let wp = client.call_tool(
        "write_problem",
        json!({
            "id": "sum",
            "files": {
                "solutions/wa.cpp": "#include <iostream>\nint main(){ long long a,b; std::cin>>a>>b; std::cout<<(a-b)<<'\\n'; }\n"
            }
        }),
    );
    assert_ne!(wp["isError"], true, "{wp}");

    let stress = client.call_tool(
        "stress_package",
        json!({
            "id": "sum",
            "gen": "gen_random",
            "args": "-n 10 {i}",
            "solutions": ["wa"],
            "max_iter": 10,
            "timeout": 15
        }),
    );
    assert_ne!(stress["isError"], true, "{stress}");
    assert_eq!(stress["structuredContent"]["found_counterexample"], true);
    assert_eq!(stress["structuredContent"]["failing_solution"], "wa");
    assert_eq!(
        stress["structuredContent"]["saved_test_path"],
        "tests/stress-1.in"
    );
    assert!(dir.path().join("problems/sum/tests/stress-1.in").is_file());
}

fn build_mcp_polygon_zip(zip_path: &Path, short_name: &str) {
    let file = fs::File::create(zip_path).unwrap();
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let problem_xml = format!(
        r#"<?xml version="1.0" encoding="utf-8" standalone="no"?>
<problem short-name="{short_name}" revision="1">
  <names>
    <name language="english" value="MCP Polygon Sum"/>
  </names>
  <judging cpu-name="Intel" cpu-speed="3600" input-file="" output-file="">
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <test-count>2</test-count>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true"/>
        <test method="manual"/>
      </tests>
    </testset>
  </judging>
  <files>
    <executables/>
  </files>
  <assets>
    <checker name="std::ncmp.cpp" type="testlib"/>
    <validators>
      <validator>
        <source path="files/validator.cpp" type="cpp.g++17"/>
        <testset>
          <tests>
            <test verdict="valid"/>
            <test verdict="invalid"/>
          </tests>
        </testset>
      </validator>
    </validators>
    <solutions>
      <solution tag="main">
        <source path="solutions/std.cpp" type="cpp.g++17"/>
      </solution>
    </solutions>
  </assets>
</problem>
"#
    );

    let entries: &[(&str, &str)] = &[
        ("problem.xml", &problem_xml),
        ("statement-sections/english/name.tex", "MCP Polygon Sum\n"),
        (
            "statement-sections/english/legend.tex",
            "Compute $a + b$.\n",
        ),
        (
            "statement-sections/english/input.tex",
            "Two integers $a$ and $b$.\n",
        ),
        ("statement-sections/english/output.tex", "Print $a + b$.\n"),
        ("tests/01", "4 5\n"),
        ("tests/01.a", "9\n"),
        ("tests/02", "100 200\n"),
        ("tests/02.a", "300\n"),
        ("files/tests/validator-tests/01", "4 5\n"),
        ("files/tests/validator-tests/02", "-4 5\n"),
        (
            "files/validator.cpp",
            r#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(0, 1000000000, "a");
    inf.readSpace();
    inf.readInt(0, 1000000000, "b");
    inf.readEoln();
    inf.readEof();
    return 0;
}
"#,
        ),
        (
            "solutions/std.cpp",
            r#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b) << '\n';
    return 0;
}
"#,
        ),
    ];

    for (name, content) in entries {
        zw.start_file(*name, opts).unwrap();
        zw.write_all(content.as_bytes()).unwrap();
    }
    zw.finish().unwrap();
}

#[test]
fn polygon_import_and_oj_export_mcp_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    xcpc_storage::init_workspace(dir.path()).unwrap();

    let external_dir = tempfile::tempdir().unwrap();
    let poly_zip = external_dir.path().join("mcp-poly.zip");
    build_mcp_polygon_zip(&poly_zip, "mcp-poly");

    let mut client = McpClient::spawn(dir.path(), false);

    // 1. Non-.zip paths are rejected BEFORE opening (security boundary §7.3).
    for bad in [
        "/etc/passwd",
        "not-a-zip.txt",
        "/tmp/fake.tar.gz",
        "dir.zip/",
    ] {
        let res = client.call_tool("import_polygon", json!({ "zip_path": bad }));
        assert_eq!(err_code(&res), "invalid_arguments", "path={bad}");
    }

    // 2. Valid local absolute `.zip` import with optional `id` override succeeds.
    let imp = client.call_tool(
        "import_polygon",
        json!({ "zip_path": poly_zip.to_str().unwrap(), "id": "poly-a" }),
    );
    assert_ne!(imp["isError"], true, "{imp}");
    assert_eq!(imp["structuredContent"]["ok"], true);
    assert_eq!(imp["structuredContent"]["kind"], "problem");
    assert_eq!(imp["structuredContent"]["problems"][0]["id"], "poly-a");

    // 3. Slug conflict is rejected with `target_exists`.
    let conflict = client.call_tool(
        "import_polygon",
        json!({ "zip_path": poly_zip.to_str().unwrap(), "id": "poly-a" }),
    );
    assert_eq!(err_code(&conflict), "target_exists");

    // 4. `export_oj_package` before strict verify is rejected with `not_verified`.
    let unverified = client.call_tool(
        "export_oj_package",
        json!({ "format": "domjudge", "target": "problem", "id": "poly-a" }),
    );
    assert_eq!(err_code(&unverified), "not_verified");

    // 5. Path escape in `export_oj_package` is rejected with `path_escape`.
    for bad_out in ["../escape.zip", "/tmp/escape.zip"] {
        let esc = client.call_tool(
            "export_oj_package",
            json!({
                "format": "domjudge",
                "target": "problem",
                "id": "poly-a",
                "output": bad_out,
            }),
        );
        assert_eq!(err_code(&esc), "path_escape", "output={bad_out}");
    }

    // 6. Strict verify via `build_package`, then export both DOMjudge and Hydro packages.
    let ver = client.call_tool("build_package", json!({ "id": "poly-a", "mode": "verify" }));
    assert_ne!(ver["isError"], true, "{ver}");
    assert_eq!(ver["structuredContent"]["verified"], true);

    let dj = client.call_tool(
        "export_oj_package",
        json!({ "format": "domjudge", "target": "problem", "id": "poly-a" }),
    );
    assert_ne!(dj["isError"], true, "{dj}");
    assert_eq!(dj["structuredContent"]["ok"], true);
    assert_eq!(dj["structuredContent"]["format"], "domjudge");
    let dj_path = dj["structuredContent"]["artifacts"][0]["zip_path"]
        .as_str()
        .unwrap();
    assert!(Path::new(dj_path).is_file());
    assert!(dir.path().join("build/poly-a-domjudge.zip").is_file());

    let hydro = client.call_tool(
        "export_oj_package",
        json!({
            "format": "hydro",
            "target": "problem",
            "id": "poly-a",
            "output": "build/custom-hydro.zip",
        }),
    );
    assert_ne!(hydro["isError"], true, "{hydro}");
    assert_eq!(hydro["structuredContent"]["ok"], true);
    assert_eq!(hydro["structuredContent"]["format"], "hydro");
    assert!(dir.path().join("build/custom-hydro.zip").is_file());
    {
        let mut archive = zip::ZipArchive::new(
            fs::File::open(dir.path().join("build/custom-hydro.zip")).unwrap(),
        )
        .unwrap();
        assert!(archive.by_name("problem.yaml").is_ok());
        assert!(archive.by_name("testdata/config.yaml").is_ok());
    }
}

#[test]
fn mcp_groups_search_batch_update_delete_and_read_only() {
    let dir = setup_workspace();
    let mut client = McpClient::spawn(dir.path(), false);

    // 1. `manage_groups`: create, list, reorder, rename, delete.
    let g1 = client.call_tool(
        "manage_groups",
        json!({ "action": "create", "name": "省赛候选" }),
    );
    assert_ne!(g1["isError"], true, "{g1}");
    assert_eq!(g1["structuredContent"]["name"], "省赛候选");

    let g2 = client.call_tool(
        "manage_groups",
        json!({ "action": "create", "name": "校赛备选" }),
    );
    assert_ne!(g2["isError"], true, "{g2}");

    let reo = client.call_tool(
        "manage_groups",
        json!({ "action": "reorder", "order": ["校赛备选", "省赛候选"] }),
    );
    assert_ne!(reo["isError"], true, "{reo}");
    assert_eq!(
        reo["structuredContent"]["groups"],
        json!(["校赛备选", "省赛候选"])
    );

    // 2. `batch_update_problems`: set group, tags, difficulty.
    let upd = client.call_tool(
        "batch_update_problems",
        json!({
            "ids": ["alpha"],
            "group": "省赛候选",
            "tags_add": ["dp"],
            "tags_remove": ["math"],
            "difficulty": 3,
        }),
    );
    assert_ne!(upd["isError"], true, "{upd}");
    assert_eq!(upd["structuredContent"]["succeeded"], 1);

    // 3. `search_problems`: group, ungrouped, and conflict error.
    let sg = client.call_tool("search_problems", json!({ "group": "省赛候选" }));
    assert_ne!(sg["isError"], true, "{sg}");
    let sg_list = sg["structuredContent"]["problems"].as_array().unwrap();
    assert_eq!(sg_list.len(), 1);
    assert_eq!(sg_list[0]["id"], "alpha");

    let su = client.call_tool("search_problems", json!({ "ungrouped": true }));
    assert_ne!(su["isError"], true, "{su}");
    let su_ids: Vec<&str> = su["structuredContent"]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert!(!su_ids.contains(&"alpha"));
    assert!(su_ids.contains(&"beta"));

    let conflict = client.call_tool(
        "search_problems",
        json!({ "group": "省赛候选", "ungrouped": true }),
    );
    assert_eq!(err_code(&conflict), "invalid_arguments");

    // Rename and delete group.
    let ren = client.call_tool(
        "manage_groups",
        json!({ "action": "rename", "name": "省赛候选", "new_name": "省赛正选" }),
    );
    assert_ne!(ren["isError"], true, "{ren}");
    assert_eq!(ren["structuredContent"]["updated_problems"], 1);

    let del_g = client.call_tool(
        "manage_groups",
        json!({ "action": "delete", "name": "省赛正选" }),
    );
    assert_ne!(del_g["isError"], true, "{del_g}");
    assert_eq!(del_g["structuredContent"]["ungrouped_problems"], 1);

    // Clear difficulty with null; out-of-range levels are rejected.
    let bad = client.call_tool(
        "batch_update_problems",
        json!({ "ids": ["alpha"], "difficulty": 6 }),
    );
    assert_eq!(bad["isError"], true, "{bad}");
    let clr = client.call_tool(
        "batch_update_problems",
        json!({ "ids": ["alpha"], "difficulty": null }),
    );
    assert_ne!(clr["isError"], true, "{clr}");
    assert_eq!(clr["structuredContent"]["succeeded"], 1);

    // 4. `batch_delete_problems`: enforces `problem_referenced` guard for unfrozen contest.
    let comp = client.call_tool(
        "compose_contest",
        json!({ "id": "c-guard", "problems": ["alpha"] }),
    );
    assert_ne!(comp["isError"], true, "{comp}");

    let bdel = client.call_tool("batch_delete_problems", json!({ "ids": ["alpha", "beta"] }));
    assert_ne!(bdel["isError"], true, "{bdel}");
    assert_eq!(bdel["structuredContent"]["succeeded"], 1);
    assert_eq!(bdel["structuredContent"]["skipped"], 1);
    assert_eq!(
        bdel["structuredContent"]["items"][0]["code"],
        "problem_referenced"
    );
    assert_eq!(
        bdel["structuredContent"]["items"][0]["referencing_contests"],
        json!(["c-guard"])
    );
    assert!(dir.path().join("problems/alpha").is_dir());
    assert!(!dir.path().join("problems/beta").exists());

    // 5. Read-only mode: allows `manage_groups(list)` & `search_problems`, blocks mutations.
    let mut ro = McpClient::spawn(dir.path(), true);
    let ro_list = ro.call_tool("manage_groups", json!({ "action": "list" }));
    assert_ne!(ro_list["isError"], true, "{ro_list}");

    for (tool, args) in [
        ("manage_groups", json!({ "action": "create", "name": "ro" })),
        (
            "manage_groups",
            json!({ "action": "rename", "name": "校赛备选", "new_name": "x" }),
        ),
        (
            "manage_groups",
            json!({ "action": "delete", "name": "校赛备选" }),
        ),
        (
            "manage_groups",
            json!({ "action": "reorder", "order": ["校赛备选"] }),
        ),
        (
            "batch_update_problems",
            json!({ "ids": ["alpha"], "difficulty": 1 }),
        ),
        ("batch_delete_problems", json!({ "ids": ["alpha"] })),
        (
            "export_oj_package",
            json!({ "format": "domjudge", "target": "problems", "ids": ["alpha"] }),
        ),
    ] {
        let res = ro.call_tool(tool, args);
        assert_eq!(err_code(&res), "read_only", "tool={tool}");
    }
}

#[test]
fn mcp_import_polygon_group_and_batch_export_oj_packages() {
    let dir = setup_workspace();
    let external_dir = tempfile::tempdir().unwrap();
    let poly_zip = external_dir.path().join("mcp-poly-batch.zip");
    build_mcp_polygon_zip(&poly_zip, "mcp-poly-batch");

    let mut client = McpClient::spawn(dir.path(), false);

    // 1. `import_polygon` with `group` and `no_auto_group`.
    let imp = client.call_tool(
        "import_polygon",
        json!({
            "zip_path": poly_zip.to_str().unwrap(),
            "id": "poly-b",
            "group": "MCP分组",
            "no_auto_group": true,
        }),
    );
    assert_ne!(imp["isError"], true, "{imp}");
    assert_eq!(imp["structuredContent"]["group"], "MCP分组");

    // Verify `poly-b`.
    let ver = client.call_tool("build_package", json!({ "id": "poly-b", "mode": "verify" }));
    assert_ne!(ver["isError"], true, "{ver}");
    assert_eq!(ver["structuredContent"]["verified"], true);

    // 2. `export_oj_package` with `target: "problems"` confines output to `build/`.
    for bad_out in ["../escape-dir", "problems/evil-dir", "/tmp/evil-dir"] {
        let esc = client.call_tool(
            "export_oj_package",
            json!({
                "format": "domjudge",
                "target": "problems",
                "ids": ["poly-b"],
                "output": bad_out,
            }),
        );
        assert_eq!(err_code(&esc), "path_escape", "output={bad_out}");
    }

    let be = client.call_tool(
        "export_oj_package",
        json!({
            "format": "hydro",
            "target": "problems",
            "ids": ["poly-b", "alpha"],
            "output": "build/mcp-batch-hydro",
        }),
    );
    assert_ne!(be["isError"], true, "{be}");
    assert_eq!(be["structuredContent"]["ok"], true);
    assert_eq!(be["structuredContent"]["exported"], 1);
    assert_eq!(be["structuredContent"]["skipped"], 1);
    assert!(
        dir.path()
            .join("build/mcp-batch-hydro/poly-b.zip")
            .is_file()
    );
}

#[test]
fn mcp_package_phase_3c_interactive_subtasks_and_runs() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("guess", "Guess").unwrap();

    let mut client = McpClient::spawn(dir.path(), false);

    // 1. init_package with interactive + runs + subtasks.
    let init = client.call_tool(
        "init_package",
        json!({
            "id": "guess",
            "interactive": true,
            "runs": 2,
            "subtasks": true,
        }),
    );
    assert_ne!(init["isError"], true, "{init}");
    assert_eq!(init["structuredContent"]["ok"], true);
    assert!(dir.path().join("problems/guess/interactor.cpp").is_file());

    // 2. inspect_package exposes interactive, runs, subtasks, total_score, files.interactor.
    let insp = client.call_tool("inspect_package", json!({ "id": "guess" }));
    assert_ne!(insp["isError"], true, "{insp}");
    let sc = &insp["structuredContent"];
    assert_eq!(sc["interactive"], true);
    assert_eq!(sc["runs"], 2);
    assert_eq!(sc["total_score"], 100);
    assert!(sc["subtasks"].as_array().unwrap().len() >= 2);
    assert_eq!(sc["files"]["interactor"], "interactor.cpp");

    // 3. Single-run interactive + subtasks package for build_package & stress_package transcript checks.
    ws.create_problem("inter-mcp", "Inter MCP").unwrap();
    let init2 = client.call_tool(
        "init_package",
        json!({
            "id": "inter-mcp",
            "interactive": true,
            "subtasks": true,
        }),
    );
    assert_ne!(init2["isError"], true, "{init2}");

    fs::write(
        dir.path().join("problems/inter-mcp/solutions/wa.cpp"),
        "#include <iostream>\nint main(){ int x; if (std::cin >> x) std::cout << -1 << std::endl; return 0; }\n",
    )
    .unwrap();
    let mut meta = ws.load_problem("inter-mcp").unwrap().meta;
    meta.solutions.insert(
        "wa".to_owned(),
        xcpc_domain::SolutionSpec {
            main: None,
            expect: Some(xcpc_domain::ExpectVerdict::Single("WA".to_owned())),
            tags: None,
            score: Some(xcpc_domain::ScoreExpect::Exact(0)),
            subtasks: std::collections::BTreeMap::new(),
        },
    );
    ws.save_problem_meta("inter-mcp", &meta).unwrap();

    let built = client.call_tool(
        "build_package",
        json!({ "id": "inter-mcp", "mode": "debug" }),
    );
    assert_ne!(built["isError"], true, "{built}");
    let bsc = &built["structuredContent"];
    assert_eq!(bsc["interactive"], true);
    assert_eq!(bsc["runs"], 1);
    assert_eq!(bsc["total_score"], 100);
    assert!(!bsc["subtasks"].as_array().unwrap().is_empty());
    let sols = bsc["solutions"].as_array().unwrap();
    let std_sol = sols.iter().find(|s| s["name"] == "std").unwrap();
    assert_eq!(std_sol["total_score"], 100.0);
    let wa_cell = bsc["matrix"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["solution"] == "wa")
        .unwrap();
    assert!(wa_cell["transcript"].is_object(), "{wa_cell}");

    let stress = client.call_tool(
        "stress_package",
        json!({
            "id": "inter-mcp",
            "gen": "gen_random",
            "args": "{i}",
            "solutions": ["wa"],
            "max_iter": 5,
        }),
    );
    assert_ne!(stress["isError"], true, "{stress}");
    let ssc = &stress["structuredContent"];
    assert_eq!(ssc["found_counterexample"], true);
    assert!(ssc["transcript"].is_object(), "{ssc}");
}

#[test]
fn mcp_phase_3d_sanitize_audit_and_external_solution() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("sum", "Sum").unwrap();
    ws.create_problem("pub-only", "Pub Only").unwrap();

    let mut client = McpClient::spawn(dir.path(), false);

    // Scaffold `sum`, compose contest `c-3d`, and verify `sum`.
    let init = client.call_tool("init_package", json!({ "id": "sum" }));
    assert_ne!(init["isError"], true, "{init}");

    let comp = client.call_tool(
        "compose_contest",
        json!({ "id": "c-3d", "problems": ["sum", "pub-only"] }),
    );
    assert_ne!(comp["isError"], true, "{comp}");

    let ver = client.call_tool("build_package", json!({ "id": "sum", "mode": "verify" }));
    assert_ne!(ver["isError"], true, "{ver}");
    assert_eq!(ver["structuredContent"]["verified"], true);
    let ver_contest = client.call_tool(
        "build_package",
        json!({ "id": "sum", "mode": "verify", "contest": "c-3d" }),
    );
    assert_ne!(ver_contest["isError"], true, "{ver_contest}");
    assert_eq!(ver_contest["structuredContent"]["verified"], true);
    let report_before = fs::read(dir.path().join("build/problems/sum/report.json")).unwrap();

    // 1. `build_package(mode: "sanitize")` runs isolated ASan/UBSan check without touching report.json.
    let san = client.call_tool("build_package", json!({ "id": "sum", "mode": "sanitize" }));
    let san_sc = &san["structuredContent"];
    let san_status = san_sc["status"].as_str().unwrap();
    assert!(
        matches!(san_status, "passed" | "unsupported"),
        "unexpected sanitizer result: {san}"
    );
    if san_status == "passed" {
        assert_ne!(san["isError"], true, "{san}");
        assert_eq!(san_sc["ok"], true);
    }
    assert!(
        dir.path()
            .join("build/problems/sum/sanitizer-report.json")
            .is_file()
    );
    assert_eq!(
        report_before,
        fs::read(dir.path().join("build/problems/sum/report.json")).unwrap()
    );

    // 2. `audit_contest` (allowed under --read-only, includes xcpc-lint counts).
    let mut ro = McpClient::spawn(dir.path(), true);
    let audit = ro.call_tool("audit_contest", json!({ "id": "c-3d" }));
    assert_ne!(audit["isError"], true, "{audit}");
    let asc = &audit["structuredContent"];
    assert_eq!(asc["ok"], true);
    assert_eq!(asc["contest_id"], "c-3d");
    let rows = asc["problems"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["verification_status"], "fresh");
    if san_status == "passed" {
        assert_eq!(rows[0]["sanitizer_status"], "passed_fresh");
    }
    assert_eq!(rows[1]["verification_status"], "statement_only");
    assert!(
        rows[1]["lint_warning_count"].as_u64().unwrap() >= 1,
        "expected xcpc-lint warning: {rows:?}"
    );

    // Read-only refuses `build_package(mode: "sanitize")`.
    let ro_san = ro.call_tool("build_package", json!({ "id": "sum", "mode": "sanitize" }));
    assert_eq!(err_code(&ro_san), "read_only");

    // 3. `run_external_solution` under --read-only (problem single/multi + contest dir + security checks).
    let ext = tempfile::tempdir().unwrap();
    fs::create_dir_all(ext.path().join("alice")).unwrap();
    fs::create_dir_all(ext.path().join("bob")).unwrap();
    let ac_cpp = ext.path().join("alice/A.cpp");
    let wa_cpp = ext.path().join("bob/sum.cpp");
    fs::write(
        &ac_cpp,
        "#include <iostream>\nint main(){ long long a, b; if (std::cin >> a >> b) std::cout << (a + b) << '\\n'; return 0; }\n",
    )
    .unwrap();
    fs::write(
        &wa_cpp,
        "#include <iostream>\nint main(){ long long a, b; if (std::cin >> a >> b) std::cout << (a + b + 1) << '\\n'; return 0; }\n",
    )
    .unwrap();

    // Problem target with `paths`.
    let ext_prob = ro.call_tool(
        "run_external_solution",
        json!({
            "target": "problem",
            "id": "sum",
            "paths": [ac_cpp.to_str().unwrap(), wa_cpp.to_str().unwrap()],
        }),
    );
    assert_ne!(ext_prob["isError"], true, "{ext_prob}");
    let epsc = &ext_prob["structuredContent"];
    assert_eq!(epsc["ok"], true);
    let p_subs = epsc["submissions"].as_array().unwrap();
    assert_eq!(p_subs.len(), 2);
    assert_eq!(p_subs[0]["verdict"], "AC");
    assert_eq!(p_subs[1]["verdict"], "WA");

    // Contest target with directory.
    let ext_contest = ro.call_tool(
        "run_external_solution",
        json!({
            "target": "contest",
            "id": "c-3d",
            "path": ext.path().to_str().unwrap(),
        }),
    );
    assert_ne!(ext_contest["isError"], true, "{ext_contest}");
    let ecsc = &ext_contest["structuredContent"];
    assert_eq!(ecsc["ok"], true);
    assert_eq!(ecsc["mode"], "multi_tester");
    assert_eq!(ecsc["submissions"].as_array().unwrap().len(), 2);

    // Read-only refuses `auto_build: true`.
    let ro_ab = ro.call_tool(
        "run_external_solution",
        json!({
            "target": "problem",
            "id": "sum",
            "path": ac_cpp.to_str().unwrap(),
            "auto_build": true,
        }),
    );
    assert_eq!(err_code(&ro_ab), "read_only");

    // Reject non-C/C++ source paths.
    let bad_ext = ro.call_tool(
        "run_external_solution",
        json!({
            "target": "problem",
            "id": "sum",
            "path": "/etc/passwd",
        }),
    );
    assert_eq!(err_code(&bad_ext), "invalid_arguments");
}

#[test]
fn mcp_manual_training_log() {
    let dir = setup_workspace();
    let data_dir = tempfile::tempdir().unwrap();

    let mut client = McpClient::spawn_with_data_dir(dir.path(), data_dir.path(), false);

    // 1. Standalone manual log (does not create a library problem).
    let standalone = client.call_tool(
        "log_training_record",
        json!({
            "title": "Luogu P1001",
            "platform": "luogu",
            "difficulty": 2,
            "tags": ["implementation", "math"],
            "status": "ac",
            "at": "2026-11-24T10:00:00Z",
            "note": "warm-up",
        }),
    );
    assert_ne!(standalone["isError"], true, "{standalone}");
    let sc = &standalone["structuredContent"];
    assert_eq!(sc["ok"], true);
    assert!(sc["library_problem_id"].is_null());
    assert_eq!(sc["entry"]["title"], "Luogu P1001");
    assert_eq!(sc["entry"]["platform"], "luogu");
    assert_eq!(sc["entry"]["difficulty"], 2);
    assert_eq!(sc["entry"]["status"], "ac");
    assert_eq!(sc["entry"]["note"], "warm-up");

    // 2. Read-only MCP client blocks `log_training_record`.
    let mut ro = McpClient::spawn_with_data_dir(dir.path(), data_dir.path(), true);
    let ro_log = ro.call_tool(
        "log_training_record",
        json!({ "title": "Blocked", "status": "ac" }),
    );
    assert_eq!(err_code(&ro_log), "read_only");
}

#[test]
fn mcp_functional_grader_init_inspect_build_and_write_problem() {
    let dir = tempfile::tempdir().unwrap();
    xcpc_storage::init_workspace(dir.path()).unwrap();

    let prob = dir.path().join("problems/guess-fn");
    fs::create_dir_all(&prob).unwrap();
    fs::write(
        prob.join("problem.toml"),
        "title = \"Guess Function\"\n\n[limits]\ntime = \"2s\"\nmemory = \"256MB\"\n",
    )
    .unwrap();
    fs::write(
        prob.join("statement.md"),
        "函数式交互。\n\n## 实现细节\n\n实现接口函数。\n",
    )
    .unwrap();

    let mut client = McpClient::spawn(dir.path(), false);

    // 1. `sample_grader: true` without `grader: true` is rejected cleanly.
    let bad_init = client.call_tool(
        "init_package",
        json!({ "id": "guess-fn", "sample_grader": true }),
    );
    assert_eq!(err_code(&bad_init), "invalid_arguments");

    // 2. `init_package` with `grader: true, sample_grader: true` scaffolds `grader/` files.
    let init = client.call_tool(
        "init_package",
        json!({ "id": "guess-fn", "grader": true, "sample_grader": true }),
    );
    assert_ne!(init["isError"], true, "{init}");
    let init_sc = &init["structuredContent"];
    assert_eq!(init_sc["ok"], true);
    let created: Vec<&str> = init_sc["created_files"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(created.contains(&"grader/grader.cpp"), "{created:?}");
    assert!(created.contains(&"grader/sample_grader.cpp"), "{created:?}");
    assert!(created.contains(&"grader/guess_fn.h"), "{created:?}");

    // 3. `inspect_package` surfaces `grader`, `sample_grader`, `grader_headers`.
    let insp = client.call_tool("inspect_package", json!({ "id": "guess-fn" }));
    assert_ne!(insp["isError"], true, "{insp}");
    let insp_sc = &insp["structuredContent"];
    assert_eq!(insp_sc["grader"], "grader/grader.cpp");
    assert_eq!(insp_sc["sample_grader"], "grader/sample_grader.cpp");
    assert_eq!(insp_sc["grader_headers"], json!(["grader/guess_fn.h"]));

    // 4. `build_package` in `verify` mode succeeds and includes `sample_grader_compile` gate.
    let build = client.call_tool(
        "build_package",
        json!({ "id": "guess-fn", "mode": "verify" }),
    );
    assert_ne!(build["isError"], true, "{build}");
    let bsc = &build["structuredContent"];
    assert_eq!(bsc["ok"], true, "{bsc}");
    assert_eq!(bsc["verified"], true, "{bsc}");
    assert_eq!(bsc["grader"], "grader/grader.cpp");
    assert_eq!(bsc["sample_grader"], "grader/sample_grader.cpp");
    assert_eq!(bsc["grader_headers"], json!(["grader/guess_fn.h"]));
    assert!(
        bsc["gates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["id"] == "sample_grader_compile" && g["status"] == "pass"),
        "expected passing sample_grader_compile gate: {bsc}"
    );

    // 5. `write_problem` allows writing whitelisted `grader/` files (`grader.cpp`, `sample_grader.cpp`, `*.h`/`*.hpp`).
    let write_ok = client.call_tool(
        "write_problem",
        json!({
            "id": "guess-fn",
            "files": {
                "grader/extra.hpp": "#pragma once\ninline int extra_helper() { return 42; }\n",
            },
        }),
    );
    assert_ne!(write_ok["isError"], true, "{write_ok}");
    assert!(prob.join("grader/extra.hpp").is_file());

    let insp2 = client.call_tool("inspect_package", json!({ "id": "guess-fn" }));
    assert_eq!(
        insp2["structuredContent"]["grader_headers"],
        json!(["grader/extra.hpp", "grader/guess_fn.h"])
    );

    // 6. `write_problem` rejects path traversal and disallowed files under `grader/`.
    for bad_path in [
        "grader/../escape.h",
        "grader/nested/sub.h",
        "grader/evil.sh",
        "grader/arbitrary.cpp",
        "grader/.hidden.h",
    ] {
        let res = client.call_tool(
            "write_problem",
            json!({
                "id": "guess-fn",
                "files": { bad_path: "// bad\n" },
            }),
        );
        assert_eq!(
            res["isError"], true,
            "expected write_problem to reject {bad_path:?}: {res}"
        );
    }

    // 7. `--read-only` rejects `init_package`, `build_package`, and `write_problem` on `grader/`,
    //    while still allowing `inspect_package`.
    let mut ro = McpClient::spawn(dir.path(), true);
    let ro_insp = ro.call_tool("inspect_package", json!({ "id": "guess-fn" }));
    assert_ne!(ro_insp["isError"], true, "{ro_insp}");
    assert_eq!(ro_insp["structuredContent"]["grader"], "grader/grader.cpp");

    let ro_init = ro.call_tool("init_package", json!({ "id": "guess-fn", "grader": true }));
    assert_eq!(err_code(&ro_init), "read_only");

    let ro_build = ro.call_tool(
        "build_package",
        json!({ "id": "guess-fn", "mode": "verify" }),
    );
    assert_eq!(err_code(&ro_build), "read_only");

    let ro_write = ro.call_tool(
        "write_problem",
        json!({
            "id": "guess-fn",
            "files": { "grader/extra.hpp": "// blocked\n" },
        }),
    );
    assert_eq!(err_code(&ro_write), "read_only");
}

#[test]
fn mcp_guides_resources_init_order_and_write_problem_warnings() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("workspace.toml"), "name = \"Guide Test\"\n").unwrap();

    let mut client = McpClient::spawn(dir.path(), false);

    // 1. `initialize` advertises `resources` capability and includes statement/order instructions.
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0.1" },
        }),
    );
    let init_res = &init["result"];
    assert!(init_res["capabilities"]["resources"].is_object(), "{init}");
    let instr = init_res["instructions"].as_str().unwrap_or("");
    assert!(instr.contains("write_problem"), "{instr}");
    assert!(instr.contains("init_package"), "{instr}");
    assert!(instr.contains("xcpc://guides/statement-format"), "{instr}");
    assert!(instr.contains("xcpc://guides/training-and-vp"), "{instr}");

    // 2. `resources/list` returns the 5 built-in guides and `resources/read` serves them.
    let list = client.request("resources/list", json!({}));
    let resources = list["result"]["resources"].as_array().unwrap();
    let uris: Vec<&str> = resources.iter().filter_map(|r| r["uri"].as_str()).collect();
    assert_eq!(
        uris,
        vec![
            "xcpc://guides/statement-format",
            "xcpc://guides/problem-toml",
            "xcpc://guides/package-workflow",
            "xcpc://guides/contest-and-templates",
            "xcpc://guides/training-and-vp",
        ]
    );

    let read_stmt = client.request(
        "resources/read",
        json!({ "uri": "xcpc://guides/statement-format" }),
    );
    let stmt_text = read_stmt["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(stmt_text.contains("samples/01.in"), "{stmt_text}");

    let read_training = client.request(
        "resources/read",
        json!({ "uri": "xcpc://guides/training-and-vp" }),
    );
    let training_text = read_training["result"]["contents"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        training_text.contains("info_get_vp_detail"),
        "{training_text}"
    );
    assert!(
        training_text.contains("set_training_difficulty"),
        "{training_text}"
    );
    assert!(
        training_text.contains("add_problem_sheet_item"),
        "{training_text}"
    );
    assert!(training_text.contains("bind_practice"), "{training_text}");

    let read_missing = client.request(
        "resources/read",
        json!({ "uri": "xcpc://guides/does-not-exist" }),
    );
    assert_eq!(read_missing["error"]["code"], -32002, "{read_missing}");

    // 3. Calling `init_package` before `write_problem` returns an actionable `not_found` error.
    let early_init = client.call_tool("init_package", json!({ "id": "quantum-prime" }));
    assert_eq!(early_init["isError"], true, "{early_init}");
    assert_eq!(err_code(&early_init), "not_found");
    let err_payload: Value =
        serde_json::from_str(early_init["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(
        err_payload["message"]
            .as_str()
            .unwrap()
            .contains("write_problem"),
        "{err_payload}"
    );

    // 4. `write_problem` with H1 heading and inline sample block returns inline `warnings`.
    let bad_write = client.call_tool(
        "write_problem",
        json!({
            "id": "quantum-prime",
            "files": {
                "problem.toml": "title = \"量子素数判定\"\n\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n",
                "statement.md": "# 量子素数判定\n\n给定 $T$ 个正整数。\n\n## 输入格式\n\n一行。\n\n## 输出格式\n\n一行。\n\n## 样例\n\n### 样例输入\n\n```text\n1\n```\n",
            },
        }),
    );
    assert_ne!(bad_write["isError"], true, "{bad_write}");
    let warnings = bad_write["structuredContent"]["warnings"]
        .as_array()
        .expect("expected inline warnings");
    let codes: Vec<&str> = warnings.iter().filter_map(|w| w["code"].as_str()).collect();
    assert!(codes.contains(&"statement_h1_heading"), "{warnings:?}");
    assert!(codes.contains(&"statement_inline_samples"), "{warnings:?}");

    // 5. Fixing statement.md and adding samples/01.{in,ans} clears `warnings`.
    let clean_write = client.call_tool(
        "write_problem",
        json!({
            "id": "quantum-prime",
            "files": {
                "statement.md": "给定 $T$ 个正整数。\n\n## 输入格式\n\n一行。\n\n## 输出格式\n\n一行。\n",
                "samples/01.in": "1\n",
                "samples/01.ans": "YES\n",
            },
        }),
    );
    assert_ne!(clean_write["isError"], true, "{clean_write}");
    assert!(
        clean_write["structuredContent"].get("warnings").is_none(),
        "{clean_write}"
    );

    // 6. Now `init_package` succeeds cleanly.
    let ok_init = client.call_tool("init_package", json!({ "id": "quantum-prime" }));
    assert_ne!(ok_init["isError"], true, "{ok_init}");
}

#[test]
fn phase11d_training_practice_vp_mcp_tools_and_read_only() {
    let ws_dir = setup_workspace();
    let data_dir = tempfile::tempdir().unwrap();

    // Seed `info.db` with a local cached board contest and a finished VP session.
    let srk_json = r#"{
      "type": "general",
      "version": "0.3.14",
      "contest": {
        "title": { "fallback": "2024 ICPC Nanjing Regional" },
        "startAt": "2024-11-03T01:00:00Z",
        "duration": [5, "h"],
        "frozenDuration": [1, "h"]
      },
      "problems": [
        { "alias": "A" },
        { "alias": "B" },
        { "alias": "C" }
      ],
      "series": [
        {
          "title": "Official",
          "segments": [
            { "count": 1, "style": "gold", "title": "Gold" },
            { "count": 1, "style": "silver", "title": "Silver" },
            { "count": 1, "style": "bronze", "title": "Bronze" }
          ]
        }
      ],
      "rows": [
        {
          "user": { "id": "t1", "name": "Alpha", "organization": "PKU", "official": true },
          "statuses": [
            { "result": "FB", "tries": 1, "time": [12, "min"] },
            { "result": "AC", "tries": 2, "time": [80, "min"] },
            { "result": "AC", "tries": 1, "time": [150, "min"] }
          ]
        },
        {
          "user": { "id": "t2", "name": "Beta", "organization": "THU", "official": true },
          "statuses": [
            { "result": "AC", "tries": 1, "time": [20, "min"] },
            { "result": "AC", "tries": 1, "time": [95, "min"] },
            null
          ]
        },
        {
          "user": { "id": "t3", "name": "Gamma", "organization": "ZJU", "official": true },
          "statuses": [
            { "result": "AC", "tries": 2, "time": [50, "min"] },
            null,
            null
          ]
        }
      ]
    }"#;
    let srk_path = data_dir.path().join("nanjing.srk.json");
    fs::write(&srk_path, srk_json).unwrap();
    let info_svc =
        xcpc_info::InfoService::open(data_dir.path().join(xcpc_info::DB_FILENAME)).unwrap();
    let board_summary = info_svc.import_local_board(&srk_path).unwrap();
    let ws = xcpc_storage::Workspace::open(ws_dir.path(), false).unwrap();
    let vp_session = xcpc_app::vp_store::start_vp(
        &ws,
        &info_svc,
        &board_summary.id,
        "SoloVP",
        false,
        xcpc_info::BoardRuleSet::Icpc,
    )
    .unwrap();
    // Run 1: A WA at 15 min
    xcpc_app::vp_store::add_vp_run(
        &ws,
        &vp_session.id,
        0,
        15 * 60,
        xcpc_info::BoardRunStatus::Wa,
        None,
        None,
    )
    .unwrap();
    // Run 2: A AC at 25 min
    xcpc_app::vp_store::add_vp_run(
        &ws,
        &vp_session.id,
        0,
        25 * 60,
        xcpc_info::BoardRunStatus::Ac,
        None,
        None,
    )
    .unwrap();
    // Run 3: B WA at 90 min (unsolved)
    xcpc_app::vp_store::add_vp_run(
        &ws,
        &vp_session.id,
        1,
        90 * 60,
        xcpc_info::BoardRunStatus::Wa,
        None,
        None,
    )
    .unwrap();
    xcpc_app::vp_store::finish_vp(&ws, &info_svc, &vp_session.id, Some(18_000)).unwrap();

    // Seed `oj_sync.db` with submissions (AC + WA) and contests (upcoming + finished).
    let mut sync_db = xcpc_sync::SyncDb::open(data_dir.path()).unwrap();
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let day = 86_400i64;
    let synced_subs = vec![
        xcpc_plugin::OjSubmission {
            submission_id: "cf-1".to_owned(),
            handle: "tester".to_owned(),
            contest_id: Some("1999".to_owned()),
            problem_index: Some("A".to_owned()),
            problem_key: "1999A".to_owned(),
            problem_title: "A+B Again?".to_owned(),
            problem_url: Some("https://codeforces.com/problemset/problem/1999/A".to_owned()),
            raw_rating: Some(800.0),
            normalized_rating: Some(800),
            tags: vec!["implementation".to_owned(), "math".to_owned()],
            verdict: "AC".to_owned(),
            language: Some("GNU C++20".to_owned()),
            submitted_at: now_secs - 7_200,
        },
        xcpc_plugin::OjSubmission {
            submission_id: "cf-2".to_owned(),
            handle: "tester".to_owned(),
            contest_id: Some("1999".to_owned()),
            problem_index: Some("E".to_owned()),
            problem_key: "1999E".to_owned(),
            problem_title: "Triple Operations".to_owned(),
            problem_url: Some("https://codeforces.com/problemset/problem/1999/E".to_owned()),
            raw_rating: Some(1300.0),
            normalized_rating: Some(1300),
            tags: vec!["dp".to_owned(), "math".to_owned()],
            verdict: "WA".to_owned(),
            language: Some("GNU C++20".to_owned()),
            submitted_at: now_secs - 3_600,
        },
    ];
    sync_db
        .upsert_submissions("codeforces", &synced_subs, "2026-11-21T12:00:00Z")
        .unwrap();

    let synced_contests = vec![
        xcpc_plugin::OjContest {
            contest_id: "2100".to_owned(),
            name: "Codeforces Round 2100".to_owned(),
            start_time: now_secs + 3 * day,
            duration_sec: 7200,
            format: Some("CF".to_owned()),
            url: Some("https://codeforces.com/contest/2100".to_owned()),
        },
        xcpc_plugin::OjContest {
            contest_id: "1999".to_owned(),
            name: "Codeforces Round 964 (Div. 4)".to_owned(),
            start_time: now_secs - 10 * day,
            duration_sec: 8100,
            format: Some("CF".to_owned()),
            url: Some("https://codeforces.com/contest/1999".to_owned()),
        },
    ];
    sync_db
        .upsert_contests("codeforces", &synced_contests, "2026-11-21T12:00:00Z")
        .unwrap();

    let mut client = McpClient::spawn_with_data_dir(ws_dir.path(), data_dir.path(), false);

    // 1. `info_get_vp_detail`
    let vp_detail = client.call_tool("info_get_vp_detail", json!({ "session_id": vp_session.id }));
    assert_ne!(vp_detail["isError"], true, "{vp_detail}");
    let vsc = &vp_detail["structuredContent"];
    assert_eq!(vsc["ok"], true);
    assert_eq!(vsc["standings_cached"], true);
    assert_eq!(vsc["runs"].as_array().unwrap().len(), 3);
    assert_eq!(vsc["total_wrong_attempts"], 2);
    assert_eq!(vsc["total_wa_penalty_minutes"], 20);
    assert!(vsc["longest_stuck_seconds"].as_u64().unwrap() >= 18_000 - 25 * 60);
    assert_eq!(vsc["medal_gaps"].as_array().unwrap().len(), 3);
    assert!(
        !vsc["upsolve_recommendations"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let vp_missing = client.call_tool(
        "info_get_vp_detail",
        json!({ "session_id": "vp:does-not-exist" }),
    );
    assert_eq!(err_code(&vp_missing), "not_found");

    // 2. `get_practice_view`
    let pv = client.call_tool("get_practice_view", json!({}));
    assert_ne!(pv["isError"], true, "{pv}");
    let pv_sc = &pv["structuredContent"];
    assert_eq!(pv_sc["ok"], true);
    assert_eq!(pv_sc["vp_groups"].as_array().unwrap().len(), 1);
    assert_eq!(pv_sc["vp_groups"][0]["contest_id"], board_summary.id);

    // 3. `bind_practice` (contest + problem bindings, then unbind one label)
    let bound = client.call_tool(
        "bind_practice",
        json!({
            "contest_id": board_summary.id,
            "contest_url": "https://codeforces.com/gym/105484",
            "problems": [
                { "label": "A", "url": "https://codeforces.com/problemset/problem/1999/A" },
                { "label": "B", "url": "https://codeforces.com/problemset/problem/1999/E" }
            ]
        }),
    );
    assert_ne!(bound["isError"], true, "{bound}");
    let bsc = &bound["structuredContent"];
    assert_eq!(bsc["ok"], true);
    assert_eq!(bsc["problems_updated"], 2);
    assert_eq!(bsc["binding"]["url"], "https://codeforces.com/gym/105484");
    assert!(bsc["binding"]["problems"]["A"].is_object());
    assert!(bsc["binding"]["problems"]["B"].is_object());

    let unbound_b = client.call_tool(
        "bind_practice",
        json!({
            "contest_id": board_summary.id,
            "problems": [{ "label": "B", "url": "" }]
        }),
    );
    assert_ne!(unbound_b["isError"], true, "{unbound_b}");
    assert!(
        unbound_b["structuredContent"]["binding"]["problems"]
            .get("B")
            .is_none()
    );

    // 4. `list_training_submissions`
    let subs_all = client.call_tool("list_training_submissions", json!({}));
    assert_ne!(subs_all["isError"], true, "{subs_all}");
    assert_eq!(subs_all["structuredContent"]["ok"], true);
    assert_eq!(subs_all["structuredContent"]["total"], 2);

    let subs_unsolved = client.call_tool(
        "list_training_submissions",
        json!({ "by_problem": true, "unsolved_only": true, "platform": "codeforces" }),
    );
    assert_ne!(subs_unsolved["isError"], true, "{subs_unsolved}");
    let unsolved_items = subs_unsolved["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(unsolved_items.len(), 1);
    assert_eq!(unsolved_items[0]["problem_key"], "1999E");

    // 5. `list_upcoming_contests`
    let upcoming = client.call_tool("list_upcoming_contests", json!({}));
    assert_ne!(upcoming["isError"], true, "{upcoming}");
    assert_eq!(upcoming["structuredContent"]["count"], 1);
    assert_eq!(
        upcoming["structuredContent"]["contests"][0]["contest_id"],
        "2100"
    );

    let all_contests = client.call_tool(
        "list_upcoming_contests",
        json!({ "include_finished": true, "platform": "codeforces" }),
    );
    assert_ne!(all_contests["isError"], true, "{all_contests}");
    assert_eq!(all_contests["structuredContent"]["count"], 2);

    // 6. `add_problem_sheet_item` (incremental append without overwriting existing items)
    let created_sheet = client.call_tool(
        "upsert_problem_sheet",
        json!({
            "id": "weekly-plan",
            "name": { "zh": "本周计划", "en": "Weekly Plan" },
            "sections": [{
                "id": "dp",
                "name": "DP",
                "skill_nodes": ["dp-basic"],
                "items": [{
                    "platform": "codeforces",
                    "problem_key": "1999A",
                    "title": "A+B Again?"
                }]
            }]
        }),
    );
    assert_ne!(created_sheet["isError"], true, "{created_sheet}");

    let appended = client.call_tool(
        "add_problem_sheet_item",
        json!({
            "sheet_id": "weekly-plan",
            "section_id": "dp",
            "items": [
                { "platform": "codeforces", "problem_key": "1999A", "title": "Duplicate skipped" },
                { "platform": "codeforces", "problem_key": "1999E", "title": "Triple Operations" }
            ]
        }),
    );
    assert_ne!(appended["isError"], true, "{appended}");
    let asc = &appended["structuredContent"];
    assert_eq!(asc["ok"], true);
    assert_eq!(asc["added"], 1);
    assert_eq!(asc["skipped"], 1);
    assert_eq!(
        asc["sheet"]["sections"][0]["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let new_sec = client.call_tool(
        "add_problem_sheet_item",
        json!({
            "sheet_id": "weekly-plan",
            "section_id": "graphs",
            "section_name": { "zh": "图论", "en": "Graphs" },
            "items": [{ "problem_id": "beta", "title": "Beta Tree" }]
        }),
    );
    assert_ne!(new_sec["isError"], true, "{new_sec}");
    assert_eq!(new_sec["structuredContent"]["added"], 1);
    assert_eq!(
        new_sec["structuredContent"]["sheet"]["sections"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 7. `set_domain_skill_status`
    let domain_set = client.call_tool(
        "set_domain_skill_status",
        json!({ "domain_id": "intro", "status": "proficient" }),
    );
    assert_ne!(domain_set["isError"], true, "{domain_set}");
    assert_eq!(domain_set["structuredContent"]["ok"], true);
    assert_eq!(domain_set["structuredContent"]["domain_id"], "intro");
    assert!(
        !domain_set["structuredContent"]["affected_nodes"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let domain_reset = client.call_tool(
        "set_domain_skill_status",
        json!({ "domain_id": "intro", "status": "auto" }),
    );
    assert_ne!(domain_reset["isError"], true, "{domain_reset}");

    // 8. `--read-only` allows the 4 read-only tools and refuses the 3 write tools.
    let mut ro = McpClient::spawn_with_data_dir(ws_dir.path(), data_dir.path(), true);

    assert_ne!(
        ro.call_tool("get_practice_view", json!({}))["isError"],
        true
    );
    assert_ne!(
        ro.call_tool("info_get_vp_detail", json!({ "session_id": vp_session.id }))["isError"],
        true
    );
    assert_ne!(
        ro.call_tool("list_training_submissions", json!({}))["isError"],
        true
    );
    assert_ne!(
        ro.call_tool("list_upcoming_contests", json!({}))["isError"],
        true
    );

    let ro_bind = ro.call_tool(
        "bind_practice",
        json!({
            "contest_id": board_summary.id,
            "problems": [{ "label": "A", "url": "https://codeforces.com/problemset/problem/1999/A" }]
        }),
    );
    assert_eq!(err_code(&ro_bind), "read_only");

    let ro_sheet = ro.call_tool(
        "add_problem_sheet_item",
        json!({
            "sheet_id": "weekly-plan",
            "section_id": "dp",
            "items": [{ "problem_id": "alpha" }]
        }),
    );
    assert_eq!(err_code(&ro_sheet), "read_only");

    let ro_domain = ro.call_tool(
        "set_domain_skill_status",
        json!({ "domain_id": "intro", "status": "learning" }),
    );
    assert_eq!(err_code(&ro_domain), "read_only");
}

#[test]
fn phase12a_run_and_stress_practice_mcp_tools() {
    let dir = setup_workspace();
    let pdir = dir.path().join("practice/two-sum");
    fs::create_dir_all(pdir.join("samples")).unwrap();
    fs::create_dir_all(pdir.join("stress")).unwrap();
    fs::write(
        pdir.join("meta.toml"),
        "platform = \"custom\"\nkey = \"two-sum\"\ntitle = \"Two Sum\"\ntime_limit_ms = 2000\nmemory_limit_mb = 256\nchecker = \"wcmp\"\n",
    )
    .unwrap();
    fs::write(
        pdir.join("main.cpp"),
        r#"#include <iostream>
int main() {
    int a, b;
    if (!(std::cin >> a >> b)) return 0;
    std::cerr << "trace:" << a << "," << b << "\n";
    if (a == 4) std::cout << (a + b + 99) << "\n";
    else std::cout << (a + b) << "\n";
    return 0;
}
"#,
    )
    .unwrap();
    fs::write(pdir.join("samples/01.in"), "2 3\n").unwrap();
    fs::write(pdir.join("samples/01.ans"), "5\n").unwrap();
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
    fs::write(
        pdir.join("stress/gen.cpp"),
        r#"#include <cstdlib>
#include <iostream>
int main(int argc, char** argv) {
    int seed = argc > 1 ? std::atoi(argv[1]) : 1;
    std::cout << seed << " 2\n";
    return 0;
}
"#,
    )
    .unwrap();

    let mut client = McpClient::spawn(dir.path(), false);

    // 1. `run_practice` compiles and runs samples with separated stderr.
    let run_res = client.call_tool(
        "run_practice",
        json!({
            "practice_dir": "practice/two-sum",
            "use_pch": false
        }),
    );
    assert_ne!(run_res["isError"], true, "{run_res}");
    assert_eq!(run_res["structuredContent"]["passed"], true);
    assert_eq!(run_res["structuredContent"]["verdict"], "AC");
    assert_eq!(run_res["structuredContent"]["total_cases"], 1);
    let case0 = &run_res["structuredContent"]["report"]["cases"][0];
    assert_eq!(case0["verdict"], "AC");
    assert!(case0["stderr"].as_str().unwrap().contains("trace:2,3"));

    // 2. `stress_practice` finds counterexample on seed 4.
    let stress_res = client.call_tool(
        "stress_practice",
        json!({
            "practice_dir": "practice/two-sum",
            "max_iterations": 10,
            "use_pch": false
        }),
    );
    assert_ne!(stress_res["isError"], true, "{stress_res}");
    assert_eq!(
        stress_res["structuredContent"]["found_counterexample"],
        true
    );
    assert_eq!(stress_res["structuredContent"]["iterations_run"], 4);
    assert_eq!(
        stress_res["structuredContent"]["counterexample_summary"]["seed"],
        4
    );
    assert_eq!(
        stress_res["structuredContent"]["counterexample_summary"]["verdict"],
        "WA"
    );
    assert!(
        stress_res["structuredContent"]["counterexample_summary"]["solution_stderr"]
            .as_str()
            .unwrap()
            .contains("trace:4,2")
    );

    // 3. Read-only MCP allows `run_practice` and blocks `stress_practice(save_to_samples: true)`.
    let mut ro = McpClient::spawn(dir.path(), true);
    let ro_run = ro.call_tool(
        "run_practice",
        json!({ "practice_dir": "practice/two-sum", "use_pch": false }),
    );
    assert_ne!(ro_run["isError"], true, "{ro_run}");
    let ro_stress_save = ro.call_tool(
        "stress_practice",
        json!({
            "practice_dir": "practice/two-sum",
            "max_iterations": 5,
            "save_to_samples": true,
            "use_pch": false
        }),
    );
    assert_eq!(err_code(&ro_stress_save), "read_only");
}

#[test]
fn read_only_mcp_tools_succeed_without_creating_oj_sync_or_info_db() {
    let ws_dir = setup_workspace();
    let data_root = tempfile::tempdir().unwrap();
    let clean_data_dir = data_root.path().join("clean-data");
    assert!(!clean_data_dir.exists());

    let mut ro = McpClient::spawn_with_data_dir(ws_dir.path(), &clean_data_dir, true);

    for (tool, args) in [
        ("get_training_dashboard", json!({})),
        ("get_training_progression", json!({})),
        ("list_problem_sheets", json!({})),
        ("list_training_submissions", json!({})),
        ("list_upcoming_contests", json!({})),
        ("get_practice_view", json!({})),
    ] {
        let res = ro.call_tool(tool, args);
        assert_ne!(
            res["isError"], true,
            "read-only MCP tool `{tool}` should succeed on clean data dir: {res}"
        );
    }

    assert!(
        !clean_data_dir.join("oj_sync.db").exists(),
        "read-only MCP tools must not create oj_sync.db"
    );
    assert!(
        !clean_data_dir.join("info.db").exists(),
        "read-only MCP tools must not create info.db"
    );
    assert!(
        !clean_data_dir.join("wiki_index.db").exists(),
        "read-only MCP tools must not create wiki_index.db"
    );
}

#[test]
fn mcp_contest_audit_policy_flags_and_validation() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("workspace.toml"), "name = \"mcp-audit\"\n").unwrap();

    // Unverified package problem (error risk) + statement-only problem missing editorial (warning risk).
    let pkg_dir = dir.path().join("problems/pkg-unverified");
    fs::create_dir_all(pkg_dir.join("samples")).unwrap();
    fs::create_dir_all(pkg_dir.join("solutions")).unwrap();
    fs::write(
        pkg_dir.join("problem.toml"),
        "title = \"Unverified\"\n\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n\n[solutions.std]\nmain = true\n",
    )
    .unwrap();
    fs::write(
        pkg_dir.join("statement.md"),
        "Desc.\n\n## Input\n\nIn.\n\n## Output\n\nOut.\n",
    )
    .unwrap();
    fs::write(pkg_dir.join("editorial.md"), "## Sol\n\nOk.\n").unwrap();
    fs::write(pkg_dir.join("samples/01.in"), "1\n").unwrap();
    fs::write(pkg_dir.join("samples/01.ans"), "1\n").unwrap();
    fs::write(
        pkg_dir.join("solutions/std.cpp"),
        "#include <iostream>\nint main(){int x;if(std::cin>>x)std::cout<<x<<'\\n';}\n",
    )
    .unwrap();

    let warn_dir = dir.path().join("problems/stmt-no-ed");
    fs::create_dir_all(warn_dir.join("samples")).unwrap();
    fs::write(warn_dir.join("problem.toml"), "title = \"No Editorial\"\n").unwrap();
    fs::write(
        warn_dir.join("statement.md"),
        "Desc.\n\n## Input\n\nIn.\n\n## Output\n\nOut.\n",
    )
    .unwrap();
    fs::write(warn_dir.join("samples/01.in"), "1\n").unwrap();
    fs::write(warn_dir.join("samples/01.ans"), "1\n").unwrap();

    for (cid, body) in [
        (
            "c-err",
            "name = \"Err\"\n\n[[problem]]\nlabel = \"A\"\nid = \"pkg-unverified\"\n\n[[problem]]\nlabel = \"B\"\nid = \"stmt-no-ed\"\n",
        ),
        (
            "c-warn",
            "name = \"Warn\"\n\n[[problem]]\nlabel = \"A\"\nid = \"stmt-no-ed\"\n",
        ),
    ] {
        let cdir = dir.path().join("contests").join(cid);
        fs::create_dir_all(&cdir).unwrap();
        fs::write(cdir.join("contest.toml"), body).unwrap();
    }

    let mut ro = McpClient::spawn(dir.path(), true);

    // 1. Default (fail_on = none) returns ok: true and policy_result.passed: true.
    let res_default = ro.call_tool("audit_contest", json!({ "id": "c-err" }));
    assert_ne!(res_default["isError"], true, "{res_default}");
    assert_eq!(res_default["structuredContent"]["ok"], true);
    assert_eq!(
        res_default["structuredContent"]["policy_result"]["fail_on"],
        "none"
    );
    assert_eq!(
        res_default["structuredContent"]["policy_result"]["passed"],
        true
    );

    // 2. fail_on = "error" on c-err returns structured report with ok: false, isError: true, and violations.
    let res_err = ro.call_tool(
        "audit_contest",
        json!({ "id": "c-err", "fail_on": "error" }),
    );
    assert_eq!(res_err["isError"], true, "{res_err}");
    let sc_err = &res_err["structuredContent"];
    assert_eq!(sc_err["ok"], false);
    assert_eq!(sc_err["policy_result"]["fail_on"], "error");
    assert_eq!(sc_err["policy_result"]["passed"], false);
    assert!(
        !sc_err["policy_result"]["violations"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // 3. strict = true on warning-only c-warn fails policy; fail_on = "error" passes.
    let res_strict = ro.call_tool("audit_contest", json!({ "id": "c-warn", "strict": true }));
    assert_eq!(res_strict["isError"], true, "{res_strict}");
    assert_eq!(res_strict["structuredContent"]["ok"], false);
    assert_eq!(
        res_strict["structuredContent"]["policy_result"]["fail_on"],
        "warning"
    );
    assert_eq!(
        res_strict["structuredContent"]["policy_result"]["passed"],
        false
    );

    let res_warn_err = ro.call_tool(
        "audit_contest",
        json!({ "id": "c-warn", "fail_on": "error" }),
    );
    assert_ne!(res_warn_err["isError"], true, "{res_warn_err}");
    assert_eq!(res_warn_err["structuredContent"]["ok"], true);
    assert_eq!(
        res_warn_err["structuredContent"]["policy_result"]["passed"],
        true
    );

    // 4. Conflicting strict + fail_on and invalid fail_on are rejected cleanly.
    let res_conflict = ro.call_tool(
        "audit_contest",
        json!({ "id": "c-warn", "strict": true, "fail_on": "error" }),
    );
    assert_eq!(err_code(&res_conflict), "invalid_arguments");

    let res_invalid = ro.call_tool(
        "audit_contest",
        json!({ "id": "c-warn", "fail_on": "invalid" }),
    );
    assert_eq!(err_code(&res_invalid), "invalid_arguments");

    // 5. Parity check: MCP structuredContent matches Desktop `xcpc_app::State::audit_contest`.
    let app_state = xcpc_app::State::new_with_sources(None, Some(dir.path()), dir.path());
    let desktop_res = app_state.audit_contest("c-err");
    assert!(desktop_res.ok, "{:?}", desktop_res.error);
    let desktop_report = desktop_res.report.unwrap();
    let mcp_summary = &res_default["structuredContent"]["summary"];
    assert_eq!(
        mcp_summary["total_problems"],
        desktop_report.summary.total_problems
    );
    assert_eq!(
        mcp_summary["fresh_count"],
        desktop_report.summary.fresh_count
    );
    assert_eq!(
        mcp_summary["stale_count"],
        desktop_report.summary.stale_count
    );
    assert_eq!(
        mcp_summary["failed_count"],
        desktop_report.summary.failed_count
    );
    assert_eq!(
        mcp_summary["unbuilt_count"],
        desktop_report.summary.unbuilt_count
    );
    assert_eq!(
        mcp_summary["error_risk_count"],
        desktop_report.summary.error_risk_count
    );
    assert_eq!(
        mcp_summary["warning_risk_count"],
        desktop_report.summary.warning_risk_count
    );
    assert_eq!(
        mcp_summary["ready_for_freeze"],
        desktop_report.summary.ready_for_freeze
    );
    let mcp_flags = res_default["structuredContent"]["risk_flags"]
        .as_array()
        .unwrap();
    assert_eq!(mcp_flags.len(), desktop_report.risk_flags.len());
    for (mf, df) in mcp_flags.iter().zip(&desktop_report.risk_flags) {
        assert_eq!(mf["code"], df.code);
        assert_eq!(mf["level"], df.level);
        assert_eq!(mf["problem_id"].as_str(), df.problem_id.as_deref());
        assert_eq!(mf["problem_label"].as_str(), df.problem_label.as_deref());
        assert_eq!(mf["message"], df.message);
    }
    let mcp_policy = &res_default["structuredContent"]["policy_result"];
    assert_eq!(mcp_policy["fail_on"], desktop_report.policy_result.fail_on);
    assert_eq!(mcp_policy["passed"], desktop_report.policy_result.passed);
    assert_eq!(
        mcp_policy["violations"],
        json!(desktop_report.policy_result.violations)
    );
}

#[test]
fn read_only_info_and_notes_mcp_succeed_without_mutating_info_db() {
    let ws_dir = setup_workspace();
    let ws = xcpc_storage::Workspace::open(ws_dir.path(), false).unwrap();
    ws.write_note(None, "Read-only audit note #audit", None)
        .unwrap();

    let data_dir = tempfile::tempdir().unwrap();
    let info_db_path = data_dir.path().join(xcpc_info::DB_FILENAME);
    let wiki_db_path = data_dir.path().join(xcpc_info::WIKI_INDEX_DB_FILENAME);
    {
        let svc = xcpc_info::InfoService::open(&info_db_path).unwrap();
        svc.add_feed_source("https://example.com/feed.xml", Some("Audit Feed"), None)
            .unwrap();
    }
    // Checkpoint and switch info.db to DELETE journal mode so SQLite does not need -wal/-shm.
    {
        let conn = rusqlite::Connection::open(&info_db_path).unwrap();
        let mode: String = conn
            .query_row("PRAGMA journal_mode = DELETE;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "delete");
    }
    // Remove sibling wiki_index.db and any leftover journal files before locking down permissions.
    for extra in [
        wiki_db_path.clone(),
        data_dir.path().join("info.db-wal"),
        data_dir.path().join("info.db-shm"),
        data_dir.path().join("wiki_index.db-wal"),
        data_dir.path().join("wiki_index.db-shm"),
    ] {
        let _ = fs::remove_file(extra);
    }

    let original_bytes = fs::read(&info_db_path).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&info_db_path, fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(data_dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    }

    let run_result = std::panic::catch_unwind(|| {
        let mut ro = McpClient::spawn_with_data_dir(ws_dir.path(), data_dir.path(), true);

        let sources = ro.call_tool("info_list_sources", json!({}));
        assert_ne!(
            sources["isError"], true,
            "info_list_sources failed: {sources}"
        );
        let src_list = sources["structuredContent"]["sources"].as_array().unwrap();
        assert_eq!(src_list.len(), 1);
        assert_eq!(src_list[0]["name"], "Audit Feed");

        let items = ro.call_tool("info_list_items", json!({}));
        assert_ne!(items["isError"], true, "info_list_items failed: {items}");

        let nav = ro.call_tool("info_list_nav", json!({}));
        assert_ne!(nav["isError"], true, "info_list_nav failed: {nav}");

        let boards = ro.call_tool("info_list_boards", json!({}));
        assert_ne!(boards["isError"], true, "info_list_boards failed: {boards}");

        let wiki = ro.call_tool("wiki_search", json!({ "query": "segment" }));
        assert_ne!(wiki["isError"], true, "wiki_search failed: {wiki}");

        let notes = ro.call_tool("list_notes", json!({ "tag": "audit" }));
        assert_ne!(notes["isError"], true, "list_notes failed: {notes}");
        assert_eq!(notes["structuredContent"]["total"], 1);
    });

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(data_dir.path(), fs::Permissions::from_mode(0o755));
        let _ = fs::set_permissions(&info_db_path, fs::Permissions::from_mode(0o644));
    }

    if let Err(payload) = run_result {
        std::panic::resume_unwind(payload);
    }

    assert_eq!(
        fs::read(&info_db_path).unwrap(),
        original_bytes,
        "info.db bytes must not be modified by read-only MCP queries"
    );
    assert!(
        !data_dir.path().join("info.db-wal").exists(),
        "read-only MCP queries must not create info.db-wal"
    );
    assert!(
        !data_dir.path().join("info.db-shm").exists(),
        "read-only MCP queries must not create info.db-shm"
    );
    assert!(
        !wiki_db_path.exists(),
        "read-only MCP queries must not create wiki_index.db on disk"
    );
}

#[test]
fn read_only_mcp_info_tools_redact_url_credentials_and_config_json() {
    let ws_dir = tempfile::tempdir().unwrap();
    let data_dir = tempfile::tempdir().unwrap();
    xcpc_storage::init_workspace(ws_dir.path()).unwrap();

    let info_db_path = data_dir.path().join("info.db");
    let raw_feed_url = "https://mcpuser:mcppass@feeds.example.com/rss?token=mcptok&lang=en";
    let raw_nav_url = "https://navu:navp@portal.example.com/?api_key=mcpnavkey&view=all";
    {
        let svc = xcpc_info::InfoService::open(&info_db_path).unwrap();
        let src = svc
            .add_feed_source(raw_feed_url, Some("MCP Feed"), None)
            .unwrap();
        svc.add_custom_nav(&xcpc_info::CustomNavInput {
            title: "MCP Nav".into(),
            url: Some(raw_nav_url.into()),
            ..Default::default()
        })
        .unwrap();
        // Verify raw URL is preserved in local SQLite DB.
        let stored = svc.list_sources(None, false).unwrap();
        assert_eq!(
            stored
                .iter()
                .find(|s| s.id == src.id)
                .unwrap()
                .url
                .as_deref(),
            Some(raw_feed_url)
        );
    }

    let mut ro = McpClient::spawn_with_data_dir(ws_dir.path(), data_dir.path(), true);

    let sources = ro.call_tool("info_list_sources", json!({}));
    assert_ne!(
        sources["isError"], true,
        "info_list_sources failed: {sources}"
    );
    let src_json = sources.to_string();
    assert!(!src_json.contains("mcpuser"));
    assert!(!src_json.contains("mcppass"));
    assert!(!src_json.contains("mcptok"));
    assert!(src_json.contains("[REDACTED]"));
    assert!(src_json.contains("lang=en"));

    let nav = ro.call_tool("info_list_nav", json!({}));
    assert_ne!(nav["isError"], true, "info_list_nav failed: {nav}");
    let nav_json = nav.to_string();
    assert!(!nav_json.contains("navu"));
    assert!(!nav_json.contains("navp"));
    assert!(!nav_json.contains("mcpnavkey"));
    assert!(nav_json.contains("[REDACTED]"));
    assert!(nav_json.contains("view=all"));
}
