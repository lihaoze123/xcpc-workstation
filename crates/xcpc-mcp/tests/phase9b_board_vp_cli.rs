//! End-to-end CLI and read-only MCP integration tests for Phase 9B Boards & Local VP:
//! `xcpc info sources add-board`, `xcpc info board ...`, `xcpc info vp ...`,
//! and the 3 read-only MCP tools (`info_list_boards`, `info_get_board_summary`, `info_list_vp_sessions`).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const SAMPLE_SRK_JSON: &str = r#"{
  "type": "general",
  "version": "0.3.14",
  "contest": {
    "title": { "zh-CN": "2026 ICPC 杭州站模拟", "en": "2026 ICPC Hangzhou Regional" },
    "startAt": "2026-11-10T01:00:00Z",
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
      "title": "All",
      "segments": [
        { "title": "Gold", "count": 1, "style": "gold" },
        { "title": "Silver", "count": 1, "style": "silver" },
        { "title": "Bronze", "count": 1, "style": "bronze" }
      ]
    }
  ],
  "rows": [
    {
      "user": { "id": "t1", "name": "Alpha", "organization": "Tsinghua" },
      "score": { "value": 3, "time": [120, "min"] },
      "statuses": [
        { "result": "FB", "time": [10, "min"], "tries": 1 },
        { "result": "AC", "time": [40, "min"], "tries": 2 },
        { "result": "AC", "time": [50, "min"], "tries": 1 }
      ]
    },
    {
      "user": { "id": "t2", "name": "Beta", "organization": "Peking" },
      "score": { "value": 2, "time": [90, "min"] },
      "statuses": [
        { "result": "AC", "time": [20, "min"], "tries": 1 },
        { "result": "AC", "time": [70, "min"], "tries": 1 },
        { "result": "RJ", "tries": 1 }
      ]
    },
    {
      "user": { "id": "t3", "name": "Gamma", "organization": "ZJU" },
      "score": { "value": 1, "time": [30, "min"] },
      "statuses": [
        { "result": "AC", "time": [30, "min"], "tries": 1 },
        { "result": null },
        { "result": null }
      ]
    }
  ]
}"#;

fn run_xcpc(ws: Option<&Path>, data_dir: &Path, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xcpc"));
    cmd.env("XCPC_DATA_DIR", data_dir);
    if let Some(w) = ws {
        cmd.arg("-w").arg(w);
    }
    cmd.args(args);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.output().expect("spawn xcpc")
}

fn parse_json_stdout(out: &Output) -> Value {
    let s = String::from_utf8(out.stdout.clone()).expect("utf8 stdout");
    serde_json::from_str(&s).unwrap_or_else(|e| {
        panic!(
            "stdout is not valid JSON ({e}):\nstdout: {s}\nstderr: {}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn mcp_roundtrip(ws: &Path, data_dir: &Path, requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_xcpc"))
        .env("XCPC_DATA_DIR", data_dir)
        .arg("-w")
        .arg(ws)
        .args(["mcp", "--read-only"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn xcpc mcp");

    {
        let mut stdin = child.stdin.take().unwrap();
        for req in requests {
            writeln!(stdin, "{}", serde_json::to_string(req).unwrap()).unwrap();
        }
        stdin.flush().unwrap();
    }

    let stdout = child.stdout.take().unwrap();
    let reader = BufReader::new(stdout);
    let mut responses = Vec::new();
    for line in reader.lines() {
        let line = line.unwrap();
        if line.trim().is_empty() {
            continue;
        }
        responses.push(serde_json::from_str(&line).expect("valid JSON-RPC response"));
    }
    let status = child.wait().unwrap();
    assert!(status.success(), "xcpc mcp exited with {status}");
    responses
}

#[test]
fn board_and_vp_cli_and_readonly_mcp_end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    let ws_dir = tmp.path().join("ws");
    fs::create_dir_all(&data_dir).unwrap();
    xcpc_storage::init_workspace(&ws_dir).unwrap();

    let srk_path = tmp.path().join("hangzhou-2026.srk.json");
    fs::write(&srk_path, SAMPLE_SRK_JSON).unwrap();

    // 1. Add native board source (explicit & auto-detect).
    let add_b = run_xcpc(
        None,
        &data_dir,
        &[
            "info",
            "sources",
            "add-board",
            "https://board.xcpcio.com/index/contest_list.json",
            "--kind",
            "xcpcio",
            "--name",
            "XCPCIO Mirror",
            "--json",
        ],
    );
    assert!(
        add_b.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&add_b.stderr)
    );
    let add_b_json = parse_json_stdout(&add_b);
    assert_eq!(add_b_json["ok"], true);
    assert_eq!(add_b_json["source"]["kind"], "xcpcio_board");

    // 2. Import local SRK board.
    let imp = run_xcpc(
        None,
        &data_dir,
        &[
            "info",
            "board",
            "import-local",
            srk_path.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(
        imp.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&imp.stderr)
    );
    let imp_json = parse_json_stdout(&imp);
    assert_eq!(imp_json["ok"], true);
    let contest_id = imp_json["contest"]["id"].as_str().unwrap().to_owned();

    // 3. List boards & show standings with filters & rule-set.
    let list_b = run_xcpc(
        None,
        &data_dir,
        &["info", "board", "list", "--query", "Hangzhou", "--json"],
    );
    assert!(list_b.status.success());
    let list_b_json = parse_json_stdout(&list_b);
    assert_eq!(list_b_json["contests"].as_array().unwrap().len(), 1);

    let show_b = run_xcpc(
        None,
        &data_dir,
        &[
            "info",
            "board",
            "show",
            &contest_id,
            "--org",
            "Tsinghua",
            "--rule-set",
            "ccpc2026",
            "--no-freeze",
            "--json",
        ],
    );
    assert!(
        show_b.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&show_b.stderr)
    );
    let show_b_json = parse_json_stdout(&show_b);
    assert_eq!(show_b_json["standings"]["rule_set"], "ccpc2026");
    assert_eq!(
        show_b_json["standings"]["rows"].as_array().unwrap().len(),
        1
    );
    assert_eq!(show_b_json["standings"]["rows"][0]["team_name"], "Alpha");

    // 4. VP lifecycle via CLI: without a workspace, VP commands fail with `no_workspace`.
    let vp_no_ws = run_xcpc(None, &data_dir, &["info", "vp", "list", "--json"]);
    assert!(!vp_no_ws.status.success());
    let vp_no_ws_json = parse_json_stdout(&vp_no_ws);
    assert_eq!(vp_no_ws_json["ok"], false);
    assert_eq!(vp_no_ws_json["error"]["code"], "no_workspace");

    // With an open workspace: start -> submit -> finish (records ACs into the workspace) -> list.
    let vp_start = run_xcpc(
        Some(&ws_dir),
        &data_dir,
        &[
            "info",
            "vp",
            "start",
            &contest_id,
            "--team",
            "CliTeam",
            "--rule-set",
            "icpc",
            "--json",
        ],
    );
    assert!(
        vp_start.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&vp_start.stderr)
    );
    let vp_start_json = parse_json_stdout(&vp_start);
    let session_id = vp_start_json["session"]["id"].as_str().unwrap().to_owned();

    let vp_sub1 = run_xcpc(
        Some(&ws_dir),
        &data_dir,
        &[
            "info",
            "vp",
            "submit",
            &session_id,
            "A",
            "AC",
            "--at",
            "15",
            "--json",
        ],
    );
    assert!(vp_sub1.status.success());

    let vp_sub2 = run_xcpc(
        Some(&ws_dir),
        &data_dir,
        &[
            "info",
            "vp",
            "submit",
            &session_id,
            "B",
            "WA",
            "--at",
            "45",
            "--json",
        ],
    );
    assert!(vp_sub2.status.success());

    let vp_fin = run_xcpc(
        Some(&ws_dir),
        &data_dir,
        &["info", "vp", "finish", &session_id, "--json"],
    );
    assert!(
        vp_fin.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&vp_fin.stderr)
    );
    let vp_fin_json = parse_json_stdout(&vp_fin);
    assert_eq!(vp_fin_json["summary"]["session"]["solved_count"], 1);
    assert!(vp_fin_json["summary"]["session"]["final_rank"].is_u64());

    let vp_list = run_xcpc(Some(&ws_dir), &data_dir, &["info", "vp", "list", "--json"]);
    assert!(vp_list.status.success());
    let vp_list_json = parse_json_stdout(&vp_list);
    assert_eq!(vp_list_json["sessions"].as_array().unwrap().len(), 1);

    // Link a note to the VP session so MCP `list_notes` with `contest:<id>` resolves workspace JSON VP sessions.
    let ws = xcpc_storage::Workspace::open(&ws_dir, false).unwrap();
    let note_links = xcpc_storage::NoteLinks {
        vps: vec![session_id.clone()],
        ..Default::default()
    };
    ws.write_note(None, "VP contest reflection #vp", Some(&note_links))
        .unwrap();

    // Finishing recorded the VP's AC (A) under its stable board identity.
    let logs = std::fs::read_to_string(ws_dir.join("training/logs.jsonl")).unwrap();
    assert_eq!(logs.lines().count(), 1);
    let entry: serde_json::Value = serde_json::from_str(logs.trim()).unwrap();
    assert_eq!(entry["status"], "ac");
    assert_eq!(entry["source"]["platform"], "board");
    assert_eq!(entry["source"]["id"], format!("{contest_id}/A"));

    // 5. Verify all 3 strictly read-only MCP tools under `--read-only`.
    let responses = mcp_roundtrip(
        &ws_dir,
        &data_dir,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "info_list_boards",
                    "arguments": { "query": "Hangzhou", "cached_only": true }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "info_get_board_summary",
                    "arguments": {
                        "contest_id": contest_id,
                        "org_query": "Peking",
                        "top_n": 5
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "info_list_vp_sessions",
                    "arguments": { "limit": 10 }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "list_notes",
                    "arguments": { "link": format!("contest:{contest_id}") }
                }
            }),
        ],
    );
    assert_eq!(responses.len(), 4);

    // 5a. info_list_boards
    let r1 = &responses[0]["result"]["structuredContent"];
    assert_eq!(r1["contests"].as_array().unwrap().len(), 1);
    assert_eq!(r1["contests"][0]["id"], contest_id);

    // 5b. info_get_board_summary
    let r2 = &responses[1]["result"]["structuredContent"];
    assert_eq!(r2["contest_id"], contest_id);
    assert_eq!(r2["total_teams"], 3);
    assert_eq!(r2["problem_stats"].as_array().unwrap().len(), 3);
    assert!(r2["medal_lines"]["gold"].is_object());
    assert_eq!(r2["matched_count"], 1);
    assert_eq!(r2["matched_rows"][0]["team_name"], "Beta");

    // 5c. info_list_vp_sessions
    let r3 = &responses[2]["result"]["structuredContent"];
    assert_eq!(r3["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(r3["sessions"][0]["id"], session_id);
    assert_eq!(r3["sessions"][0]["solved_count"], 1);

    // 5d. list_notes with contest:<id> resolves workspace JSON VP sessions
    let r4 = &responses[3]["result"]["structuredContent"];
    assert_eq!(r4["total"], 1);
    assert_eq!(r4["notes"][0]["body"], "VP contest reflection #vp");

    // 6. clear-cache clears cached board payloads without deleting VP sessions.
    let clr = run_xcpc(None, &data_dir, &["info", "board", "clear-cache", "--json"]);
    assert!(clr.status.success());
    let clr_json = parse_json_stdout(&clr);
    assert!(clr_json["removed"].as_u64().unwrap() >= 1);

    // After clear-cache, info_get_board_summary returns offline not_cached error (never fetches network).
    let after_clr = mcp_roundtrip(
        &ws_dir,
        &data_dir,
        &[json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "info_get_board_summary",
                "arguments": { "contest_id": contest_id }
            }
        })],
    );
    assert_eq!(after_clr[0]["result"]["isError"], true);
    let err_payload: Value = serde_json::from_str(
        after_clr[0]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(err_payload["code"], "not_cached");
}

#[test]
fn legacy_v12_vp_preserved_without_workspace_and_imported_with_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    let ws_dir = tmp.path().join("ws");
    fs::create_dir_all(&data_dir).unwrap();
    xcpc_storage::init_workspace(&ws_dir).unwrap();

    // Seed a v12 info.db with legacy vp_sessions and vp_runs rows.
    let db_path = data_dir.join(xcpc_info::DB_FILENAME);
    {
        let _svc = xcpc_info::InfoService::open(&db_path).unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE vp_sessions (
                id TEXT PRIMARY KEY,
                contest_id TEXT NOT NULL,
                contest_title TEXT NOT NULL,
                team_name TEXT NOT NULL,
                started_at INTEGER NOT NULL,
                ended_at INTEGER,
                elapsed_seconds INTEGER NOT NULL DEFAULT 0,
                apply_freeze INTEGER NOT NULL DEFAULT 1,
                rule_set TEXT NOT NULL DEFAULT 'original',
                final_rank INTEGER,
                final_medal TEXT,
                solved_count INTEGER NOT NULL DEFAULT 0,
                penalty_minutes INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE vp_runs (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES vp_sessions(id) ON DELETE CASCADE,
                problem_index INTEGER NOT NULL,
                timestamp_seconds INTEGER NOT NULL,
                status TEXT NOT NULL,
                source TEXT NOT NULL,
                external_run_id TEXT
            );
            INSERT INTO vp_sessions VALUES
                ('vp:cli:legacy', 'c-cli', 'Legacy CLI Contest', 'CLI Squad', 1700002000, 1700020000, 18000, 1, 'icpc', 3, 'gold', 6, 480);
            INSERT INTO vp_runs VALUES
                ('run-cli-1', 'vp:cli:legacy', 0, 1200, 'AC', 'manual', NULL);",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 12).unwrap();
    }

    let export_path = data_dir.join(xcpc_info::LEGACY_VP_EXPORT_FILENAME);
    let imported_path = data_dir.join(xcpc_info::LEGACY_VP_EXPORT_IMPORTED_FILENAME);

    // 1. Running `xcpc info vp list` without a workspace fails with `no_workspace`,
    //    but v13 migration preserves legacy rows in `<dataDir>/legacy-vp-export.json`.
    let no_ws = run_xcpc(None, &data_dir, &["info", "vp", "list", "--json"]);
    assert!(!no_ws.status.success());
    let no_ws_json = parse_json_stdout(&no_ws);
    assert_eq!(no_ws_json["ok"], false);
    assert_eq!(no_ws_json["error"]["code"], "no_workspace");
    assert!(
        export_path.is_file(),
        "legacy-vp-export.json must be created before v13 drops legacy tables"
    );
    let exported: xcpc_info::LegacyVpExportFile =
        serde_json::from_str(&fs::read_to_string(&export_path).unwrap()).unwrap();
    assert_eq!(exported.sessions.len(), 1);
    assert_eq!(exported.sessions[0].id, "vp:cli:legacy");
    assert_eq!(exported.sessions[0].runs.len(), 1);

    // 2. Running with `--read-only -w <dir>` must not mutate training/vp/ or rename the export.
    let ro_list = run_xcpc(
        Some(&ws_dir),
        &data_dir,
        &["--read-only", "info", "vp", "list", "--json"],
    );
    assert!(
        ro_list.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ro_list.stderr)
    );
    let ro_json = parse_json_stdout(&ro_list);
    assert_eq!(ro_json["sessions"].as_array().unwrap().len(), 0);
    assert!(export_path.is_file());
    assert!(!imported_path.exists());

    // 3. Subsequent run with `-w <dir>` imports the recovery JSON, lists the session,
    //    and archives the export file to `legacy-vp-export.imported.json`.
    let with_ws = run_xcpc(Some(&ws_dir), &data_dir, &["info", "vp", "list", "--json"]);
    assert!(
        with_ws.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&with_ws.stderr)
    );
    let with_ws_json = parse_json_stdout(&with_ws);
    let sessions = with_ws_json["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["id"], "vp-cli-legacy");
    assert_eq!(sessions[0]["team_name"], "CLI Squad");
    assert_eq!(sessions[0]["solved_count"], 6);
    assert!(!export_path.exists());
    assert!(imported_path.is_file());
    assert!(ws_dir.join("training/vp/vp-cli-legacy.json").is_file());
}
