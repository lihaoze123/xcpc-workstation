//! Integration tests for Phase 11A CLI (`xcpc env doctor|pch|setup`).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;

fn xcpc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_xcpc"))
}

fn run_xcpc_raw(
    cwd: &Path,
    data_dir: &Path,
    cache_dir: &Path,
    args: &[&str],
) -> (Option<i32>, String, String) {
    let out = Command::new(xcpc_bin())
        .current_dir(cwd)
        .args(args)
        .env_remove("XCPC_WORKSPACE")
        .env("XCPC_DATA_DIR", data_dir)
        .env("XCPC_CACHE_DIR", cache_dir)
        .output()
        .expect("spawn xcpc");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn run_xcpc_json(
    cwd: &Path,
    data_dir: &Path,
    cache_dir: &Path,
    args: &[&str],
) -> (Option<i32>, Value, String) {
    let mut full_args = vec!["--json"];
    full_args.extend_from_slice(args);
    let (code, stdout, stderr) = run_xcpc_raw(cwd, data_dir, cache_dir, &full_args);
    let parsed = serde_json::from_str::<Value>(&stdout)
        .unwrap_or_else(|_| json!({ "raw_stdout": stdout, "stderr": stderr }));
    (code, parsed, stderr)
}

#[test]
fn env_doctor_works_without_workspace_and_reports_structured_checks() {
    let tmp = TempDir::new().unwrap();
    let work_dir = tmp.path().join("outside");
    let data_dir = tmp.path().join("data");
    let cache_dir = tmp.path().join("cache");
    std::fs::create_dir_all(&work_dir).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&cache_dir).unwrap();

    // Global standalone call without any workspace.
    let (code, val, stderr) = run_xcpc_json(&work_dir, &data_dir, &cache_dir, &["env", "doctor"]);
    assert!(
        matches!(code, Some(0) | Some(1)),
        "unexpected exit code {code:?}: {val} / {stderr}"
    );
    let checks = val["report"]["checks"]
        .as_array()
        .expect("report.checks array");
    assert_eq!(checks.len(), 10, "expected 10 diagnostic checks");

    let overall = val["report"]["overall"].as_str().unwrap();
    if overall == "missing" {
        assert_eq!(code, Some(1));
        assert_eq!(val["ok"], false, "expected ok=false when missing: {val}");
    } else {
        assert_eq!(code, Some(0));
        assert_eq!(val["ok"], true, "expected ok=true when healthy: {val}");
    }

    // Human-readable output succeeds cleanly.
    let (human_code, human_stdout, human_stderr) =
        run_xcpc_raw(&work_dir, &data_dir, &cache_dir, &["env", "doctor"]);
    assert!(
        matches!(human_code, Some(0) | Some(1)),
        "unexpected human exit code {human_code:?}: {human_stderr}"
    );
    assert!(
        human_stdout.contains("Environment doctor:"),
        "expected summary header in stdout: {human_stdout}"
    );
}

#[test]
fn env_setup_preserves_existing_configs_and_inherits_workspace_snippets() {
    let tmp = TempDir::new().unwrap();
    let target_dir = tmp.path().join("project");
    let data_dir = tmp.path().join("data");
    let cache_dir = tmp.path().join("cache");
    std::fs::create_dir_all(target_dir.join(".vscode")).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&cache_dir).unwrap();

    // Seed existing user configs with unrelated keys and comments.
    std::fs::write(
        target_dir.join(".vscode/settings.json"),
        r#"{
  // User preference that must survive
  "editor.fontSize": 15,
  "custom.keepMe": true
}
"#,
    )
    .unwrap();
    std::fs::write(
        target_dir.join(".clangd"),
        "Diagnostics:\n  UnusedIncludes: Strict\n",
    )
    .unwrap();

    // Run `xcpc env setup --editor all --dir <tmp> --json` without a workspace.
    let (code, val, stderr) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "env",
            "setup",
            "--editor",
            "all",
            "--dir",
            target_dir.to_str().unwrap(),
            "--std",
            "c++20",
        ],
    );
    assert_eq!(code, Some(0), "env setup failed: {val} / {stderr}");
    assert_eq!(val["ok"], true);
    let files = val["report"]["files"].as_array().expect("files array");
    assert_eq!(
        files.len(),
        7,
        "expected 5 vscode + 2 clangd files: {files:?}"
    );

    // Verify existing user fields were preserved losslessly.
    let settings: Value = serde_json::from_str(
        &std::fs::read_to_string(target_dir.join(".vscode/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["editor.fontSize"], 15);
    assert_eq!(settings["custom.keepMe"], true);

    let clangd_raw = std::fs::read_to_string(target_dir.join(".clangd")).unwrap();
    assert!(
        clangd_raw.contains("UnusedIncludes: Strict"),
        "expected unrelated .clangd section preserved:\n{clangd_raw}"
    );
    assert!(
        clangd_raw.contains("-std=c++20"),
        "expected C++20 flag in .clangd:\n{clangd_raw}"
    );

    // Second run should be idempotent (`unchanged` for every file).
    let (code2, val2, stderr2) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "env",
            "setup",
            "--editor",
            "all",
            "--dir",
            target_dir.to_str().unwrap(),
            "--std",
            "c++20",
        ],
    );
    assert_eq!(
        code2,
        Some(0),
        "second env setup failed: {val2} / {stderr2}"
    );
    for f in val2["report"]["files"].as_array().unwrap() {
        assert_eq!(f["status"], "unchanged", "expected unchanged: {f}");
    }

    // Inside a workspace with `snippets/`, `env setup` automatically inherits `snippets/`.
    let ws = tmp.path().join("ws");
    xcpc_storage::init_workspace(&ws).unwrap();
    let snippets_dir = ws.join("snippets");
    std::fs::create_dir_all(&snippets_dir).unwrap();

    let (ws_code, ws_val, ws_err) = run_xcpc_json(
        &ws,
        &data_dir,
        &cache_dir,
        &["env", "setup", "--editor", "clangd"],
    );
    assert_eq!(
        ws_code,
        Some(0),
        "workspace env setup failed: {ws_val} / {ws_err}"
    );
    assert!(
        ws_val["report"]["snippets_dir"]
            .as_str()
            .is_some_and(|s| s.ends_with("snippets")),
        "expected snippets_dir inherited from workspace: {ws_val}"
    );
}

#[test]
fn env_read_only_rejects_mutating_subcommands() {
    let tmp = TempDir::new().unwrap();
    let target_dir = tmp.path().join("ro-target");
    let data_dir = tmp.path().join("data");
    let cache_dir = tmp.path().join("cache");
    std::fs::create_dir_all(&target_dir).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&cache_dir).unwrap();

    // `--read-only` rejects `env setup`
    let (code, val, _) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "--read-only",
            "env",
            "setup",
            "--editor",
            "all",
            "--dir",
            target_dir.to_str().unwrap(),
        ],
    );
    assert_eq!(code, Some(2), "expected exit 2 for read-only setup: {val}");
    assert_eq!(val["ok"], false);
    assert_eq!(val["error"]["code"], "read_only");
    assert!(
        !target_dir.join(".clangd").exists(),
        "read-only setup must not create files"
    );

    // `--read-only` rejects `env pch clean`
    let (code, val, _) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &["--read-only", "env", "pch", "clean", "--all"],
    );
    assert_eq!(
        code,
        Some(2),
        "expected exit 2 for read-only pch clean: {val}"
    );
    assert_eq!(val["ok"], false);
    assert_eq!(val["error"]["code"], "read_only");

    // `--read-only` rejects `env pch build`
    let (code, val, _) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &["--read-only", "env", "pch", "build"],
    );
    assert_eq!(
        code,
        Some(2),
        "expected exit 2 for read-only pch build: {val}"
    );
    assert_eq!(val["ok"], false);
    assert_eq!(val["error"]["code"], "read_only");
}

#[test]
fn env_pch_status_and_clean_work_without_workspace() {
    let tmp = TempDir::new().unwrap();
    let work_dir = tmp.path().join("outside");
    let data_dir = tmp.path().join("data");
    let cache_dir = tmp.path().join("cache");
    std::fs::create_dir_all(&work_dir).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&cache_dir).unwrap();

    let (code, val, stderr) = run_xcpc_json(
        &work_dir,
        &data_dir,
        &cache_dir,
        &["env", "pch", "status", "--std", "c++20"],
    );
    assert_eq!(code, Some(0), "env pch status failed: {val} / {stderr}");
    assert_eq!(val["ok"], true);
    assert_eq!(val["report"]["ready"], false);
    assert_eq!(val["report"]["entries"].as_array().unwrap().len(), 0);
    assert_eq!(val["report"]["total_size_bytes"], 0);

    let (clean_code, clean_val, clean_err) = run_xcpc_json(
        &work_dir,
        &data_dir,
        &cache_dir,
        &["env", "pch", "clean", "--all"],
    );
    assert_eq!(
        clean_code,
        Some(0),
        "env pch clean failed: {clean_val} / {clean_err}"
    );
    assert_eq!(clean_val["ok"], true);
    assert_eq!(clean_val["result"]["removed_count"], 0);
    assert_eq!(clean_val["result"]["freed_bytes"], 0);
}
