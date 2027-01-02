//! End-to-end and unit tests for functional grader interactive problems (Spec §7.1):
//! - `grader/` discovery, package hash, and `samples/` auto-include skipping
//! - `-I <problem>/grader` header isolation, C++ standard negotiation, Level 1 cache invalidation
//! - Single-process functional interactive with `[[subtask]]` + `quitp`
//! - Dual-process functional interactive (`grader/grader.cpp` + `interactor.cpp`, ILE, transcript)
//! - Dual-process multi-run functional communication (`runs = 2`)
//! - `sample_grader_compile` strict verification gate
//! - Scaffolding (`--grader`, `--grader --interactive`, `--sample-grader`)
//! - Stress testing, ASan+UBSan sanitize, and external tester submissions
//! - `grader/` CRUD and workspace path validation

use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;
use xcpc_judge::{
    BuildMode, BuildOptions, ExternalRunOptions, GateStatus, InitPackageOptions, PackageSourceKind,
    SanitizeOptions, SanitizerStatus, StressOptions, Verdict, build_package, compute_package_hash,
    create_package_source, delete_grader_dir, delete_package_source, detect_toolchain,
    enable_grader_mode, expand_tests, find_grader_headers, find_grader_source,
    find_sample_grader_source, init_package_with_options, inspect_package, probe_sanitizer_support,
    read_package_source, rename_grader_header, resolve_active_compiler,
    run_external_solutions_for_problem, sanitize_package, stress_package, write_package_source,
};
use xcpc_storage::{Workspace, init_workspace};

fn has_compiler() -> bool {
    detect_toolchain(None).active.is_some()
}

fn shared_test_cache_dir() -> PathBuf {
    let dir = std::env::var_os("XCPC_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn setup_problem(slug: &str, problem_toml: &str) -> (TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    let pdir = dir.path().join("problems").join(slug);
    fs::create_dir_all(&pdir).unwrap();
    fs::write(pdir.join("problem.toml"), problem_toml).unwrap();
    fs::write(
        pdir.join("statement.md"),
        "Functional problem.\n\n## 实现细节\n\nImplement the required function.\n",
    )
    .unwrap();
    (dir, ws)
}

fn write_file(ws: &Workspace, rel: &str, content: &str) {
    ws.write(rel, content.as_bytes()).unwrap();
}

#[test]
fn grader_discovery_hash_and_samples_skip() {
    let (_dir, ws) = setup_problem(
        "disc",
        r#"
title = "Discovery"

[[test]]
file = "tests/01.in"
"#,
    );
    let prob_dir = ws.resolve("problems/disc").unwrap();
    write_file(&ws, "problems/disc/samples/01.in", "1 2\n");
    write_file(&ws, "problems/disc/tests/01.in", "3 4\n");

    // Without grader/grader.cpp, samples/01.in is auto-included.
    let meta = ws.load_problem_meta("disc").unwrap();
    let tests_before = expand_tests(&prob_dir, &meta).unwrap();
    assert_eq!(tests_before.len(), 2);
    assert!(tests_before[0].is_sample);

    assert!(find_grader_source(&prob_dir).is_none());
    assert!(find_sample_grader_source(&prob_dir).is_none());
    assert!(find_grader_headers(&prob_dir).is_empty());

    // Add grader files (including unsorted headers and an ignored .txt file).
    write_file(&ws, "problems/disc/grader/z_extra.hpp", "#pragma once\n");
    write_file(&ws, "problems/disc/grader/a_api.h", "#pragma once\n");
    write_file(&ws, "problems/disc/grader/notes.txt", "ignored\n");
    write_file(&ws, "problems/disc/grader/grader.20.cpp", "int main(){}\n");
    write_file(
        &ws,
        "problems/disc/grader/sample_grader.cpp",
        "int main(){}\n",
    );

    let (_, g_rel, _) = find_grader_source(&prob_dir).unwrap();
    assert_eq!(g_rel, "grader/grader.20.cpp");
    let (_, sg_rel, _) = find_sample_grader_source(&prob_dir).unwrap();
    assert_eq!(sg_rel, "grader/sample_grader.cpp");
    let headers: Vec<String> = find_grader_headers(&prob_dir)
        .into_iter()
        .map(|(_, rel)| rel)
        .collect();
    assert_eq!(headers, vec!["grader/a_api.h", "grader/z_extra.hpp"]);

    // With grader/grader.*, samples/ auto-include is skipped.
    let tests_after = expand_tests(&prob_dir, &meta).unwrap();
    assert_eq!(tests_after.len(), 1);
    assert!(!tests_after[0].is_sample);

    // Hash reacts to changes in grader.20.cpp, sample_grader.cpp, and headers.
    let h0 = compute_package_hash(&ws, "disc").unwrap();
    write_file(
        &ws,
        "problems/disc/grader/a_api.h",
        "#pragma once\nint f();\n",
    );
    let h1 = compute_package_hash(&ws, "disc").unwrap();
    assert_ne!(h0, h1);

    write_file(
        &ws,
        "problems/disc/grader/sample_grader.cpp",
        "int main(){return 0;}\n",
    );
    let h2 = compute_package_hash(&ws, "disc").unwrap();
    assert_ne!(h1, h2);

    write_file(
        &ws,
        "problems/disc/grader/grader.20.cpp",
        "int main(){return 0;}\n",
    );
    let h3 = compute_package_hash(&ws, "disc").unwrap();
    assert_ne!(h2, h3);
}

#[test]
fn header_isolation_cpp_std_negotiation_and_cache_invalidation() {
    if !has_compiler() {
        return;
    }
    let cache_dir = shared_test_cache_dir();
    let (_dir, ws) = setup_problem(
        "iso",
        r#"
title = "Isolation & Cache"

[[test]]
file = "tests/01.in"

[solutions.std]
main = true
"#,
    );
    write_file(&ws, "problems/iso/tests/01.in", "5\n");
    write_file(&ws, "problems/iso/root_secret.h", "#define SECRET 42\n");
    write_file(
        &ws,
        "problems/iso/grader/api.h",
        "#pragma once\nconstexpr int kOffset = 10;\nint solve(int x);\n",
    );
    // Grader is .23.cpp, solution is .17.cpp -> negotiated std is C++23.
    write_file(
        &ws,
        "problems/iso/grader/grader.23.cpp",
        r#"#include "api.h"
#include <iostream>
#if __cplusplus < 202100L
#error "expected C++23 negotiation"
#endif
int main() {
    int x = 0;
    if (std::cin >> x) std::cout << solve(x) << '\n';
    return 0;
}
"#,
    );
    write_file(
        &ws,
        "problems/iso/solutions/std.17.cpp",
        r#"#include "api.h"
int solve(int x) { return x + kOffset; }
"#,
    );

    let opts = BuildOptions {
        mode: BuildMode::Debug,
        cache_dir: Some(cache_dir),
        ..Default::default()
    };
    let r1 = build_package(&ws, "iso", &opts, None, None).unwrap();
    assert!(r1.ok, "build 1 failed: {:?}", r1.compile_failures);
    assert_eq!(r1.grader.as_deref(), Some("grader/grader.23.cpp"));
    assert_eq!(r1.grader_headers, vec!["grader/api.h"]);
    let ans1 = fs::read_to_string(
        xcpc_judge::build_dir_for(&ws, "iso")
            .join("tests")
            .join("001.ans"),
    )
    .unwrap();
    assert_eq!(ans1.trim(), "15");

    // Modify header -> Level 1 compile cache MUST invalidate immediately.
    write_file(
        &ws,
        "problems/iso/grader/api.h",
        "#pragma once\nconstexpr int kOffset = 100;\nint solve(int x);\n",
    );
    let r2 = build_package(&ws, "iso", &opts, None, None).unwrap();
    assert!(r2.ok, "build 2 failed: {:?}", r2.compile_failures);
    let ans2 = fs::read_to_string(
        xcpc_judge::build_dir_for(&ws, "iso")
            .join("tests")
            .join("001.ans"),
    )
    .unwrap();
    assert_eq!(ans2.trim(), "105");

    // Solution trying to `#include "testlib.h"` or `"root_secret.h"` MUST fail to compile!
    write_file(
        &ws,
        "problems/iso/solutions/std.17.cpp",
        r#"#include "testlib.h"
#include "api.h"
int solve(int x) { return x + kOffset; }
"#,
    );
    let r3 = build_package(&ws, "iso", &opts, None, None).unwrap();
    assert!(!r3.ok);
    assert!(!r3.compile_failures.is_empty());
    // Relative path preserved in diagnostics.
    assert!(
        r3.compile_failures[0]
            .diagnostics
            .iter()
            .any(|d| d.file.as_deref() == Some("solutions/std.17.cpp")),
        "expected relative path in diagnostics: {:?}",
        r3.compile_failures[0].diagnostics
    );

    write_file(
        &ws,
        "problems/iso/solutions/std.17.cpp",
        r#"#include "root_secret.h"
#include "api.h"
int solve(int x) { return x + SECRET; }
"#,
    );
    let r4 = build_package(&ws, "iso", &opts, None, None).unwrap();
    assert!(!r4.ok);
    assert!(!r4.compile_failures.is_empty());
}

#[test]
fn single_process_functional_with_subtasks_and_quitp() {
    if !has_compiler() {
        return;
    }
    let cache_dir = shared_test_cache_dir();
    let (_dir, ws) = setup_problem(
        "sp-oi",
        r#"
title = "Single Process Functional OI"

[limits]
time = "1s"
memory = "256MB"

[[subtask]]
id = "1"
score = 40
scoring = "min"

[[subtask]]
id = "2"
score = 60
depends = ["1"]
scoring = "min"

[[test]]
file = "tests/01.in"
subtask = "1"

[[test]]
file = "tests/02.in"
subtask = "2"

[solutions.std]
main = true

[solutions.partial]
score = 70

[solutions.wa]
expect = "WA"
score = 0
"#,
    );
    write_file(&ws, "problems/sp-oi/tests/01.in", "10\n");
    write_file(&ws, "problems/sp-oi/tests/02.in", "100\n");
    write_file(&ws, "problems/sp-oi/tests/validator/valid/01.in", "10\n");
    write_file(&ws, "problems/sp-oi/tests/validator/invalid/01.in", "-5\n");
    write_file(
        &ws,
        "problems/sp-oi/validator.cpp",
        r#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 1000, "n");
    inf.readEoln();
    inf.readEof();
    return 0;
}
"#,
    );
    write_file(
        &ws,
        "problems/sp-oi/checker.cpp",
        r#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    double r = ouf.readDouble(0.0, 1.0, "ratio");
    if (r >= 0.999999) quitf(_ok, "full");
    if (r > 0.0) quitp(r, "partial %.2f", r);
    quitf(_wa, "zero");
}
"#,
    );
    // Custom checker self-tests required for strict verify.
    write_file(&ws, "problems/sp-oi/tests/checker/ok-1/in", "10\n");
    write_file(&ws, "problems/sp-oi/tests/checker/ok-1/ans", "1.0\n");
    write_file(&ws, "problems/sp-oi/tests/checker/ok-1/out", "1.0\n");
    write_file(&ws, "problems/sp-oi/tests/checker/wa-1/in", "10\n");
    write_file(&ws, "problems/sp-oi/tests/checker/wa-1/ans", "1.0\n");
    write_file(&ws, "problems/sp-oi/tests/checker/wa-1/out", "0.0\n");

    write_file(
        &ws,
        "problems/sp-oi/grader/sp_oi.h",
        "#pragma once\nint eval_n(int n);\n",
    );
    write_file(
        &ws,
        "problems/sp-oi/grader/grader.cpp",
        r#"#include "sp_oi.h"
#include <iostream>
int main() {
    int n = 0;
    if (!(std::cin >> n)) return 1;
    int got = eval_n(n);
    if (got == n) std::cout << "1.0\n";
    else if (got == n / 2) std::cout << "0.5\n";
    else std::cout << "0.0\n";
    return 0;
}
"#,
    );
    write_file(
        &ws,
        "problems/sp-oi/solutions/std.cpp",
        "#include \"sp_oi.h\"\nint eval_n(int n) { return n; }\n",
    );
    write_file(
        &ws,
        "problems/sp-oi/solutions/partial.cpp",
        "#include \"sp_oi.h\"\nint eval_n(int n) { return n <= 10 ? n : n / 2; }\n",
    );
    write_file(
        &ws,
        "problems/sp-oi/solutions/wa.cpp",
        "#include \"sp_oi.h\"\nint eval_n(int n) { (void)n; return 0; }\n",
    );

    let opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir),
        ..Default::default()
    };
    let report = build_package(&ws, "sp-oi", &opts, None, None).unwrap();
    assert!(
        report.verified,
        "verify failed: gates={:?} diags={:?}",
        report.gates, report.diagnostics
    );
    let partial = report
        .solutions
        .iter()
        .find(|s| s.name == "partial")
        .unwrap();
    assert_eq!(partial.total_score, Some(70.0));
}

#[test]
fn dual_process_functional_interactive_with_ile_and_transcript() {
    if !has_compiler() {
        return;
    }
    let cache_dir = shared_test_cache_dir();
    let (_dir, ws) = setup_problem(
        "dp-func",
        r#"
title = "Dual Process Functional"

[limits]
time = "1s"
memory = "256MB"

[[test]]
file = "tests/01.in"

[solutions.std]
main = true

[solutions.wa]
expect = "WA"

[solutions.ile]
expect = "ILE"
"#,
    );
    write_file(&ws, "problems/dp-func/tests/01.in", "10 7\n");
    write_file(
        &ws,
        "problems/dp-func/grader/dp_func.h",
        "#pragma once\nint query(int x);\nint guess(int n);\n",
    );
    write_file(
        &ws,
        "problems/dp-func/grader/grader.cpp",
        r#"#include "dp_func.h"
#include <cstdio>
#include <cstdlib>
int query(int x) {
    std::printf("? %d\n", x);
    std::fflush(stdout);
    int r = 0;
    if (std::scanf("%d", &r) != 1) std::exit(0);
    return r;
}
int main() {
    int n = 0;
    if (std::scanf("%d", &n) != 1) return 0;
    int ans = guess(n);
    std::printf("! %d\n", ans);
    std::fflush(stdout);
    return 0;
}
"#,
    );
    write_file(
        &ws,
        "problems/dp-func/interactor.cpp",
        r#"#include "testlib.h"
#include <iostream>
#include <string>
int main(int argc, char* argv[]) {
    registerInteraction(argc, argv);
    int n = inf.readInt();
    int secret = inf.readInt();
    std::cout << n << std::endl;
    while (true) {
        std::string op = ouf.readToken();
        if (op == "?") {
            int x = ouf.readInt();
            std::cout << (x < secret ? -1 : (x > secret ? 1 : 0)) << std::endl;
        } else if (op == "!") {
            int ans = ouf.readInt();
            if (ans != secret) quitf(_wa, "expected %d got %d", secret, ans);
            quitf(_ok, "ok");
        } else {
            quitf(_wa, "bad op");
        }
    }
}
"#,
    );
    write_file(
        &ws,
        "problems/dp-func/solutions/std.cpp",
        r#"#include "dp_func.h"
int guess(int n) {
    int lo = 1, hi = n;
    while (lo < hi) {
        int mid = (lo + hi) / 2;
        int r = query(mid);
        if (r == 0) return mid;
        if (r < 0) lo = mid + 1; else hi = mid - 1;
    }
    return lo;
}
"#,
    );
    write_file(
        &ws,
        "problems/dp-func/solutions/wa.cpp",
        "#include \"dp_func.h\"\nint guess(int n) { (void)n; return 1; }\n",
    );
    // Sleeps without talking -> triggers ILE.
    write_file(
        &ws,
        "problems/dp-func/solutions/ile.cpp",
        r#"#include "dp_func.h"
#include <thread>
#include <chrono>
int guess(int n) {
    (void)n;
    std::this_thread::sleep_for(std::chrono::seconds(10));
    return 1;
}
"#,
    );

    let opts = BuildOptions {
        mode: BuildMode::Debug,
        cache_dir: Some(cache_dir),
        ..Default::default()
    };
    let report = build_package(&ws, "dp-func", &opts, None, None).unwrap();
    assert!(report.ok, "build failed: {:?}", report.diagnostics);
    assert!(report.interactive);
    assert_eq!(report.grader.as_deref(), Some("grader/grader.cpp"));
    let ile_sol = report.solutions.iter().find(|s| s.name == "ile").unwrap();
    assert_eq!(ile_sol.actual_verdict, Verdict::ILE);
    assert!(ile_sol.matched);

    let std_cell = report.matrix.iter().find(|c| c.solution == "std").unwrap();
    let transcript = std_cell
        .transcript
        .as_ref()
        .expect("interactive transcript");
    assert!(!transcript.head.is_empty());
}

#[test]
fn dual_process_multi_run_functional_communication() {
    if !has_compiler() {
        return;
    }
    let cache_dir = shared_test_cache_dir();
    let (_dir, ws) = setup_problem(
        "dp-comm",
        r#"
title = "Dual Process Multi-Run Functional Communication"

[limits]
time = "1s"
memory = "256MB"

[package]
runs = 2

[[test]]
file = "tests/01.in"

[solutions.std]
main = true
"#,
    );
    write_file(&ws, "problems/dp-comm/tests/01.in", "42\n");
    write_file(
        &ws,
        "problems/dp-comm/grader/comm.h",
        "#pragma once\nint encode(int x);\nint decode(int y);\n",
    );
    write_file(
        &ws,
        "problems/dp-comm/grader/grader.cpp",
        r#"#include "comm.h"
#include <cstdio>
int main() {
    int phase = 0, val = 0;
    if (std::scanf("%d %d", &phase, &val) != 2) return 0;
    int out = (phase == 1) ? encode(val) : decode(val);
    std::printf("%d\n", out);
    std::fflush(stdout);
    return 0;
}
"#,
    );
    write_file(
        &ws,
        "problems/dp-comm/interactor.cpp",
        r#"#include "testlib.h"
#include <iostream>
#include <string>
int main(int argc, char* argv[]) {
    registerInteraction(argc, argv);
    int run = opt<int>("run", 1);
    if (run == 1) {
        int x = inf.readInt();
        std::cout << "1 " << x << std::endl;
        int encoded = ouf.readInt();
        tout << x << ' ' << encoded << '\n';
        quitf(_ok, "pass 1 ok");
    } else {
        int x = inf.readInt();
        int encoded = inf.readInt();
        std::cout << "2 " << encoded << std::endl;
        int decoded = ouf.readInt();
        if (decoded != x) quitf(_wa, "expected %d got %d", x, decoded);
        quitf(_ok, "pass 2 ok");
    }
}
"#,
    );
    write_file(
        &ws,
        "problems/dp-comm/solutions/std.cpp",
        "#include \"comm.h\"\nint encode(int x) { return x ^ 123; }\nint decode(int y) { return y ^ 123; }\n",
    );

    let opts = BuildOptions {
        mode: BuildMode::Debug,
        cache_dir: Some(cache_dir),
        ..Default::default()
    };
    let report = build_package(&ws, "dp-comm", &opts, None, None).unwrap();
    assert!(report.ok, "build failed: {:?}", report.diagnostics);
    assert_eq!(report.runs, 2);
    assert!(report.interactive);
    assert_eq!(report.grader.as_deref(), Some("grader/grader.cpp"));
}

#[test]
fn sample_grader_compile_gate_blocks_strict_verify() {
    if !has_compiler() {
        return;
    }
    let cache_dir = shared_test_cache_dir();
    let (_dir, ws) = setup_problem("sg-gate", "title = \"Sample Grader Gate\"\n");

    let init = init_package_with_options(
        &ws,
        "sg-gate",
        &InitPackageOptions {
            interactive: false,
            grader: true,
            sample_grader: true,
            runs: None,
            subtasks: false,
        },
    )
    .unwrap();
    assert!(
        init.created_files
            .iter()
            .any(|f| f == "grader/sample_grader.cpp")
    );

    let opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir),
        ..Default::default()
    };
    let ok_report = build_package(&ws, "sg-gate", &opts, None, None).unwrap();
    assert!(
        ok_report.verified,
        "scaffolded functional problem should verify: gates={:?} diags={:?}",
        ok_report.gates, ok_report.diagnostics
    );
    let sg_gate = ok_report
        .gates
        .iter()
        .find(|g| g.id == "sample_grader_compile")
        .expect("sample_grader_compile gate");
    assert_eq!(sg_gate.status, GateStatus::Pass);

    // Break sample_grader.cpp signature -> must fail gate and block `verified`.
    write_file(
        &ws,
        "problems/sg-gate/grader/sample_grader.cpp",
        r#"#include "sg_gate.h"
int main() {
    return guess(1, 2, 3); // wrong arity!
}
"#,
    );
    let bad_report = build_package(&ws, "sg-gate", &opts, None, None).unwrap();
    assert!(!bad_report.verified);
    assert!(!bad_report.ok);
    let bad_gate = bad_report
        .gates
        .iter()
        .find(|g| g.id == "sample_grader_compile")
        .expect("sample_grader_compile gate");
    assert_eq!(bad_gate.status, GateStatus::Fail);
    assert_eq!(bad_gate.file.as_deref(), Some("grader/sample_grader.cpp"));
}

#[test]
fn scaffold_dual_process_with_sample_grader_verifies_and_rejects_invalid_combo() {
    if !has_compiler() {
        return;
    }
    let cache_dir = shared_test_cache_dir();
    let (_dir, ws) = setup_problem("dual-scaf", "title = \"Dual Scaffold\"\n");

    // `--sample-grader` without `--grader` must fail.
    let err = init_package_with_options(
        &ws,
        "dual-scaf",
        &InitPackageOptions {
            interactive: false,
            grader: false,
            sample_grader: true,
            runs: None,
            subtasks: false,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("--grader"));

    let init = init_package_with_options(
        &ws,
        "dual-scaf",
        &InitPackageOptions {
            interactive: true,
            grader: true,
            sample_grader: true,
            runs: None,
            subtasks: true,
        },
    )
    .unwrap();
    assert!(init.created_files.iter().any(|f| f == "grader/grader.cpp"));
    assert!(init.created_files.iter().any(|f| f == "grader/dual_scaf.h"));
    assert!(
        init.created_files
            .iter()
            .any(|f| f == "grader/sample_grader.cpp")
    );
    assert!(init.created_files.iter().any(|f| f == "interactor.cpp"));

    let opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir),
        ..Default::default()
    };
    let report = build_package(&ws, "dual-scaf", &opts, None, None).unwrap();
    assert!(
        report.verified,
        "dual-process scaffold should verify: gates={:?} diags={:?}",
        report.gates, report.diagnostics
    );
    assert!(report.interactive);
    assert_eq!(report.grader.as_deref(), Some("grader/grader.cpp"));
    assert_eq!(
        report.sample_grader.as_deref(),
        Some("grader/sample_grader.cpp")
    );
    assert_eq!(report.grader_headers, vec!["grader/dual_scaf.h"]);
}

#[test]
fn functional_stress_sanitize_and_external_tester() {
    if !has_compiler() {
        return;
    }
    let cache_dir = shared_test_cache_dir();
    let (_dir, ws) = setup_problem("tools-func", "title = \"Tools Functional\"\n");

    init_package_with_options(
        &ws,
        "tools-func",
        &InitPackageOptions {
            interactive: false,
            grader: true,
            sample_grader: false,
            runs: None,
            subtasks: false,
        },
    )
    .unwrap();

    // 1. Stress testing finds counterexample on `wa` and populates grader fields.
    let stress = stress_package(
        &ws,
        "tools-func",
        &StressOptions {
            generator: "gen_random".to_owned(),
            args: "-n 20 {seed}".to_owned(),
            solutions: vec!["wa".to_owned()],
            max_iter: 10,
            timeout_secs: 15,
            cxx_override: None,
            cache_dir: Some(cache_dir.clone()),
        },
        None,
    )
    .unwrap();
    assert!(stress.found_counterexample);
    assert_eq!(stress.failing_solution.as_deref(), Some("wa"));
    assert_eq!(stress.grader.as_deref(), Some("grader/grader.cpp"));
    assert_eq!(stress.grader_headers, vec!["grader/tools_func.h"]);

    // 2. External tester single-file submission automatically links with grader/grader.cpp.
    let ext_dir = tempfile::tempdir().unwrap();
    let ext_ac = ext_dir.path().join("tester_ac.cpp");
    let ext_wa = ext_dir.path().join("tester_wa.cpp");
    fs::write(
        &ext_ac,
        r#"#include "tools_func.h"
int guess(int n) {
    int lo = 1, hi = n;
    while (lo < hi) {
        int mid = lo + (hi - lo) / 2;
        int r = query(mid);
        if (r == 0) return mid;
        if (r < 0) lo = mid + 1; else hi = mid - 1;
    }
    return lo;
}
"#,
    )
    .unwrap();
    fs::write(
        &ext_wa,
        "#include \"tools_func.h\"\nint guess(int n) { (void)n; return 1; }\n",
    )
    .unwrap();

    let ext_report = run_external_solutions_for_problem(
        &ws,
        "tools-func",
        &[ext_ac, ext_wa],
        &ExternalRunOptions {
            auto_build: true,
            cache_dir: Some(cache_dir.clone()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(ext_report.submissions.len(), 2);
    assert_eq!(ext_report.submissions[0].verdict, Verdict::AC);
    assert_eq!(ext_report.submissions[1].verdict, Verdict::WA);

    // 3. Sanitizer check (if supported on host): clean passes, OOB in solution is caught.
    let compiler = resolve_active_compiler(None).unwrap();
    if probe_sanitizer_support(&compiler).is_ok() {
        let san_clean = sanitize_package(
            &ws,
            "tools-func",
            &SanitizeOptions {
                cache_dir: Some(cache_dir.clone()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert_eq!(san_clean.status, SanitizerStatus::Passed);

        // Inject UB (out-of-bounds write) into an expected-AC solution.
        write_file(
            &ws,
            "problems/tools-func/solutions/std.cpp",
            r#"#include "tools_func.h"
int guess(int n) {
    int arr[2] = {0, 0};
    volatile int idx = 10;
    arr[idx] = 1;
    int lo = 1, hi = n;
    while (lo < hi) {
        int mid = lo + (hi - lo) / 2;
        int r = query(mid);
        if (r == 0) return mid;
        if (r < 0) lo = mid + 1; else hi = mid - 1;
    }
    return lo;
}
"#,
        );
        let san_ub = sanitize_package(
            &ws,
            "tools-func",
            &SanitizeOptions {
                cache_dir: Some(cache_dir),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert_eq!(san_ub.status, SanitizerStatus::Failed);
        assert!(!san_ub.findings.is_empty());
    }
}

#[test]
fn grader_crud_and_path_traversal_rejection() {
    let (_dir, ws) = setup_problem("crud-g", "title = \"Grader CRUD\"\n");

    // Enable grader mode -> creates grader/crud_g.h + grader/grader.cpp.
    let created = enable_grader_mode(&ws, "crud-g").unwrap();
    assert_eq!(created, vec!["grader/crud_g.h", "grader/grader.cpp"]);

    let insp = inspect_package(&ws, "crud-g").unwrap();
    assert!(insp.has_package);
    assert_eq!(insp.grader.as_deref(), Some("grader/grader.cpp"));
    assert_eq!(insp.grader_headers, vec!["grader/crud_g.h"]);

    // Create sample_grader and extra header via create_package_source.
    let sg = create_package_source(&ws, "crud-g", PackageSourceKind::SampleGrader, "").unwrap();
    assert_eq!(sg, "grader/sample_grader.cpp");
    let hpp =
        create_package_source(&ws, "crud-g", PackageSourceKind::GraderHeader, "extra.hpp").unwrap();
    assert_eq!(hpp, "grader/extra.hpp");

    // Read + write + rename + delete.
    let orig = read_package_source(&ws, "crud-g", "grader/extra.hpp").unwrap();
    assert!(orig.contains("#pragma once"));
    write_package_source(
        &ws,
        "crud-g",
        "grader/extra.hpp",
        "#pragma once\nint helper();\n",
    )
    .unwrap();
    assert!(
        read_package_source(&ws, "crud-g", "grader/extra.hpp")
            .unwrap()
            .contains("helper")
    );

    let renamed = rename_grader_header(&ws, "crud-g", "grader/extra.hpp", "util.h").unwrap();
    assert_eq!(renamed, "grader/util.h");

    // Case-only rename must succeed via two-step temporary sibling rename.
    let case_renamed = rename_grader_header(&ws, "crud-g", "grader/util.h", "Util.h").unwrap();
    assert_eq!(case_renamed, "grader/Util.h");
    assert!(
        read_package_source(&ws, "crud-g", "grader/Util.h")
            .unwrap()
            .contains("helper")
    );

    // Colliding with a distinct existing header must still fail.
    write_package_source(&ws, "crud-g", "grader/other.h", "#pragma once\n").unwrap();
    assert!(rename_grader_header(&ws, "crud-g", "grader/Util.h", "other.h").is_err());
    assert!(delete_package_source(&ws, "crud-g", "grader/other.h").unwrap());

    assert!(delete_package_source(&ws, "crud-g", "grader/Util.h").unwrap());
    assert!(!delete_package_source(&ws, "crud-g", "grader/Util.h").unwrap());

    // Strict path validation rejects traversal and disallowed extensions.
    for bad in [
        "../secret.cpp",
        "grader/../evil.h",
        "grader/foo.txt",
        "grader/sub/a.h",
        "/etc/passwd",
        "grader/other.cpp",
    ] {
        assert!(
            read_package_source(&ws, "crud-g", bad).is_err(),
            "read should reject {bad}"
        );
        assert!(
            write_package_source(&ws, "crud-g", bad, "x").is_err(),
            "write should reject {bad}"
        );
        assert!(
            delete_package_source(&ws, "crud-g", bad).is_err(),
            "delete should reject {bad}"
        );
    }

    // Delete entire grader/ directory.
    assert!(delete_grader_dir(&ws, "crud-g").unwrap());
    assert!(!delete_grader_dir(&ws, "crud-g").unwrap());
    let insp_after = inspect_package(&ws, "crud-g").unwrap();
    assert!(insp_after.grader.is_none());
    assert!(insp_after.grader_headers.is_empty());
}
