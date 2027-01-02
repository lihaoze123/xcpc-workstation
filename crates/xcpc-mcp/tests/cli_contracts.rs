//! Workflow-level integration tests for CLI automation contracts:
//! - JSON stdout purity and empty stderr in `--json` mode
//! - Top-level `"ok"` field matching process exit codes (`0` for `true`, `1`/`2` for `false`)
//! - Batch and single `package build --strict` subset rejection (`invalid_config`, exit `2`)
//! - Non-interactive `/dev/null` stdin guards on destructive confirmations (`unconfirmed`, exit `2`)

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

fn shared_test_cache_dir() -> PathBuf {
    let dir = std::env::var_os("XCPC_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn xcpc_bin() -> &'static str {
    env!("CARGO_BIN_EXE_xcpc")
}

fn run_xcpc_null_stdin(
    cwd: &Path,
    workspace: Option<&Path>,
    data_dir: &Path,
    cache_dir: &Path,
    args: &[&str],
) -> Output {
    let mut cmd = Command::new(xcpc_bin());
    cmd.current_dir(cwd)
        .env("XCPC_DATA_DIR", data_dir)
        .env("XCPC_CACHE_DIR", cache_dir)
        .env("XDG_DATA_HOME", data_dir)
        .env("XDG_CACHE_HOME", cache_dir)
        .env_remove("XCPC_WORKSPACE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(ws) = workspace {
        cmd.arg("-w").arg(ws);
    }
    cmd.args(args);
    cmd.output().expect("spawn xcpc")
}

fn parse_pure_json(out: &Output) -> (Option<i32>, Value) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.stderr.is_empty(),
        "expected empty stderr in --json mode, got:\n{stderr}"
    );
    let stdout = String::from_utf8(out.stdout.clone()).expect("stdout utf-8");
    let val: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("stdout was not a single valid JSON object ({e}):\n{stdout}"));
    assert!(
        val.is_object(),
        "expected top-level JSON object on stdout, got: {val}"
    );
    (out.status.code(), val)
}

fn has_cpp_compiler() -> bool {
    for bin in ["g++", "clang++"] {
        if Command::new(bin)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return true;
        }
    }
    false
}

#[test]
fn env_doctor_missing_compiler_exits_1_with_ok_false_and_empty_stderr() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    fs::create_dir_all(&data_dir).unwrap();

    let out = run_xcpc_null_stdin(
        tmp.path(),
        None,
        &data_dir,
        &cache_dir,
        &["--json", "env", "doctor", "--compiler", "/nonexistent/g++"],
    );
    let (code, val) = parse_pure_json(&out);
    assert_eq!(code, Some(1), "expected exit 1: {val}");
    assert_eq!(val["ok"], false, "expected ok=false: {val}");
    assert_eq!(val["report"]["overall"], "missing");
}

#[test]
fn practice_run_and_stress_failures_emit_ok_false_and_exit_1() {
    if !has_cpp_compiler() {
        eprintln!("skipping: no C++ compiler available");
        return;
    }

    let tmp = TempDir::new().unwrap();
    let work = tmp.path().join("work");
    let samples = work.join("samples");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    fs::create_dir_all(&samples).unwrap();
    fs::create_dir_all(&data_dir).unwrap();

    fs::write(samples.join("01.in"), "2 3\n").unwrap();
    fs::write(samples.join("01.ans"), "5\n").unwrap();

    let wa_cpp = work.join("wa.cpp");
    fs::write(
        &wa_cpp,
        "#include <iostream>\nint main(){ int a, b; if (std::cin >> a >> b) std::cout << (a - b) << '\\n'; }\n",
    )
    .unwrap();

    let run_out = run_xcpc_null_stdin(
        &work,
        None,
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "run",
            wa_cpp.to_str().unwrap(),
            "--samples",
            samples.to_str().unwrap(),
            "--no-pch",
        ],
    );
    let (run_code, run_val) = parse_pure_json(&run_out);
    assert_eq!(run_code, Some(1), "expected exit 1: {run_val}");
    assert_eq!(run_val["ok"], false, "expected ok=false: {run_val}");
    assert_eq!(run_val["report"]["ok"], false);

    let brute_cpp = work.join("brute.cpp");
    fs::write(
        &brute_cpp,
        "#include <iostream>\nint main(){ int a, b; if (std::cin >> a >> b) std::cout << (a + b) << '\\n'; }\n",
    )
    .unwrap();
    let gen_cpp = work.join("gen.cpp");
    fs::write(
        &gen_cpp,
        "#include <iostream>\nint main(){ std::cout << \"2 3\\n\"; }\n",
    )
    .unwrap();

    let stress_out = run_xcpc_null_stdin(
        &work,
        None,
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "stress",
            wa_cpp.to_str().unwrap(),
            brute_cpp.to_str().unwrap(),
            gen_cpp.to_str().unwrap(),
            "--max-iter",
            "5",
            "--no-pch",
        ],
    );
    let (stress_code, stress_val) = parse_pure_json(&stress_out);
    assert_eq!(stress_code, Some(1), "expected exit 1: {stress_val}");
    assert_eq!(stress_val["ok"], false, "expected ok=false: {stress_val}");
    assert_eq!(stress_val["report"]["found_counterexample"], true);
}

#[test]
fn package_build_strict_with_subset_exits_2_for_single_and_batch() {
    let tmp = TempDir::new().unwrap();
    let ws_dir = tmp.path().join("ws");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    fs::create_dir_all(&data_dir).unwrap();

    let ws = xcpc_storage::init_workspace(&ws_dir).unwrap();
    ws.create_problem("p1", "Problem 1").unwrap();
    ws.create_problem("p2", "Problem 2").unwrap();

    for args in [
        &[
            "--json", "package", "build", "p1", "--strict", "--tests", "1",
        ][..],
        &[
            "--json", "package", "build", "p1", "p2", "--strict", "--tests", "1",
        ][..],
        &[
            "--json",
            "package",
            "build",
            "p1",
            "p2",
            "--strict",
            "--solutions",
            "std",
        ][..],
    ] {
        let out = run_xcpc_null_stdin(tmp.path(), Some(&ws_dir), &data_dir, &cache_dir, args);
        let (code, val) = parse_pure_json(&out);
        assert_eq!(code, Some(2), "args={args:?} val={val}");
        assert_eq!(val["ok"], false, "args={args:?} val={val}");
        assert_eq!(
            val["error"]["code"], "invalid_config",
            "args={args:?} val={val}"
        );
    }
}

#[test]
fn package_stress_and_verify_external_failures_exit_1_with_ok_false() {
    if !has_cpp_compiler() {
        eprintln!("skipping: no C++ compiler available");
        return;
    }

    let tmp = TempDir::new().unwrap();
    let ws_dir = tmp.path().join("ws");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    fs::create_dir_all(&data_dir).unwrap();

    let ws = xcpc_storage::init_workspace(&ws_dir).unwrap();
    ws.create_problem("sum", "Sum").unwrap();

    let init = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &["--json", "package", "init", "sum"],
    );
    assert_eq!(parse_pure_json(&init).0, Some(0));

    let compose = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &["--json", "contest", "compose", "r1", "sum"],
    );
    assert_eq!(parse_pure_json(&compose).0, Some(0));

    let build = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &["--json", "package", "build", "sum"],
    );
    assert_eq!(parse_pure_json(&build).0, Some(0));

    let build_r1 = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &["--json", "package", "build", "sum", "--contest", "r1"],
    );
    assert_eq!(parse_pure_json(&build_r1).0, Some(0));

    // `package verify-external` with WA file -> exit 1, ok=false.
    let ext_dir = tmp.path().join("ext");
    fs::create_dir_all(&ext_dir).unwrap();
    let wa_ext = ext_dir.join("A.cpp");
    fs::write(
        &wa_ext,
        "#include <iostream>\nint main(){ long long a, b; std::cin >> a >> b; std::cout << (a - b) << '\\n'; }\n",
    )
    .unwrap();
    let ce_ext = ext_dir.join("ce.cpp");
    fs::write(&ce_ext, "int main( { broken }\n").unwrap();

    let pv_wa = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "package",
            "verify-external",
            "sum",
            wa_ext.to_str().unwrap(),
        ],
    );
    let (pv_wa_code, pv_wa_val) = parse_pure_json(&pv_wa);
    assert_eq!(pv_wa_code, Some(1), "expected exit 1 on WA: {pv_wa_val}");
    assert_eq!(pv_wa_val["ok"], false);

    let pv_ce = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "package",
            "verify-external",
            "sum",
            ce_ext.to_str().unwrap(),
        ],
    );
    let (pv_ce_code, pv_ce_val) = parse_pure_json(&pv_ce);
    assert_eq!(pv_ce_code, Some(1), "expected exit 1 on CE: {pv_ce_val}");
    assert_eq!(pv_ce_val["ok"], false);

    // `contest verify-external` with AC + unmatched file -> exit 1, ok=false.
    let contest_ext = tmp.path().join("contest-ext");
    fs::create_dir_all(&contest_ext).unwrap();
    fs::write(
        contest_ext.join("A.cpp"),
        "#include <iostream>\nint main(){ long long a, b; std::cin >> a >> b; std::cout << (a + b) << '\\n'; }\n",
    )
    .unwrap();
    fs::write(
        contest_ext.join("Z_unknown.cpp"),
        "int main(){ return 0; }\n",
    )
    .unwrap();

    let cv_unmatched = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "contest",
            "verify-external",
            "r1",
            contest_ext.to_str().unwrap(),
        ],
    );
    let (cv_code, cv_val) = parse_pure_json(&cv_unmatched);
    assert_eq!(cv_code, Some(1), "expected exit 1 on unmatched: {cv_val}");
    assert_eq!(cv_val["ok"], false);
    assert_eq!(cv_val["unmatched"].as_array().unwrap().len(), 1);

    // Removing unmatched file leaves only AC -> exit 0, ok=true.
    fs::remove_file(contest_ext.join("Z_unknown.cpp")).unwrap();
    let cv_pass = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "contest",
            "verify-external",
            "r1",
            contest_ext.to_str().unwrap(),
        ],
    );
    let (cv_pass_code, cv_pass_val) = parse_pure_json(&cv_pass);
    assert_eq!(
        cv_pass_code,
        Some(0),
        "expected exit 0 on all-AC: {cv_pass_val}"
    );
    assert_eq!(cv_pass_val["ok"], true);

    // Add WA solution to package for `package stress` (mutates package with wa.cpp + saved counterexample).
    fs::write(
        ws_dir.join("problems/sum/solutions/wa.cpp"),
        "#include <iostream>\nint main(){ long long a, b; std::cin >> a >> b; std::cout << (a - b) << '\\n'; }\n",
    )
    .unwrap();

    let stress_fail = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "package",
            "stress",
            "sum",
            "--gen",
            "gen_random",
            "--args",
            "-n 10 {i}",
            "--solutions",
            "wa",
            "--max-iter",
            "5",
        ],
    );
    let (sf_code, sf_val) = parse_pure_json(&stress_fail);
    assert_eq!(
        sf_code,
        Some(1),
        "expected exit 1 on counterexample: {sf_val}"
    );
    assert_eq!(sf_val["ok"], false);
    assert_eq!(sf_val["found_counterexample"], true);
}

#[test]
fn info_sync_source_failure_exits_1_with_ok_false_and_empty_stderr() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    fs::create_dir_all(&data_dir).unwrap();

    // Bind an ephemeral TCP port and immediately close it so the HTTP request fails immediately.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let dead_url = format!("http://127.0.0.1:{port}/dead-feed.xml");

    let add = run_xcpc_null_stdin(
        tmp.path(),
        None,
        &data_dir,
        &cache_dir,
        &[
            "--json",
            "info",
            "sources",
            "add-feed",
            &dead_url,
            "--name",
            "Dead Feed",
            "--ttl",
            "600",
        ],
    );
    assert_eq!(parse_pure_json(&add).0, Some(0));

    let sync = run_xcpc_null_stdin(
        tmp.path(),
        None,
        &data_dir,
        &cache_dir,
        &["--json", "info", "sync", "--force"],
    );
    let (code, val) = parse_pure_json(&sync);
    assert_eq!(
        code,
        Some(1),
        "expected exit 1 on failed source sync: {val}"
    );
    assert_eq!(val["ok"], false, "expected ok=false: {val}");
    let results = val["results"].as_array().unwrap();
    assert!(!results.is_empty());
    assert!(
        results.iter().any(|r| r["error"].is_string()),
        "expected at least one source error: {val}"
    );
}

#[test]
fn non_interactive_destructive_commands_fail_fast_with_empty_stderr_and_exit_2() {
    let tmp = TempDir::new().unwrap();
    let ws_dir = tmp.path().join("ws");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    fs::create_dir_all(&data_dir).unwrap();

    let ws = xcpc_storage::init_workspace(&ws_dir).unwrap();
    ws.create_problem("p1", "Problem 1").unwrap();
    ws.compose_contest("cup", &["p1".to_owned()], None).unwrap();
    // Create a minimal snapshot directory + frozen flag so `contest unfreeze` reaches confirmation.
    let mut cmeta = ws.load_contest("cup").unwrap().meta;
    cmeta.frozen = true;
    ws.save_contest_meta("cup", &cmeta).unwrap();
    fs::create_dir_all(ws_dir.join("contests/cup/snapshot/problems/p1")).unwrap();

    // 1. `xcpc --json problem delete p1` with `/dev/null` stdin
    let del_out = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &["--json", "problem", "delete", "p1"],
    );
    let (del_code, del_val) = parse_pure_json(&del_out);
    assert_eq!(del_code, Some(2), "expected exit 2: {del_val}");
    assert_eq!(del_val["ok"], false);
    assert_eq!(del_val["error"]["code"], "unconfirmed");
    assert!(ws_dir.join("problems/p1").is_dir());

    // 2. `xcpc --json contest unfreeze cup` with `/dev/null` stdin
    let unf_out = run_xcpc_null_stdin(
        tmp.path(),
        Some(&ws_dir),
        &data_dir,
        &cache_dir,
        &["--json", "contest", "unfreeze", "cup"],
    );
    let (unf_code, unf_val) = parse_pure_json(&unf_out);
    assert_eq!(unf_code, Some(2), "expected exit 2: {unf_val}");
    assert_eq!(unf_val["ok"], false);
    assert_eq!(unf_val["error"]["code"], "unconfirmed");
    assert!(ws_dir.join("contests/cup/snapshot").is_dir());
}
