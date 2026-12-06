//! Integration tests for Phase 9C Offline Algorithm Wiki CLI (`xcpc info wiki ...`),
//! `xcpc plugin init --kind knowledge-pack`, and the 5 strictly read-only progressive MCP tools
//! (`wiki_search`, `wiki_get_toc`, `wiki_get_section`, `wiki_resolve_skill`), plus the notes
//! CLI (`xcpc notes`) and MCP tools (`list_notes`, `read_note`, `write_note`).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

fn xcpc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_xcpc"))
}

fn run_xcpc(ws: &Path, data_dir: &Path, args: &[&str]) -> (bool, Value, String) {
    let out = Command::new(xcpc_bin())
        .arg("-w")
        .arg(ws)
        .arg("--json")
        .args(args)
        .env("XCPC_DATA_DIR", data_dir)
        .output()
        .expect("spawn xcpc");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let parsed = serde_json::from_str::<Value>(&stdout)
        .unwrap_or_else(|_| json!({ "raw_stdout": stdout, "stderr": stderr }));
    (out.status.success(), parsed, stderr)
}

#[test]
fn cli_wiki_lifecycle_pack_build_import_search_toc_section_and_mcp_tools() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let data_dir = tmp.path().join("data");
    let local_wiki = tmp.path().join("oi-mini");
    let kpack_src = tmp.path().join("kpack-src");
    let kpack_out = tmp.path().join("kpack-out");
    let plugin_scaffold_dir = tmp.path().join("my-wiki-plugin");

    std::fs::create_dir_all(&data_dir).unwrap();
    xcpc_storage::init_workspace(&ws).unwrap();

    // 0. `xcpc plugin init --kind knowledge-pack`
    let (ok, val, err) = run_xcpc(
        &ws,
        &data_dir,
        &[
            "plugin",
            "init",
            plugin_scaffold_dir.to_str().unwrap(),
            "--kind",
            "knowledge-pack",
        ],
    );
    assert!(ok, "plugin init knowledge-pack failed: {val} / {err}");
    assert_eq!(val["kind"], "knowledge-pack");
    assert!(plugin_scaffold_dir.join("manifest.toml").is_file());
    assert!(plugin_scaffold_dir.join("pack/pack.toml").is_file());
    assert!(plugin_scaffold_dir.join("pack/LICENSE").is_file());

    // 1. Prepare a local wiki directory (OI-wiki style).
    std::fs::create_dir_all(local_wiki.join("docs/ds")).unwrap();
    std::fs::write(
        local_wiki.join("mkdocs.yml"),
        r#"site_name: Local Algo Wiki
docs_dir: docs
repo_url: https://github.com/example/algo-wiki
nav:
  - 数据结构:
      - 线段树: ds/seg.md
"#,
    )
    .unwrap();
    std::fs::write(
        local_wiki.join("docs/ds/seg.md"),
        r#"# 线段树

线段树是一种支持区间查询与修改的数据结构。

## 区间求和

使用分治思想维护区间和。

```cpp
int query(int p, int l, int r) { return 0; }
```

```python
def query(p, l, r):
    return 0
```
"#,
    )
    .unwrap();

    // 2. `xcpc info wiki mount`
    let (ok, val, err) = run_xcpc(
        &ws,
        &data_dir,
        &[
            "info",
            "wiki",
            "mount",
            local_wiki.to_str().unwrap(),
            "--name",
            "Local Algo Wiki",
        ],
    );
    assert!(ok, "wiki mount failed: {val} / {err}");
    let local_pack_id = val["pack"]["pack_id"].as_str().unwrap().to_owned();
    assert_eq!(val["pack"]["doc_count"], 1);

    // 3. `xcpc info wiki pack-build` + `import-pack`
    std::fs::create_dir_all(kpack_src.join("docs")).unwrap();
    std::fs::write(
        kpack_src.join("pack.toml"),
        r#"pack_id = "sample-kpack"
name = "Sample Knowledge Pack"
version = "1.0.0"
upstream_repo = "https://github.com/example/sample-kpack"
license = "CC-BY-SA-4.0"
layout_flavor = "flat_dir"
docs_dir = "docs"

[attribution]
title = "Sample Knowledge Pack"
author = "Sample Contributors"
source = "https://github.com/example/sample-kpack"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"
"#,
    )
    .unwrap();
    std::fs::write(
        kpack_src.join("LICENSE"),
        "Creative Commons Attribution-ShareAlike 4.0 International\n",
    )
    .unwrap();
    std::fs::write(
        kpack_src.join("docs/kmp.md"),
        "# KMP 算法\n\n前缀函数与线性时间字符串匹配。\n",
    )
    .unwrap();

    let (ok, val, err) = run_xcpc(
        &ws,
        &data_dir,
        &[
            "info",
            "wiki",
            "pack-build",
            kpack_src.to_str().unwrap(),
            "--out",
            kpack_out.to_str().unwrap(),
        ],
    );
    assert!(ok, "wiki pack-build failed: {val} / {err}");
    let archive_path = val["report"]["main_archive"].as_str().unwrap().to_owned();
    assert!(Path::new(&archive_path).is_file());

    let (ok, val, err) = run_xcpc(
        &ws,
        &data_dir,
        &["info", "wiki", "import-pack", &archive_path],
    );
    assert!(ok, "wiki import-pack failed: {val} / {err}");
    assert_eq!(val["pack"]["pack_id"], "sample-kpack");

    // 4. `list-packs`, `sync`, `search`, `toc`, `section`
    let (ok, val, err) = run_xcpc(&ws, &data_dir, &["info", "wiki", "list-packs"]);
    assert!(ok, "wiki list-packs failed: {val} / {err}");
    assert_eq!(val["packs"].as_array().unwrap().len(), 2);

    let (ok, val, err) = run_xcpc(&ws, &data_dir, &["info", "wiki", "sync", &local_pack_id]);
    assert!(ok, "wiki sync failed: {val} / {err}");
    assert_eq!(val["reports"].as_array().unwrap().len(), 1);

    let (ok, val, err) = run_xcpc(
        &ws,
        &data_dir,
        &["info", "wiki", "search", "线段树", "--pack", &local_pack_id],
    );
    assert!(ok, "wiki search failed: {val} / {err}");
    let hits = val["hits"].as_array().unwrap();
    assert!(!hits.is_empty());
    let doc_uid = hits[0]["doc_uid"].as_str().unwrap().to_owned();

    let (ok, val, err) = run_xcpc(&ws, &data_dir, &["info", "wiki", "toc", &doc_uid]);
    assert!(ok, "wiki toc failed: {val} / {err}");
    let sections = val["toc"]["sections"].as_array().unwrap();
    assert!(sections.len() >= 2);
    let sec_id = sections
        .iter()
        .find(|s| s["section_id"] != "intro")
        .unwrap()["section_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let (ok, val, err) = run_xcpc(
        &ws,
        &data_dir,
        &[
            "info",
            "wiki",
            "section",
            &doc_uid,
            &sec_id,
            "--lang",
            "cpp",
            "--max-chars",
            "200",
        ],
    );
    assert!(ok, "wiki section failed: {val} / {err}");
    let body = val["section"]["body_md"].as_str().unwrap();
    assert!(body.contains("int query"));
    assert!(!body.contains("def query"));

    // Seed a note linking the wiki page, then read it back through the CLI.
    std::fs::create_dir_all(ws.join("notes")).unwrap();
    std::fs::write(
        ws.join("notes/20261204-143000.md"),
        format!(
            "---
created: 2026-12-04T14:30:00+08:00
links:
  wikis: [\"{doc_uid}\"]
---

线段树记得开 4N 数组 #ds
"
        ),
    )
    .unwrap();
    let (ok, val, err) = run_xcpc(&ws, &data_dir, &["notes", "list", "--tag", "ds"]);
    assert!(ok, "notes list failed: {val} / {err}");
    assert_eq!(val["notes"].as_array().unwrap().len(), 1);
    let link = format!("wikis:{doc_uid}");
    let (ok, val, _) = run_xcpc(&ws, &data_dir, &["notes", "list", "--link", &link]);
    assert!(ok);
    assert_eq!(val["notes"][0]["tags"][0], "ds");
    let (ok, val, err) = run_xcpc(&ws, &data_dir, &["notes", "show", "20261204-143000"]);
    assert!(ok, "notes show failed: {val} / {err}");
    assert_eq!(val["note"]["body"], "线段树记得开 4N 数组 #ds");

    // 5. Verify all 5 read-only progressive MCP tools under `--read-only`.
    let mut child = Command::new(xcpc_bin())
        .arg("-w")
        .arg(&ws)
        .arg("--read-only")
        .arg("mcp")
        .env("XCPC_DATA_DIR", &data_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn xcpc mcp");

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let mut rpc = |id: u64, method: &str, params: Value| -> Value {
        let req = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    let _ = rpc(1, "initialize", json!({ "protocolVersion": "2025-11-25" }));

    // 5a. wiki_search (never returns full body_md, excerpt <= 180 chars)
    let r_search = rpc(
        2,
        "tools/call",
        json!({
            "name": "wiki_search",
            "arguments": { "query": "线段树", "limit": 5 }
        }),
    );
    assert_ne!(r_search["result"]["isError"], true, "{r_search}");
    let s_hits = r_search["result"]["structuredContent"]["hits"]
        .as_array()
        .unwrap();
    assert!(!s_hits.is_empty());
    assert!(s_hits[0].get("body_md").is_none());
    assert!(s_hits[0]["excerpt"].as_str().unwrap().chars().count() <= 181);

    // 5b. wiki_get_toc
    let r_toc = rpc(
        3,
        "tools/call",
        json!({
            "name": "wiki_get_toc",
            "arguments": { "doc_uid": doc_uid }
        }),
    );
    assert_ne!(r_toc["result"]["isError"], true, "{r_toc}");
    assert_eq!(r_toc["result"]["structuredContent"]["title"], "线段树");

    // 5c. wiki_get_section
    let r_sec = rpc(
        4,
        "tools/call",
        json!({
            "name": "wiki_get_section",
            "arguments": {
                "doc_uid": doc_uid,
                "section_id": sec_id,
                "include_intro": true,
                "code_lang": "cpp"
            }
        }),
    );
    assert_ne!(r_sec["result"]["isError"], true, "{r_sec}");
    assert!(
        r_sec["result"]["structuredContent"]["intro_md"]
            .as_str()
            .unwrap()
            .contains("区间查询")
    );

    // 5d. list_notes / read_note, and write_note refused under `--read-only`
    let r_notes = rpc(
        5,
        "tools/call",
        json!({
            "name": "list_notes",
            "arguments": { "query": "4N" }
        }),
    );
    assert_ne!(r_notes["result"]["isError"], true, "{r_notes}");
    assert_eq!(r_notes["result"]["structuredContent"]["total"], 1);
    let r_read = rpc(
        51,
        "tools/call",
        json!({ "name": "read_note", "arguments": { "id": "20261204-143000" } }),
    );
    assert_eq!(
        r_read["result"]["structuredContent"]["note"]["links"]["wikis"][0],
        doc_uid.as_str()
    );
    let r_write = rpc(
        52,
        "tools/call",
        json!({ "name": "write_note", "arguments": { "body": "x" } }),
    );
    assert_eq!(r_write["result"]["isError"], true, "{r_write}");

    // 5e. wiki_resolve_skill
    let r_skill = rpc(
        6,
        "tools/call",
        json!({
            "name": "wiki_resolve_skill",
            "arguments": { "skill_node_id": "segtree" }
        }),
    );
    assert_ne!(r_skill["result"]["isError"], true, "{r_skill}");
    assert_eq!(
        r_skill["result"]["structuredContent"]["skill_node_id"],
        "segtree"
    );
    assert!(
        !r_skill["result"]["structuredContent"]["docs"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    drop(stdin);
    let _ = child.wait();

    // 6. `xcpc info wiki remove`
    let (ok, val, err) = run_xcpc(&ws, &data_dir, &["info", "wiki", "remove", &local_pack_id]);
    assert!(ok, "wiki remove failed: {val} / {err}");
    assert_eq!(val["removed"], local_pack_id);
}
