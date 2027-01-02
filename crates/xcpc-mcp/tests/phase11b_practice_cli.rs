//! Integration tests for Phase 11B standalone competitor CLI:
//! `xcpc run`, `xcpc stress`, and `xcpc practice` (`open` / `new` / `list` / `listen`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

fn xcpc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_xcpc"))
}

fn shared_test_cache_dir() -> PathBuf {
    let dir = std::env::var_os("XCPC_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
    let _ = std::fs::create_dir_all(&dir);
    dir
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

fn has_cpp_compiler() -> bool {
    xcpc_judge::resolve_active_compiler(None).is_ok()
}

#[test]
fn standalone_run_supports_ac_wa_diff_local_stderr_and_bundle_without_workspace() {
    if !has_cpp_compiler() {
        eprintln!("skipping: no C++ compiler available");
        return;
    }

    let tmp = TempDir::new().unwrap();
    let work = tmp.path().join("standalone");
    let samples = work.join("samples");
    let lib_dir = work.join("lib");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    std::fs::create_dir_all(&samples).unwrap();
    std::fs::create_dir_all(&lib_dir).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();

    // Local header for `-I` + `--bundle`
    std::fs::write(
        lib_dir.join("add.hpp"),
        "#pragma once\ninline long long add_vals(long long a, long long b) { return a + b; }\n",
    )
    .unwrap();

    // Sample 1: AC; Sample 2: intentionally mismatched for WA test later
    std::fs::write(samples.join("01.in"), "2 3\n").unwrap();
    std::fs::write(samples.join("01.ans"), "5\n").unwrap();
    std::fs::write(samples.join("02.in"), "10 20\n").unwrap();
    std::fs::write(samples.join("02.ans"), "30\n").unwrap();

    // AC solution using `-DLOCAL` + `cerr` debug output (must not affect verdict)
    let ac_cpp = work.join("ac.cpp");
    std::fs::write(
        &ac_cpp,
        r#"#include <iostream>
#include "add.hpp"
int main() {
    long long a, b;
    if (!(std::cin >> a >> b)) return 0;
#ifdef LOCAL
    std::cerr << "debug_sum=" << add_vals(a, b) << "\n";
#endif
    std::cout << add_vals(a, b) << "\n";
    return 0;
}
"#,
    )
    .unwrap();

    let (code, val, stderr) = run_xcpc_json(
        &work,
        &data_dir,
        &cache_dir,
        &[
            "run",
            ac_cpp.to_str().unwrap(),
            "--samples",
            samples.to_str().unwrap(),
            "-I",
            lib_dir.to_str().unwrap(),
            "--no-pch",
            "--bundle",
        ],
    );
    assert_eq!(code, Some(0), "expected AC exit 0: {val} / {stderr}");
    assert_eq!(val["ok"], true);
    assert_eq!(val["report"]["ok"], true);
    assert_eq!(val["report"]["verdict"], "AC");
    assert_eq!(val["report"]["passed_cases"], 2);
    assert_eq!(val["report"]["total_cases"], 2);

    let cases = val["report"]["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    assert!(
        cases[0]["stderr"]
            .as_str()
            .unwrap_or("")
            .contains("debug_sum=5"),
        "expected -DLOCAL stderr captured separately: {cases:?}"
    );
    assert!(
        val["bundled"]["code"]
            .as_str()
            .unwrap_or("")
            .contains("add_vals"),
        "expected bundled code to inline add.hpp: {val}"
    );

    // WA solution: off-by-one -> exit 1 + structured line diff
    let wa_cpp = work.join("wa.cpp");
    std::fs::write(
        &wa_cpp,
        r#"#include <iostream>
int main() {
    long long a, b;
    if (!(std::cin >> a >> b)) return 0;
    std::cerr << "wa_trace\n";
    std::cout << (a + b + 1) << "\n";
    return 0;
}
"#,
    )
    .unwrap();

    let (wa_code, wa_val, wa_stderr) = run_xcpc_json(
        &work,
        &data_dir,
        &cache_dir,
        &[
            "run",
            wa_cpp.to_str().unwrap(),
            "--samples",
            samples.to_str().unwrap(),
            "--no-pch",
        ],
    );
    assert_eq!(
        wa_code,
        Some(1),
        "expected WA exit 1: {wa_val} / {wa_stderr}"
    );
    assert_eq!(wa_val["ok"], false);
    assert_eq!(wa_val["report"]["ok"], false);
    assert_eq!(wa_val["report"]["verdict"], "WA");
    let wa_cases = wa_val["report"]["cases"].as_array().unwrap();
    assert!(
        !wa_cases[0]["diff"].as_array().unwrap().is_empty(),
        "expected line-level diff on WA: {wa_cases:?}"
    );

    // Human-readable output includes diff and isolated stderr
    let (h_code, h_stdout, _) = run_xcpc_raw(
        &work,
        &data_dir,
        &cache_dir,
        &[
            "run",
            wa_cpp.to_str().unwrap(),
            "--samples",
            samples.to_str().unwrap(),
            "--no-pch",
        ],
    );
    assert_eq!(h_code, Some(1));
    assert!(
        h_stdout.contains("diff (expected vs actual):"),
        "expected diff in human output:\n{h_stdout}"
    );
    assert!(
        h_stdout.contains("wa_trace"),
        "expected stderr trace in human output:\n{h_stdout}"
    );
}

#[test]
fn practice_open_zero_arg_run_and_stress_save_hack() {
    if !has_cpp_compiler() {
        eprintln!("skipping: no C++ compiler available");
        return;
    }

    let tmp = TempDir::new().unwrap();
    let practice_root = tmp.path().join("practice");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    std::fs::create_dir_all(&data_dir).unwrap();

    // 1. `xcpc practice open codeforces:1999A --dir <root> --json`
    let (code, val, stderr) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "practice",
            "open",
            "codeforces:1999A",
            "--dir",
            practice_root.to_str().unwrap(),
            "--title",
            "A+B Again?",
        ],
    );
    assert_eq!(code, Some(0), "practice open failed: {val} / {stderr}");
    assert_eq!(val["ok"], true);
    assert_eq!(val["problem"]["rel_path"], "cf/1999/A");
    assert_eq!(val["problem"]["meta"]["problem_key"], "codeforces:1999A");
    assert_eq!(val["problem"]["main_cpp_created"], true);

    let prob_dir = practice_root.join("cf/1999/A");
    assert!(prob_dir.join("meta.toml").is_file());
    assert!(prob_dir.join("main.cpp").is_file());

    // Write a solution that passes sample (small n <= 5) but fails stress for n == 7
    let sol_src = r#"#include <iostream>
int main() {
    int n;
    if (!(std::cin >> n)) return 0;
    if (n == 7) {
        std::cout << (n * 2 + 1) << "\n";
    } else {
        std::cout << (n * 2) << "\n";
    }
    return 0;
}
"#;
    std::fs::write(prob_dir.join("main.cpp"), sol_src).unwrap();
    std::fs::write(prob_dir.join("samples/01.in"), "3\n").unwrap();
    std::fs::write(prob_dir.join("samples/01.ans"), "6\n").unwrap();

    // Re-opening must NOT overwrite main.cpp
    let (re_code, re_val, _) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "practice",
            "open",
            "codeforces:1999A",
            "--dir",
            practice_root.to_str().unwrap(),
        ],
    );
    assert_eq!(re_code, Some(0));
    assert_eq!(re_val["problem"]["main_cpp_created"], false);
    assert_eq!(
        std::fs::read_to_string(prob_dir.join("main.cpp")).unwrap(),
        sol_src
    );

    // 2. Zero-arg `xcpc run --no-pch --json` inside `cf/1999/A`
    let (run_code, run_val, run_err) =
        run_xcpc_json(&prob_dir, &data_dir, &cache_dir, &["run", "--no-pch"]);
    assert_eq!(
        run_code,
        Some(0),
        "zero-arg run failed: {run_val} / {run_err}"
    );
    assert_eq!(run_val["ok"], true);
    assert_eq!(run_val["report"]["verdict"], "AC");
    assert_eq!(run_val["report"]["passed_cases"], 1);

    // 3. Populate `stress/brute.cpp` and `stress/gen.cpp`, then zero-arg `xcpc stress --save-hack`
    let stress_dir = prob_dir.join("stress");
    std::fs::create_dir_all(&stress_dir).unwrap();
    std::fs::write(
        stress_dir.join("brute.cpp"),
        r#"#include <iostream>
int main() {
    int n;
    if (!(std::cin >> n)) return 0;
    std::cout << (n * 2) << "\n";
    return 0;
}
"#,
    )
    .unwrap();
    std::fs::write(
        stress_dir.join("gen.cpp"),
        r#"#include <cstdlib>
#include <iostream>
int main(int argc, char** argv) {
    int seed = (argc > 1) ? std::atoi(argv[argc - 1]) : 1;
    std::cout << seed << "\n";
    return 0;
}
"#,
    )
    .unwrap();

    let hack_target = prob_dir.join("hack.in");
    let (st_code, st_val, st_err) = run_xcpc_json(
        &prob_dir,
        &data_dir,
        &cache_dir,
        &[
            "stress",
            "--no-pch",
            "--max-iter",
            "20",
            "--save-hack",
            hack_target.to_str().unwrap(),
        ],
    );
    assert_eq!(
        st_code,
        Some(1),
        "expected counterexample exit 1: {st_val} / {st_err}"
    );
    assert_eq!(st_val["ok"], false);
    assert_eq!(st_val["report"]["found_counterexample"], true);
    assert_eq!(st_val["report"]["counterexample"]["seed"], 7);
    assert!(hack_target.is_file(), "expected hack.in to be written");
    assert!(
        prob_dir.join("hack.ans").is_file(),
        "expected hack.ans to be written"
    );
    assert_eq!(std::fs::read_to_string(&hack_target).unwrap().trim(), "7");
    assert_eq!(
        std::fs::read_to_string(prob_dir.join("hack.ans"))
            .unwrap()
            .trim(),
        "14"
    );

    // Also test `--save-to-samples` appending `02.in` / `02.ans`
    let (st2_code, st2_val, st2_err) = run_xcpc_json(
        &prob_dir,
        &data_dir,
        &cache_dir,
        &[
            "stress",
            "--no-pch",
            "--max-iter",
            "20",
            "--save-to-samples",
        ],
    );
    assert_eq!(
        st2_code,
        Some(1),
        "save-to-samples failed: {st2_val} / {st2_err}"
    );
    assert!(prob_dir.join("samples/02.in").is_file());
    assert!(prob_dir.join("samples/02.ans").is_file());
}

#[test]
fn practice_new_list_and_read_only_guards() {
    let tmp = TempDir::new().unwrap();
    let practice_root = tmp.path().join("practice");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    std::fs::create_dir_all(&data_dir).unwrap();

    // `practice new` custom problem
    let (c1, v1, err1) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "practice",
            "new",
            "two-sum",
            "--title",
            "Two Sum",
            "--dir",
            practice_root.to_str().unwrap(),
        ],
    );
    assert_eq!(c1, Some(0), "practice new failed: {v1} / {err1}");
    assert_eq!(v1["problem"]["rel_path"], "custom/two-sum");
    assert_eq!(v1["problem"]["meta"]["title"], "Two Sum");

    // `practice open` another platform problem
    let (c2, v2, err2) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "practice",
            "open",
            "luogu:P1001",
            "--dir",
            practice_root.to_str().unwrap(),
        ],
    );
    assert_eq!(c2, Some(0), "practice open luogu failed: {v2} / {err2}");
    assert_eq!(v2["problem"]["rel_path"], "luogu/P1001");

    // `practice list --json` (allowed even with `--read-only`)
    let (cl, vl, errl) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "--read-only",
            "practice",
            "list",
            "--dir",
            practice_root.to_str().unwrap(),
        ],
    );
    assert_eq!(cl, Some(0), "practice list failed: {vl} / {errl}");
    assert_eq!(vl["ok"], true);
    let problems = vl["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 2);

    // `--group luogu` filters cleanly
    let (cg, vg, _) = run_xcpc_json(
        tmp.path(),
        &data_dir,
        &cache_dir,
        &[
            "practice",
            "list",
            "--dir",
            practice_root.to_str().unwrap(),
            "--group",
            "luogu",
        ],
    );
    assert_eq!(cg, Some(0));
    let filtered = vg["problems"].as_array().unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0]["meta"]["problem_key"], "luogu:P1001");

    // `--read-only` rejects `practice open`, `practice new`, `practice listen`, and `stress --save-hack`
    for args in [
        vec![
            "--read-only",
            "practice",
            "open",
            "codeforces:2000A",
            "--dir",
            practice_root.to_str().unwrap(),
        ],
        vec![
            "--read-only",
            "practice",
            "new",
            "blocked-prob",
            "--dir",
            practice_root.to_str().unwrap(),
        ],
        vec![
            "--read-only",
            "practice",
            "listen",
            "--port",
            "0",
            "--once",
            "--dir",
            practice_root.to_str().unwrap(),
        ],
        vec!["--read-only", "stress", "--save-hack", "hack.in"],
    ] {
        let (code, val, _) = run_xcpc_json(tmp.path(), &data_dir, &cache_dir, &args);
        assert_eq!(code, Some(2), "expected exit 2 for {args:?}: {val}");
        assert_eq!(val["ok"], false);
        assert_eq!(val["error"]["code"], "read_only");
    }
}

#[test]
fn practice_listen_once_receives_companion_post_over_localhost() {
    let tmp = TempDir::new().unwrap();
    let practice_root = tmp.path().join("practice");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    std::fs::create_dir_all(&data_dir).unwrap();

    let mut child = Command::new(xcpc_bin())
        .current_dir(tmp.path())
        .args([
            "--json",
            "practice",
            "listen",
            "--port",
            "0",
            "--once",
            "--dir",
            practice_root.to_str().unwrap(),
        ])
        .env_remove("XCPC_WORKSPACE")
        .env("XCPC_DATA_DIR", &data_dir)
        .env("XCPC_CACHE_DIR", &cache_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn xcpc practice listen");

    // Read the first stderr line to discover the OS-assigned ephemeral port.
    let stderr = child.stderr.take().expect("piped stderr");
    let mut reader = BufReader::new(stderr);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read listening line");
    let port_str = line
        .trim()
        .strip_prefix("Listening on http://127.0.0.1:")
        .unwrap_or_else(|| panic!("unexpected listen banner: {line:?}"));
    let port: u16 = port_str.parse().expect("valid ephemeral port");
    assert!(port > 0);

    // Send a real Competitive Companion HTTP POST to 127.0.0.1:<port>
    let payload = json!({
        "name": "A. Watermelon",
        "group": "Codeforces - Codeforces Beta Round 4 (Div. 2 Only)",
        "url": "https://codeforces.com/contest/4/problem/A",
        "timeLimit": 1000,
        "memoryLimit": 64,
        "tests": [
            { "input": "8\n", "output": "YES\n" },
            { "input": "3\n", "output": "NO\n" }
        ]
    })
    .to_string();

    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to companion port");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let req = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut http_resp = String::new();
    stream.read_to_string(&mut http_resp).unwrap();
    assert!(
        http_resp.starts_with("HTTP/1.1 200 OK"),
        "expected HTTP 200 OK, got:\n{http_resp}"
    );

    let output = child.wait_with_output().expect("wait for listener");
    assert_eq!(
        output.status.code(),
        Some(0),
        "listener exited non-zero: {}",
        String::from_utf8_lossy(&output.stdout)
    );

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let val: Value = serde_json::from_str(&stdout_str)
        .unwrap_or_else(|e| panic!("invalid JSON stdout ({e}): {stdout_str}"));
    assert_eq!(val["ok"], true);
    assert_eq!(val["port"], port);
    assert_eq!(val["problem"]["rel_path"], "cf/4/A");
    assert_eq!(val["problem"]["meta"]["problem_key"], "codeforces:4A");
    assert_eq!(val["problem"]["meta"]["time_limit_ms"], 1000);
    assert_eq!(val["problem"]["meta"]["memory_limit_mb"], 64);
    assert_eq!(val["problem"]["sample_count"], 2);
    assert_eq!(val["problem"]["main_cpp_created"], true);

    let prob_dir = practice_root.join("cf/4/A");
    assert!(prob_dir.join("meta.toml").is_file());
    assert!(prob_dir.join("main.cpp").is_file());
    assert_eq!(
        std::fs::read_to_string(prob_dir.join("samples/01.in")).unwrap(),
        "8\n"
    );
    assert_eq!(
        std::fs::read_to_string(prob_dir.join("samples/02.ans")).unwrap(),
        "NO\n"
    );
}

/// Phase 11C: inside a workspace, `practice open` lists the problem in 做题 as 待做.
#[test]
fn practice_open_in_workspace_records_todo() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    std::fs::create_dir_all(&data_dir).unwrap();
    xcpc_storage::init_training_workspace(ws.to_str().unwrap(), None).unwrap();

    let (code, v, err) = run_xcpc_json(
        &ws,
        &data_dir,
        &cache_dir,
        &[
            "-w",
            ws.to_str().unwrap(),
            "practice",
            "open",
            "luogu:P1001",
            "--title",
            "A+B",
        ],
    );
    assert_eq!(code, Some(0), "{v} / {err}");
    assert_eq!(v["problem"]["rel_path"], "luogu/P1001");
    let logs = std::fs::read_to_string(ws.join("training/logs.jsonl")).unwrap();
    assert!(logs.contains("\"todo\""), "{logs}");
    assert!(logs.contains("P1001"), "{logs}");
}

#[test]
fn run_in_workspace_brings_snippets_header_up_to_date_and_bundles_used_snippets() {
    if !has_cpp_compiler() {
        eprintln!("skipping: no C++ compiler available");
        return;
    }
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let data_dir = tmp.path().join("data");
    let cache_dir = shared_test_cache_dir();
    std::fs::create_dir_all(&data_dir).unwrap();
    xcpc_storage::init_training_workspace(ws.to_str().unwrap(), None).unwrap();
    for (slug, code) in [
        (
            "dsu",
            "#pragma once\nstruct DSU { int n; explicit DSU(int n): n(n) {} };\n",
        ),
        ("fenwick", "#pragma once\nstruct Fenwick { int n; };\n"),
    ] {
        let dir = ws.join("snippets").join(slug);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("snippet.toml"), format!("title = \"{slug}\"\n")).unwrap();
        std::fs::write(dir.join("code.hpp"), code).unwrap();
    }
    let w = ws.to_str().unwrap();
    let (code, v, err) = run_xcpc_json(
        &ws,
        &data_dir,
        &cache_dir,
        &["-w", w, "practice", "new", "dsu-demo"],
    );
    assert_eq!(code, Some(0), "{v} / {err}");
    let dir = PathBuf::from(v["problem"]["dir"].as_str().unwrap());
    std::fs::write(dir.join("samples/01.in"), "").unwrap();
    std::fs::write(dir.join("samples/01.ans"), "3\n").unwrap();
    std::fs::write(
        dir.join("main.cpp"),
        "#include \"snippets.h\"\nusing namespace std;\nint main() { DSU d(3); cout << d.n << '\\n'; }\n",
    )
    .unwrap();

    let (code, v, err) = run_xcpc_json(&dir, &data_dir, &cache_dir, &["-w", w, "run", "--bundle"]);
    assert_eq!(code, Some(0), "{v} / {err}");
    assert!(ws.join(".xcpc/cache/snippets-header/snippets.h").is_file());
    assert!(!ws.join("snippets/snippets.h").exists());
    let bundled = v["bundled"]["code"].as_str().unwrap();
    assert!(
        bundled.contains("struct DSU") && !bundled.contains("Fenwick"),
        "{bundled}"
    );
}
