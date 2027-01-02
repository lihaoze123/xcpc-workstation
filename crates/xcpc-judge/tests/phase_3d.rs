//! Integration tests for Phase 3D: Contest Readiness
//! - Sanitizer (ASan / UBSan) UB check mode + strict isolation
//! - External tester submission trial runs (single / contest-dir / multi-tester) + Markdown + Adopt
//! - Contest Readiness Audit (`audit_contest`) + warnings + Markdown export

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use tempfile::TempDir;
use xcpc_judge::{
    AdoptSolutionOptions, AuditLintFinding, AuditOptions, AuditRiskLevel, BuildMode, BuildOptions,
    ExternalContestMode, ExternalRunOptions, ExternalSubmissionResult, JudgeError,
    ProblemLintSummary, SanitizeOptions, SanitizerAuditStatus, SanitizerStatus,
    SelfTestAuditStatus, Verdict, VerificationStatus, adopt_external_solution, audit_contest,
    build_package, detect_toolchain, load_latest_report, load_sanitizer_report,
    load_verified_report, render_contest_audit_markdown, render_external_contest_markdown,
    render_external_problem_markdown, report_path_for, run_external_solutions_for_contest,
    run_external_solutions_for_problem, sanitize_package, sanitizer_report_path_for,
};
use xcpc_storage::Workspace;

fn shared_test_cache_dir() -> PathBuf {
    let dir = std::env::var_os("XCPC_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn setup_workspace() -> (TempDir, Workspace, PathBuf) {
    let dir = TempDir::new().unwrap();
    let cache = shared_test_cache_dir();
    fs::write(dir.path().join("workspace.toml"), "name = \"test-3d\"\n").unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    (dir, ws, cache)
}

fn create_apb_package(ws: &Workspace, slug: &str, with_extra_solutions: bool) {
    let prob = ws.root().join("problems").join(slug);
    fs::create_dir_all(prob.join("samples")).unwrap();
    fs::create_dir_all(prob.join("solutions")).unwrap();
    fs::create_dir_all(prob.join("generators")).unwrap();
    fs::create_dir_all(prob.join("tests/validator/valid")).unwrap();
    fs::create_dir_all(prob.join("tests/validator/invalid")).unwrap();

    let mut toml = format!(
        r#"# User comment that must be preserved
title = "{slug}"
custom_unknown_field = "keep-me"

[limits]
time = "1s"
memory = "256MB"

[solutions.std]
main = true
"#
    );
    if with_extra_solutions {
        toml.push_str(
            r#"
[solutions.alt_ac]
expect = "AC"

[solutions.wa_off]
expect = "WA"
"#,
        );
    }
    toml.push_str(
        r#"
[[test]]
gen = "gen_pair"
args = "10 20"
name = "gen-1"
"#,
    );
    fs::write(prob.join("problem.toml"), toml).unwrap();
    fs::write(
        prob.join("statement.md"),
        "Compute $a+b$.\n\n## Input\n\nTwo integers.\n\n## Output\n\nTheir sum.\n",
    )
    .unwrap();
    fs::write(prob.join("editorial.md"), "## Solution\n\nPrint `a + b`.\n").unwrap();

    fs::write(prob.join("samples/01.in"), "1 2\n").unwrap();
    fs::write(prob.join("samples/01.ans"), "3\n").unwrap();

    fs::write(
        prob.join("solutions/std.cpp"),
        r#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b) << "\n";
    return 0;
}
"#,
    )
    .unwrap();

    if with_extra_solutions {
        fs::write(
            prob.join("solutions/alt_ac.cpp"),
            r#"#include <cstdio>
int main() {
    long long a, b;
    if (std::scanf("%lld%lld", &a, &b) == 2) std::printf("%lld\n", b + a);
    return 0;
}
"#,
        )
        .unwrap();
        fs::write(
            prob.join("solutions/wa_off.cpp"),
            r#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b + 1) << "\n";
    return 0;
}
"#,
        )
        .unwrap();
    }

    fs::write(
        prob.join("generators/gen_pair.cpp"),
        r#"#include <iostream>
#include <cstdlib>
int main(int argc, char** argv) {
    long long a = argc > 1 ? std::atoll(argv[1]) : 1;
    long long b = argc > 2 ? std::atoll(argv[2]) : 2;
    std::cout << a << " " << b << "\n";
    return 0;
}
"#,
    )
    .unwrap();

    fs::write(
        prob.join("validator.cpp"),
        r#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readLong(-1000000000LL, 1000000000LL, "a");
    inf.readSpace();
    inf.readLong(-1000000000LL, 1000000000LL, "b");
    inf.readEoln();
    inf.readEof();
    return 0;
}
"#,
    )
    .unwrap();
    fs::write(prob.join("tests/validator/valid/01.in"), "5 6\n").unwrap();
    fs::write(prob.join("tests/validator/invalid/01.in"), "only_one\n").unwrap();
}

fn create_statement_only_problem(ws: &Workspace, slug: &str) {
    let prob = ws.root().join("problems").join(slug);
    fs::create_dir_all(prob.join("samples")).unwrap();
    fs::write(prob.join("problem.toml"), format!("title = \"{slug}\"\n")).unwrap();
    fs::write(
        prob.join("statement.md"),
        "Statement only.\n\n## Input\n\nNone.\n\n## Output\n\nNone.\n",
    )
    .unwrap();
    fs::write(prob.join("editorial.md"), "## Editorial\n\nTrivial.\n").unwrap();
    fs::write(prob.join("samples/01.in"), "1\n").unwrap();
    fs::write(prob.join("samples/01.ans"), "1\n").unwrap();
}

fn create_contest(ws: &Workspace, cid: &str, problems: &[(&str, &str)]) {
    let cdir = ws.root().join("contests").join(cid);
    fs::create_dir_all(&cdir).unwrap();
    let mut toml = format!("name = \"Contest {cid}\"\n\n");
    for (label, slug) in problems {
        toml.push_str(&format!(
            "[[problem]]\nlabel = \"{label}\"\nid = \"{slug}\"\n\n"
        ));
    }
    fs::write(cdir.join("contest.toml"), toml).unwrap();
}

#[test]
fn sanitizer_detects_ub_and_preserves_normal_report_isolation() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();
    create_apb_package(&ws, "apb-clean", true);

    // 1. Run strict Verify build first to produce report.json & verified_report.json.
    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    let verify_report = build_package(&ws, "apb-clean", &build_opts, None, None).unwrap();
    assert!(verify_report.verified, "{verify_report:#?}");
    let report_before = fs::read(report_path_for(&ws, "apb-clean")).unwrap();
    let verified_before = load_verified_report(&ws, "apb-clean").unwrap();

    // 2. Run Sanitizer UB check on the clean problem.
    let san_opts = SanitizeOptions {
        cache_dir: Some(cache),
        ..Default::default()
    };
    let san_report = sanitize_package(&ws, "apb-clean", &san_opts, None, None).unwrap();
    assert!(
        san_report.relaxed_time_limit_ms >= 5_000,
        "relaxed TL must be at least 5000ms"
    );
    assert!(sanitizer_report_path_for(&ws, "apb-clean").is_file());
    assert!(load_sanitizer_report(&ws, "apb-clean").is_some());

    // Strict isolation: normal report.json and verified_report.json must be byte-for-byte untouched!
    let report_after = fs::read(report_path_for(&ws, "apb-clean")).unwrap();
    assert_eq!(report_before, report_after);
    assert_eq!(
        verified_before,
        load_verified_report(&ws, "apb-clean").unwrap()
    );
    assert_eq!(
        load_latest_report(&ws, "apb-clean").unwrap().package_hash,
        verify_report.package_hash
    );

    if san_report.status == SanitizerStatus::Unsupported {
        // Toolchain lacks ASan runtime on this host: graceful Unsupported verified.
        assert!(san_report.unsupported_reason.is_some());
        return;
    }

    assert_eq!(
        san_report.status,
        SanitizerStatus::Passed,
        "{san_report:#?}"
    );
    assert!(san_report.ok);
    assert!(san_report.findings.is_empty());

    // 3. Now create a problem with a real stack-buffer-overflow UB in an expected-AC solution.
    create_apb_package(&ws, "apb-ub", false);
    fs::write(
        ws.root().join("problems/apb-ub/solutions/std.cpp"),
        r#"#include <iostream>
int main() {
    volatile int arr[2] = {1, 2};
    long long a, b;
    if (std::cin >> a >> b) {
        int bad = arr[5]; // stack-buffer-overflow!
        std::cout << (a + b + (bad - bad)) << "\n";
    }
    return 0;
}
"#,
    )
    .unwrap();

    let ub_report = sanitize_package(&ws, "apb-ub", &san_opts, None, None).unwrap();
    assert_eq!(ub_report.status, SanitizerStatus::Failed, "{ub_report:#?}");
    assert!(!ub_report.ok);
    assert!(
        !ub_report.findings.is_empty(),
        "expected ASan/UBSan finding for out-of-bounds read"
    );
    let finding = &ub_report.findings[0];
    assert_eq!(finding.target, "sol:std");
    assert!(
        finding.summary.contains("AddressSanitizer")
            || finding.summary.contains("runtime error")
            || finding.summary.contains("buffer-overflow"),
        "unexpected summary: {}",
        finding.summary
    );
}

#[test]
fn external_trial_run_single_contest_multi_tester_and_adopt() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();
    create_apb_package(&ws, "apb-a", true);
    create_apb_package(&ws, "sum-b", true);
    create_contest(&ws, "round1", &[("A", "apb-a"), ("B", "sum-b")]);

    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    build_package(&ws, "apb-a", &build_opts, None, None).unwrap();
    let contest_build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        contest: Some("round1".to_owned()),
        ..Default::default()
    };
    build_package(&ws, "apb-a", &contest_build_opts, None, None).unwrap();
    build_package(&ws, "sum-b", &contest_build_opts, None, None).unwrap();

    let ext_dir = TempDir::new().unwrap();
    let ac_file = ext_dir.path().join("tester_ac.cpp");
    let wa_file = ext_dir.path().join("tester_wa.cpp");
    let ce_file = ext_dir.path().join("tester_ce.cpp");

    fs::write(
        &ac_file,
        "#include <iostream>\nint main(){long long a,b;if(std::cin>>a>>b)std::cout<<a+b<<'\\n';}\n",
    )
    .unwrap();
    fs::write(
        &wa_file,
        "#include <iostream>\nint main(){long long a,b;if(std::cin>>a>>b)std::cout<<a+b+42<<'\\n';}\n",
    )
    .unwrap();
    fs::write(&ce_file, "int main( { syntax error }\n").unwrap();

    let toml_before = fs::read_to_string(ws.root().join("problems/apb-a/problem.toml")).unwrap();
    let sols_before: Vec<_> = fs::read_dir(ws.root().join("problems/apb-a/solutions"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();

    // 1. Single problem multi-file trial run.
    let ext_opts = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache),
        ..Default::default()
    };
    let prob_rep = run_external_solutions_for_problem(
        &ws,
        "apb-a",
        &[ac_file.clone(), wa_file.clone(), ce_file.clone()],
        &ext_opts,
        None,
    )
    .unwrap();
    assert_eq!(prob_rep.submissions.len(), 3);
    assert_eq!(prob_rep.submissions[0].verdict, Verdict::AC);
    assert_eq!(
        prob_rep.submissions[0].passed_tests,
        prob_rep.submissions[0].total_tests
    );
    assert_eq!(prob_rep.submissions[1].verdict, Verdict::WA);
    assert!(prob_rep.submissions[1].first_failure.is_some());
    assert_eq!(prob_rep.submissions[2].verdict, Verdict::CE);
    assert!(prob_rep.submissions[2].compile_error.is_some());

    let prob_md = render_external_problem_markdown(&prob_rep);
    assert!(prob_md.contains("tester_ac.cpp"));
    assert!(prob_md.contains("**AC**"));
    assert!(prob_md.contains("**WA**"));

    // Zero-pollution guarantee: solutions/ and problem.toml untouched.
    assert_eq!(
        toml_before,
        fs::read_to_string(ws.root().join("problems/apb-a/problem.toml")).unwrap()
    );
    let sols_after: Vec<_> = fs::read_dir(ws.root().join("problems/apb-a/solutions"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(sols_before, sols_after);

    // 2. Whole contest single-directory auto-matching + unmatched file skipping.
    let single_dir = TempDir::new().unwrap();
    fs::copy(&ac_file, single_dir.path().join("a.cpp")).unwrap();
    fs::copy(&wa_file, single_dir.path().join("B-sum.cpp")).unwrap();
    fs::copy(&ac_file, single_dir.path().join("random_notes.cpp")).unwrap();

    let single_rep =
        run_external_solutions_for_contest(&ws, "round1", single_dir.path(), &ext_opts, None)
            .unwrap();
    assert_eq!(single_rep.mode, ExternalContestMode::SingleDirectory);
    assert_eq!(single_rep.submissions.len(), 2);
    assert_eq!(single_rep.unmatched.len(), 1);
    assert!(
        single_rep.unmatched[0]
            .file_path
            .contains("random_notes.cpp")
    );

    // 3. Multi-tester 2-level directory (`<dir>/<tester>/<prob>.cpp`).
    let multi_dir = TempDir::new().unwrap();
    fs::create_dir_all(multi_dir.path().join("alice")).unwrap();
    fs::create_dir_all(multi_dir.path().join("bob")).unwrap();
    fs::copy(&ac_file, multi_dir.path().join("alice/A.cpp")).unwrap();
    fs::copy(&ac_file, multi_dir.path().join("alice/sum-b.cpp")).unwrap();
    fs::copy(&wa_file, multi_dir.path().join("bob/A-greedy.cpp")).unwrap();

    let multi_rep =
        run_external_solutions_for_contest(&ws, "round1", multi_dir.path(), &ext_opts, None)
            .unwrap();
    assert_eq!(multi_rep.mode, ExternalContestMode::MultiTester);
    assert_eq!(
        multi_rep.testers,
        vec!["alice".to_owned(), "bob".to_owned()]
    );
    assert_eq!(multi_rep.submissions.len(), 3);

    let contest_md = render_external_contest_markdown(&multi_rep);
    assert!(contest_md.contains("验题人 × 题目矩阵"));
    assert!(contest_md.contains("| alice |"));
    assert!(contest_md.contains("| bob |"));

    // 4. Explicit atomic Adopt + comment/unknown-field preservation + overwrite/traversal guard.
    let adopt_res = adopt_external_solution(
        &ws,
        "apb-a",
        &ac_file,
        &AdoptSolutionOptions {
            name: Some("tester_alice".to_owned()),
            expect: vec!["AC".to_owned()],
            tags: vec![],
            is_main: false,
        },
    )
    .unwrap();
    assert_eq!(adopt_res.solution_name, "tester_alice");
    assert!(ws.root().join(&adopt_res.dest_rel).is_file());

    let updated_toml = fs::read_to_string(ws.root().join("problems/apb-a/problem.toml")).unwrap();
    assert!(updated_toml.contains("# User comment that must be preserved"));
    assert!(updated_toml.contains("custom_unknown_field = \"keep-me\""));
    assert!(updated_toml.contains("[solutions.tester_alice]"));

    // Reject duplicate overwrite.
    assert!(
        adopt_external_solution(
            &ws,
            "apb-a",
            &ac_file,
            &AdoptSolutionOptions {
                name: Some("tester_alice".to_owned()),
                ..Default::default()
            },
        )
        .is_err()
    );

    // Reject path traversal.
    assert!(
        adopt_external_solution(
            &ws,
            "apb-a",
            &ac_file,
            &AdoptSolutionOptions {
                name: Some("../escape".to_owned()),
                ..Default::default()
            },
        )
        .is_err()
    );

    // Reject read-only workspace.
    let ro_ws = Workspace::open(ws.root(), true).unwrap();
    assert!(
        adopt_external_solution(
            &ro_ws,
            "apb-a",
            &ac_file,
            &AdoptSolutionOptions {
                name: Some("tester_ro".to_owned()),
                ..Default::default()
            },
        )
        .is_err()
    );
}

#[test]
fn contest_audit_aggregates_statuses_warnings_lint_and_markdown() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();
    create_apb_package(&ws, "prob-fresh", true);
    create_apb_package(&ws, "prob-stale", false);
    create_apb_package(&ws, "prob-unbuilt", false);
    create_statement_only_problem(&ws, "prob-stmt");
    create_contest(
        &ws,
        "finals",
        &[
            ("A", "prob-fresh"),
            ("B", "prob-stale"),
            ("C", "prob-unbuilt"),
            ("D", "prob-stmt"),
        ],
    );

    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        contest: Some("finals".to_owned()),
        ..Default::default()
    };
    build_package(&ws, "prob-fresh", &build_opts, None, None).unwrap();
    build_package(&ws, "prob-stale", &build_opts, None, None).unwrap();

    // Run sanitizer on prob-fresh.
    let san_opts = SanitizeOptions {
        cache_dir: Some(cache),
        ..Default::default()
    };
    let san = sanitize_package(&ws, "prob-fresh", &san_opts, None, None).unwrap();

    // Mutate prob-stale to make it Stale.
    fs::write(ws.root().join("problems/prob-stale/samples/01.in"), "2 3\n").unwrap();

    // Inject mock xcpc-lint findings for prob-stmt.
    let mut lint_map = BTreeMap::new();
    lint_map.insert(
        "prob-stmt".to_owned(),
        ProblemLintSummary {
            error_count: 1,
            warning_count: 2,
            findings: vec![AuditLintFinding {
                severity: "error".to_owned(),
                code: "missing_image".to_owned(),
                message: "picture missing".to_owned(),
                file: Some("problems/prob-stmt/statement.md".to_owned()),
            }],
        },
    );

    let audit_opts = AuditOptions {
        max_single_file_bytes: 1, // trigger large_test_file warning on built test files without tampering tests/
        max_cumulative_std_ms: 30_000,
        lint_by_problem: lint_map,
        ..Default::default()
    };

    // Audit must work in read-only mode too!
    let ro_ws = Workspace::open(ws.root(), true).unwrap();
    let audit = audit_contest(&ro_ws, "finals", &audit_opts).unwrap();

    assert_eq!(audit.summary.total_problems, 4);
    assert_eq!(audit.summary.fresh_count, 1);
    assert_eq!(audit.summary.stale_count, 1);
    assert_eq!(audit.summary.unbuilt_count, 1);
    assert_eq!(audit.summary.statement_only_count, 1);
    assert!(!audit.summary.ready_for_freeze);

    let row_a = &audit.problems[0];
    assert_eq!(row_a.verification_status, VerificationStatus::Fresh);
    assert_eq!(row_a.independent_ac_count, 1);
    assert_eq!(row_a.wrong_solution_count, 1);
    assert_eq!(row_a.validator_self_test, SelfTestAuditStatus::Passed);
    assert!(row_a.max_test_file_bytes > 1);
    assert!(
        row_a
            .risk_flags
            .iter()
            .any(|f| f.code == "large_test_file" && f.level == AuditRiskLevel::Warning)
    );
    if san.status == SanitizerStatus::Passed {
        assert_eq!(row_a.sanitizer_status, SanitizerAuditStatus::PassedFresh);
    } else {
        assert_eq!(row_a.sanitizer_status, SanitizerAuditStatus::Unsupported);
    }

    let row_b = &audit.problems[1];
    assert_eq!(row_b.verification_status, VerificationStatus::Stale);
    assert!(row_b.risk_flags.iter().any(|f| f.code == "package_stale"));

    let row_c = &audit.problems[2];
    assert_eq!(row_c.verification_status, VerificationStatus::Unbuilt);
    assert_eq!(row_c.sanitizer_status, SanitizerAuditStatus::NotRun);

    let row_d = &audit.problems[3];
    assert_eq!(row_d.verification_status, VerificationStatus::StatementOnly);
    assert_eq!(row_d.lint_error_count, 1);
    assert_eq!(row_d.lint_warning_count, 2);

    assert!(!audit.next_steps.is_empty());

    let md = render_contest_audit_markdown(&audit);
    assert!(md.contains("比赛检查报告"));
    assert!(md.contains("prob-fresh"));
    assert!(md.contains("prob-stale"));
    assert!(md.contains(".in"), "{md}");
    assert!(!md.contains("large_test_file"), "{md}");
}

#[test]
fn inspect_counts_validator_self_tests_in_subtask_subfolders() {
    let (_dir, ws, _cache) = setup_workspace();
    create_apb_package(&ws, "apb-groups", false);
    let prob = ws.root().join("problems/apb-groups");
    fs::create_dir_all(prob.join("tests/validator/valid/1")).unwrap();
    fs::create_dir_all(prob.join("tests/validator/invalid/2")).unwrap();
    fs::write(prob.join("tests/validator/valid/1/02.in"), "1 1\n").unwrap();
    fs::write(prob.join("tests/validator/invalid/2/02.in"), "x\n").unwrap();

    let inspection = xcpc_judge::inspect_package(&ws, "apb-groups").unwrap();
    let files = &inspection.files;
    assert_eq!(files.validator_self_tests_valid, vec!["01.in", "1/02.in"]);
    assert_eq!(files.validator_self_tests_invalid, vec!["01.in", "2/02.in"]);
    assert!(
        files
            .self_test_files
            .contains(&"tests/validator/valid/1/02.in".to_owned())
    );
}

#[test]
fn contest_limit_overrides_get_their_own_check() {
    use xcpc_judge::{PackageFreshness, check_package_freshness, check_package_freshness_in};
    if detect_toolchain(None).active.is_none() {
        return;
    }
    let (_dir, ws, cache) = setup_workspace();
    create_apb_package(&ws, "apb", false);
    create_contest(&ws, "same", &[("A", "apb")]);
    let cdir = ws.root().join("contests/loose");
    fs::create_dir_all(&cdir).unwrap();
    fs::write(
        cdir.join("contest.toml"),
        "name = \"Loose\"\n\n[[problem]]\nlabel = \"A\"\nid = \"apb\"\nlimits = { time = \"2s\" }\n",
    )
    .unwrap();

    let fresh = |f: PackageFreshness| matches!(f, PackageFreshness::VerifiedFresh { .. });

    // A library check covers standalone only; every contest uses its own isolated scope.
    let lib = build_package(
        &ws,
        "apb",
        &BuildOptions {
            mode: BuildMode::Verify,
            cache_dir: Some(cache.clone()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(lib.verified, "{lib:#?}");
    assert_eq!(lib.safety_margin.time_limit_ms, 1000);
    assert!(fresh(check_package_freshness(&ws, "apb").unwrap()));
    assert!(matches!(
        check_package_freshness_in(&ws, "apb", Some("same")).unwrap(),
        PackageFreshness::Unverified { .. }
    ));
    assert!(matches!(
        check_package_freshness_in(&ws, "apb", Some("loose")).unwrap(),
        PackageFreshness::Unverified { .. }
    ));

    // Checking inside `same` verifies only `same` without affecting `loose`.
    let in_same = build_package(
        &ws,
        "apb",
        &BuildOptions {
            mode: BuildMode::Verify,
            cache_dir: Some(cache.clone()),
            contest: Some("same".to_owned()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(in_same.verified, "{in_same:#?}");
    assert!(fresh(
        check_package_freshness_in(&ws, "apb", Some("same")).unwrap()
    ));
    assert!(matches!(
        check_package_freshness_in(&ws, "apb", Some("loose")).unwrap(),
        PackageFreshness::Unverified { .. }
    ));

    // Checking inside the contest runs under its 2s limit and keeps the library state.
    let in_contest = build_package(
        &ws,
        "apb",
        &BuildOptions {
            mode: BuildMode::Verify,
            cache_dir: Some(cache),
            contest: Some("loose".to_owned()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(in_contest.verified, "{in_contest:#?}");
    assert_eq!(in_contest.safety_margin.time_limit_ms, 2000);
    assert!(fresh(
        check_package_freshness_in(&ws, "apb", Some("loose")).unwrap()
    ));
    assert!(fresh(check_package_freshness(&ws, "apb").unwrap()));

    let audit = audit_contest(&ws, "loose", &AuditOptions::default()).unwrap();
    assert_eq!(audit.problems[0].time_limit_ms, Some(2000));
    assert_eq!(
        audit.problems[0].verification_status,
        VerificationStatus::Fresh
    );
}

fn assert_submission_deterministic_eq(
    serial: &ExternalSubmissionResult,
    parallel: &ExternalSubmissionResult,
) {
    assert_eq!(serial.tester, parallel.tester);
    assert_eq!(serial.problem_id, parallel.problem_id);
    assert_eq!(serial.problem_label, parallel.problem_label);
    assert_eq!(serial.file_path, parallel.file_path);
    assert_eq!(serial.file_name, parallel.file_name);
    assert_eq!(serial.verdict, parallel.verdict);
    assert_eq!(serial.passed_tests, parallel.passed_tests);
    assert_eq!(serial.total_tests, parallel.total_tests);
    assert_eq!(serial.total_score, parallel.total_score);
    assert_eq!(serial.max_score, parallel.max_score);
    assert_eq!(serial.first_failure, parallel.first_failure);
    assert_eq!(
        serial.compile_error.is_some(),
        parallel.compile_error.is_some()
    );
    assert_eq!(serial.cells.len(), parallel.cells.len());
    for (sc, pc) in serial.cells.iter().zip(parallel.cells.iter()) {
        assert_eq!(sc.test_index, pc.test_index);
        assert_eq!(sc.test_name, pc.test_name);
        assert_eq!(sc.solution, pc.solution);
        assert_eq!(sc.verdict, pc.verdict);
        assert_eq!(sc.checker_message, pc.checker_message);
        assert_eq!(sc.score_ratio, pc.score_ratio);
    }
}

fn create_multi_test_apb_package(ws: &Workspace, slug: &str, extra_gen_tests: usize) {
    create_apb_package(ws, slug, false);
    let toml_path = ws.root().join("problems").join(slug).join("problem.toml");
    let mut toml = fs::read_to_string(&toml_path).unwrap();
    for i in 2..=(extra_gen_tests + 1) {
        toml.push_str(&format!(
            "\n[[test]]\ngen = \"gen_pair\"\nargs = \"{} {}\"\nname = \"gen-{i}\"\n",
            i * 10,
            i * 20
        ));
    }
    fs::write(&toml_path, toml).unwrap();
}

#[test]
fn external_parallel_matches_serial_deterministically() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();
    create_multi_test_apb_package(&ws, "apb-det-a", 3);
    create_multi_test_apb_package(&ws, "apb-det-b", 3);
    create_contest(&ws, "det-round", &[("A", "apb-det-a"), ("B", "apb-det-b")]);

    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    build_package(&ws, "apb-det-a", &build_opts, None, None).unwrap();
    let contest_build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        contest: Some("det-round".to_owned()),
        ..Default::default()
    };
    build_package(&ws, "apb-det-a", &contest_build_opts, None, None).unwrap();
    build_package(&ws, "apb-det-b", &contest_build_opts, None, None).unwrap();

    let ext_dir = TempDir::new().unwrap();
    let ac_file = ext_dir.path().join("01_ac.cpp");
    let wa_late_file = ext_dir.path().join("02_wa_late.cpp");
    let wa_early_file = ext_dir.path().join("03_wa_early.cpp");
    let ce_file = ext_dir.path().join("04_ce.cpp");
    let unsupported_file = ext_dir.path().join("05_unsupported.py");

    fs::write(
        &ac_file,
        "#include <iostream>\nint main(){long long a,b;if(std::cin>>a>>b)std::cout<<a+b<<'\\n';}\n",
    )
    .unwrap();
    // Fails only on gen-2+ (a >= 20), so first_failure must deterministically point to gen-2.
    fs::write(
        &wa_late_file,
        "#include <iostream>\nint main(){long long a,b;if(std::cin>>a>>b)std::cout<<(a>=20?a+b+7:a+b)<<'\\n';}\n",
    )
    .unwrap();
    fs::write(
        &wa_early_file,
        "#include <iostream>\nint main(){long long a,b;if(std::cin>>a>>b)std::cout<<a+b+1<<'\\n';}\n",
    )
    .unwrap();
    fs::write(&ce_file, "int main( { broken }\n").unwrap();
    fs::write(&unsupported_file, "print(1 + 2)\n").unwrap();

    let files = vec![
        ac_file.clone(),
        wa_late_file.clone(),
        wa_early_file.clone(),
        ce_file.clone(),
        unsupported_file.clone(),
    ];

    let opts_serial = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache.clone()),
        jobs: Some(1),
        ..Default::default()
    };
    let opts_parallel = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache),
        jobs: Some(4),
        ..Default::default()
    };
    // Single-problem report comparison.
    let rep_serial =
        run_external_solutions_for_problem(&ws, "apb-det-a", &files, &opts_serial, None).unwrap();
    let rep_parallel =
        run_external_solutions_for_problem(&ws, "apb-det-a", &files, &opts_parallel, None).unwrap();

    assert_eq!(rep_serial.problem_id, rep_parallel.problem_id);
    assert_eq!(rep_serial.submissions.len(), rep_parallel.submissions.len());
    assert_eq!(rep_serial.submissions.len(), 5);
    assert_eq!(
        rep_serial.submissions[1]
            .first_failure
            .as_ref()
            .map(|f| f.test_name.as_str()),
        Some("gen-2")
    );
    for (s, p) in rep_serial
        .submissions
        .iter()
        .zip(rep_parallel.submissions.iter())
    {
        assert_submission_deterministic_eq(s, p);
    }

    // Whole-contest multi-tester report comparison.
    let multi_dir = TempDir::new().unwrap();
    fs::create_dir_all(multi_dir.path().join("alice")).unwrap();
    fs::create_dir_all(multi_dir.path().join("bob")).unwrap();
    fs::copy(&ac_file, multi_dir.path().join("alice/A.cpp")).unwrap();
    fs::copy(&wa_late_file, multi_dir.path().join("alice/B.cpp")).unwrap();
    fs::copy(&wa_early_file, multi_dir.path().join("bob/A-wrong.cpp")).unwrap();
    fs::copy(&ce_file, multi_dir.path().join("bob/B-ce.cpp")).unwrap();
    fs::copy(&ac_file, multi_dir.path().join("bob/unmatched.cpp")).unwrap();

    let contest_serial =
        run_external_solutions_for_contest(&ws, "det-round", multi_dir.path(), &opts_serial, None)
            .unwrap();
    let contest_parallel = run_external_solutions_for_contest(
        &ws,
        "det-round",
        multi_dir.path(),
        &opts_parallel,
        None,
    )
    .unwrap();

    assert_eq!(contest_serial.contest_id, contest_parallel.contest_id);
    assert_eq!(contest_serial.contest_title, contest_parallel.contest_title);
    assert_eq!(contest_serial.mode, contest_parallel.mode);
    assert_eq!(contest_serial.problems, contest_parallel.problems);
    assert_eq!(contest_serial.testers, contest_parallel.testers);
    assert_eq!(contest_serial.unmatched, contest_parallel.unmatched);
    assert_eq!(
        contest_serial.submissions.len(),
        contest_parallel.submissions.len()
    );
    for (s, p) in contest_serial
        .submissions
        .iter()
        .zip(contest_parallel.submissions.iter())
    {
        assert_submission_deterministic_eq(s, p);
    }
}

#[test]
fn external_parallel_cancellation_stops_cleanly() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();
    create_multi_test_apb_package(&ws, "apb-cancel", 5);

    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    build_package(&ws, "apb-cancel", &build_opts, None, None).unwrap();

    let ext_dir = TempDir::new().unwrap();
    let mut files = Vec::new();
    for i in 0..4 {
        let p = ext_dir.path().join(format!("slow_{i}.cpp"));
        fs::write(
            &p,
            r#"#include <chrono>
#include <iostream>
#include <thread>
int main() {
    long long a, b;
    if (std::cin >> a >> b) {
        std::this_thread::sleep_for(std::chrono::milliseconds(150));
        std::cout << (a + b) << '\n';
    }
    return 0;
}
"#,
        )
        .unwrap();
        files.push(p);
    }

    let opts = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache),
        jobs: Some(4),
        ..Default::default()
    };
    // 1. Pre-cancelled flag stops immediately.
    let pre_cancel = Arc::new(AtomicBool::new(true));
    let pre_err =
        run_external_solutions_for_problem(&ws, "apb-cancel", &files, &opts, Some(pre_cancel))
            .unwrap_err();
    assert!(
        matches!(pre_err, JudgeError::Cancelled),
        "expected Cancelled, got {pre_err:?}"
    );

    // 2. Mid-flight cancellation stops queued parallel work cleanly.
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_trigger = Arc::clone(&cancel);
    let trigger = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(80));
        cancel_trigger.store(true, Ordering::Relaxed);
    });

    let mid_err =
        run_external_solutions_for_problem(&ws, "apb-cancel", &files, &opts, Some(cancel))
            .unwrap_err();
    trigger.join().unwrap();
    assert!(
        matches!(mid_err, JudgeError::Cancelled),
        "expected Cancelled during parallel run, got {mid_err:?}"
    );
}

#[test]
fn external_parallel_benchmark_speedup() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();
    create_multi_test_apb_package(&ws, "apb-bench", 3);

    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    build_package(&ws, "apb-bench", &build_opts, None, None).unwrap();

    let ext_dir = TempDir::new().unwrap();
    let mut files = Vec::new();
    for i in 0..4 {
        let p = ext_dir.path().join(format!("bench_{i}.cpp"));
        fs::write(
            &p,
            format!(
                r#"#include <chrono>
#include <iostream>
#include <thread>
int main() {{
    long long a, b;
    if (std::cin >> a >> b) {{
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
        std::cout << (a + b + 0 * {i}) << '\n';
    }}
    return 0;
}}
"#
            ),
        )
        .unwrap();
        files.push(p);
    }

    let opts_serial = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache.clone()),
        jobs: Some(1),
        ..Default::default()
    };
    let opts_parallel = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache),
        jobs: Some(4),
        ..Default::default()
    };

    let t0 = Instant::now();
    let rep_serial =
        run_external_solutions_for_problem(&ws, "apb-bench", &files, &opts_serial, None).unwrap();
    let serial_ms = t0.elapsed().as_millis();

    let t1 = Instant::now();
    let rep_parallel =
        run_external_solutions_for_problem(&ws, "apb-bench", &files, &opts_parallel, None).unwrap();
    let parallel_ms = t1.elapsed().as_millis();

    eprintln!(
        "[external_parallel_benchmark_speedup] serial(jobs=1)={serial_ms}ms, parallel(jobs=4)={parallel_ms}ms, speedup={:.2}x",
        serial_ms as f64 / parallel_ms.max(1) as f64
    );

    assert_eq!(rep_serial.submissions.len(), 4);
    assert_eq!(rep_parallel.submissions.len(), 4);
    for (s, p) in rep_serial
        .submissions
        .iter()
        .zip(rep_parallel.submissions.iter())
    {
        assert_eq!(s.verdict, Verdict::AC);
        assert_submission_deterministic_eq(s, p);
    }

    if std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        >= 2
    {
        assert!(
            parallel_ms * 100 < serial_ms * 75,
            "expected jobs=4 ({parallel_ms}ms) to be significantly faster than jobs=1 ({serial_ms}ms)"
        );
    }
}

#[test]
fn audit_config_overrides_thresholds_and_policy_in_workspace_and_contest() {
    use xcpc_domain::AuditFailOn;
    use xcpc_judge::package::compute_package_hash;
    use xcpc_judge::report::{BuildReport, MatrixCell, SafetyMargin, SolutionSummary};

    let (_dir, ws, _cache) = setup_workspace();
    create_apb_package(&ws, "apb-thresh", true);
    create_contest(&ws, "c-thresh", &[("A", "apb-thresh")]);

    // Write a deterministic verified report and a 4096-byte test file so threshold checks
    // are independent of host CPU speed.
    let hash = compute_package_hash(&ws, "apb-thresh").unwrap();
    let bdir = ws.root().join("build/contests/c-thresh/A");
    fs::create_dir_all(bdir.join("tests")).unwrap();
    let input_bytes = vec![b'x'; 4096];
    fs::write(bdir.join("tests/01.in"), &input_bytes).unwrap();

    let report = BuildReport {
        problem_id: "apb-thresh".to_owned(),
        package_hash: hash,
        mode: BuildMode::Verify,
        verified: true,
        ok: true,
        subset: false,
        built_at_epoch_secs: 1_700_000_000,
        compiler: None,
        checker: "ncmp".to_owned(),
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
            relative_name: "01.in".to_owned(),
            size_bytes: input_bytes.len() as u64,
            sha256: xcpc_storage::content_hash(&input_bytes),
        }],
        compiled_deps: Some(Vec::new()),
        solutions: vec![SolutionSummary {
            name: "std".to_owned(),
            is_main: true,
            expected: vec!["AC".to_owned()],
            actual_verdict: Verdict::AC,
            matched: true,
            max_time_ms: 400,
            max_memory_kib: 1024,
            passed_tests: 3,
            total_tests: 3,
            tags: None,
            total_score: None,
            max_score: None,
            subtask_scores: Vec::new(),
        }],
        matrix: vec![
            MatrixCell {
                test_index: 1,
                test_name: "01".to_owned(),
                solution: "std".to_owned(),
                verdict: Verdict::AC,
                cpu_time_ms: 400,
                wall_time_ms: 400,
                peak_memory_kib: 1024,
                cache_hit: false,
                checker_message: String::new(),
                stderr: String::new(),
                output_preview: None,
                stale: false,
                repro_cmd: None,
                score_ratio: Some(1.0),
                transcript: None,
            },
            MatrixCell {
                test_index: 2,
                test_name: "02".to_owned(),
                solution: "std".to_owned(),
                verdict: Verdict::AC,
                cpu_time_ms: 400,
                wall_time_ms: 400,
                peak_memory_kib: 1024,
                cache_hit: false,
                checker_message: String::new(),
                stderr: String::new(),
                output_preview: None,
                stale: false,
                repro_cmd: None,
                score_ratio: Some(1.0),
                transcript: None,
            },
            MatrixCell {
                test_index: 3,
                test_name: "03".to_owned(),
                solution: "std".to_owned(),
                verdict: Verdict::AC,
                cpu_time_ms: 400,
                wall_time_ms: 400,
                peak_memory_kib: 1024,
                cache_hit: false,
                checker_message: String::new(),
                stderr: String::new(),
                output_preview: None,
                stale: false,
                repro_cmd: None,
                score_ratio: Some(1.0),
                transcript: None,
            },
        ],
        gates: Vec::new(),
        safety_margin: SafetyMargin {
            max_input_bytes: 4096,
            time_limit_ms: 1000,
            memory_limit_kib: 256 * 1024,
            std_max_time_ms: 400,
            std_time_ratio: 0.40,
            std_max_memory_kib: 1024,
            slowest_ac_solution: Some("std".to_owned()),
            slowest_ac_time_ms: Some(400),
            fastest_tle_solution: Some("tle_sol".to_owned()),
            fastest_tle_time_ms: Some(720),
        },
        diagnostics: Vec::new(),
        repro_commands: Vec::new(),
        next_steps: Vec::new(),
    };
    let report_json = serde_json::to_string_pretty(&report).unwrap();
    fs::write(bdir.join("report.json"), &report_json).unwrap();
    fs::write(bdir.join("verified_report.json"), &report_json).unwrap();

    // 1. Default thresholds: 0.40 <= 0.50, 1.80 >= 1.5, 4096 <= 20 MiB, 1200ms <= 30,000ms.
    let default_opts = AuditOptions::for_contest(&ws, "c-thresh").unwrap();
    let default_audit = audit_contest(&ws, "c-thresh", &default_opts).unwrap();
    let has_code = |rep: &xcpc_judge::ContestAuditReport, code: &str| {
        rep.risk_flags.iter().any(|f| f.code == code)
    };
    assert!(!has_code(&default_audit, "tight_std_time_margin"));
    assert!(!has_code(&default_audit, "tight_ac_tle_margin"));
    assert!(!has_code(&default_audit, "large_test_file"));
    assert!(!has_code(&default_audit, "excessive_cumulative_std_time"));
    assert_eq!(default_audit.policy_result.fail_on, AuditFailOn::None);
    assert!(default_audit.policy_result.passed);
    assert!(default_audit.policy_result.violations.is_empty());

    // 2. Stricter workspace.toml `[audit]` thresholds trigger all 4 risk flags + warning policy failure.
    fs::write(
        ws.root().join("workspace.toml"),
        r#"name = "test-3d"

[audit]
fail-on = "warning"
max-single-file-bytes = 2048
max-cumulative-std-ms = 1000
max-std-time-ratio = 0.30
min-ac-tle-margin-ratio = 2.0
"#,
    )
    .unwrap();
    let ws_opts = AuditOptions::for_contest(&ws, "c-thresh").unwrap();
    let ws_audit = audit_contest(&ws, "c-thresh", &ws_opts).unwrap();
    assert!(
        has_code(&ws_audit, "tight_std_time_margin"),
        "{ws_audit:#?}"
    );
    assert!(has_code(&ws_audit, "tight_ac_tle_margin"), "{ws_audit:#?}");
    assert!(has_code(&ws_audit, "large_test_file"), "{ws_audit:#?}");
    assert!(
        has_code(&ws_audit, "excessive_cumulative_std_time"),
        "{ws_audit:#?}"
    );
    assert_eq!(ws_audit.policy_result.fail_on, AuditFailOn::Warning);
    assert!(!ws_audit.policy_result.passed);
    assert!(ws_audit.policy_result.violations.len() >= 4);

    // 3. Contest-level `[audit]` overrides workspace.toml thresholds and relaxes policy to `error`.
    fs::write(
        ws.root().join("contests/c-thresh/contest.toml"),
        r#"name = "Contest c-thresh"

[audit]
fail-on = "error"
max-single-file-bytes = 8192
max-cumulative-std-ms = 5000
max-std-time-ratio = 0.60
min-ac-tle-margin-ratio = 1.2

[[problem]]
label = "A"
id = "apb-thresh"
"#,
    )
    .unwrap();
    let contest_opts = AuditOptions::for_contest(&ws, "c-thresh").unwrap();
    let contest_audit = audit_contest(&ws, "c-thresh", &contest_opts).unwrap();
    assert!(!has_code(&contest_audit, "tight_std_time_margin"));
    assert!(!has_code(&contest_audit, "tight_ac_tle_margin"));
    assert!(!has_code(&contest_audit, "large_test_file"));
    assert!(!has_code(&contest_audit, "excessive_cumulative_std_time"));
    assert_eq!(contest_audit.policy_result.fail_on, AuditFailOn::Error);
    assert!(contest_audit.policy_result.passed);
    assert!(contest_audit.policy_result.violations.is_empty());

    // 4. Explicit fail_on_override takes precedence over contest.toml `[audit]`.
    create_apb_package(&ws, "apb-unbuilt", false);
    create_contest(&ws, "c-unbuilt", &[("A", "apb-unbuilt")]);
    let unbuilt_contest = ws.load_contest("c-unbuilt").unwrap();
    let err_opts = AuditOptions::resolve(&ws, &unbuilt_contest.meta, Some(AuditFailOn::Error));
    let err_audit = audit_contest(&ws, "c-unbuilt", &err_opts).unwrap();
    assert!(!err_audit.summary.ready_for_freeze);
    assert_eq!(err_audit.policy_result.fail_on, AuditFailOn::Error);
    assert!(!err_audit.policy_result.passed);
    assert!(!err_audit.policy_result.violations.is_empty());

    let none_opts = AuditOptions::resolve(&ws, &unbuilt_contest.meta, Some(AuditFailOn::None));
    let none_audit = audit_contest(&ws, "c-unbuilt", &none_opts).unwrap();
    assert_eq!(none_audit.policy_result.fail_on, AuditFailOn::None);
    assert!(none_audit.policy_result.passed);
    assert!(none_audit.policy_result.violations.is_empty());
}

fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let ty = entry.file_type().unwrap();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

#[test]
fn external_contest_verification_uses_frozen_snapshot_contest_limits_and_scoped_tests() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();
    create_apb_package(&ws, "apb-frozen", false);

    // Create a frozen contest with a tight 150ms time limit override (raw problem limit is 1s).
    let cdir = ws.root().join("contests/frozen-ext");
    let snap_a = cdir.join("snapshot/A");
    copy_dir_recursive(&ws.root().join("problems/apb-frozen"), &snap_a);
    fs::write(
        cdir.join("contest.toml"),
        r#"name = "Frozen External"
frozen = true

[[problem]]
label = "A"
id = "apb-frozen"

[problem.limits]
time = "150ms"
"#,
    )
    .unwrap();

    // Remove the live problem directory completely so external verification MUST use the snapshot.
    fs::remove_dir_all(ws.root().join("problems/apb-frozen")).unwrap();

    let ext_dir = TempDir::new().unwrap();
    // Fast AC solution.
    fs::write(
        ext_dir.path().join("A_fast.cpp"),
        r#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b) << "\n";
    return 0;
}
"#,
    )
    .unwrap();
    // Slow CPU-bound solution (~400ms): would pass raw 1s limit, must TLE under 150ms override.
    fs::write(
        ext_dir.path().join("A_slow.cpp"),
        r#"#include <chrono>
#include <iostream>
int main() {
    long long a, b;
    if (!(std::cin >> a >> b)) return 0;
    auto start = std::chrono::steady_clock::now();
    volatile long long sink = 0;
    while (std::chrono::duration_cast<std::chrono::milliseconds>(
               std::chrono::steady_clock::now() - start)
               .count() < 450) {
        sink += 1;
    }
    std::cout << (a + b) << "\n";
    return 0;
}
"#,
    )
    .unwrap();

    // 1. Run with auto_build=true: must build into `build/contests/frozen-ext/A/`, not `build/problems/apb-frozen/`.
    let opts = ExternalRunOptions {
        auto_build: true,
        cache_dir: Some(cache.clone()),
        jobs: Some(1),
        ..Default::default()
    };
    let report =
        run_external_solutions_for_contest(&ws, "frozen-ext", ext_dir.path(), &opts, None).unwrap();

    assert!(
        ws.root()
            .join("build/contests/frozen-ext/A/tests/001.in")
            .is_file(),
        "contest-scoped built tests must be created under build/contests/frozen-ext/A/tests/"
    );
    assert!(
        !ws.root().join("build/problems/apb-frozen").exists(),
        "live problem build dir must remain untouched for frozen contest"
    );

    let fast = report
        .submissions
        .iter()
        .find(|s| s.file_name == "A_fast.cpp")
        .unwrap();
    assert_eq!(fast.verdict, Verdict::AC, "{fast:#?}");

    let slow = report
        .submissions
        .iter()
        .find(|s| s.file_name == "A_slow.cpp")
        .unwrap();
    assert_eq!(
        slow.verdict,
        Verdict::TLE,
        "contest 150ms override must be enforced instead of raw 1s limit: {slow:#?}"
    );

    // 2. Subsequent run with auto_build=false must resolve the contest-scoped built tests.
    let no_build_opts = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache),
        jobs: Some(1),
        ..Default::default()
    };
    let report2 =
        run_external_solutions_for_contest(&ws, "frozen-ext", ext_dir.path(), &no_build_opts, None)
            .unwrap();
    let fast2 = report2
        .submissions
        .iter()
        .find(|s| s.file_name == "A_fast.cpp")
        .unwrap();
    assert_eq!(fast2.verdict, Verdict::AC);
}

#[test]
fn audit_contest_loads_contest_scoped_sanitizer_report_for_frozen_contest() {
    use xcpc_judge::{
        SanitizerFinding, SanitizerReport, SanitizerTargetKind, compute_package_hash_in,
        load_sanitizer_report_in,
    };

    let (_dir, ws, _cache) = setup_workspace();
    create_apb_package(&ws, "apb-san", true);

    let cdir = ws.root().join("contests/frozen-san");
    let snap_a = cdir.join("snapshot/A");
    copy_dir_recursive(&ws.root().join("problems/apb-san"), &snap_a);
    fs::write(
        cdir.join("contest.toml"),
        "name = \"Frozen Sanitizer\"\nfrozen = true\n[[problem]]\nlabel = \"A\"\nid = \"apb-san\"\n",
    )
    .unwrap();

    // Put a Passed sanitizer report in the LIVE problem build dir.
    let live_bdir = ws.root().join("build/problems/apb-san");
    fs::create_dir_all(&live_bdir).unwrap();
    let live_san = SanitizerReport {
        problem_id: "apb-san".to_owned(),
        package_hash: "live-hash".to_owned(),
        status: SanitizerStatus::Passed,
        ok: true,
        subset: false,
        checked_at_epoch_secs: 1_700_000_000,
        compiler: None,
        unsupported_reason: None,
        relaxed_time_limit_ms: 5000,
        compile_failures: Vec::new(),
        targets: Vec::new(),
        findings: Vec::new(),
        diagnostics: Vec::new(),
        next_steps: Vec::new(),
    };
    fs::write(
        live_bdir.join("sanitizer-report.json"),
        serde_json::to_string_pretty(&live_san).unwrap(),
    )
    .unwrap();

    // Put a Failed sanitizer report in the CONTEST-SCOPED build dir.
    let contest_bdir = ws.root().join("build/contests/frozen-san/A");
    fs::create_dir_all(&contest_bdir).unwrap();
    let snap_hash = compute_package_hash_in(&ws, "apb-san", Some("frozen-san")).unwrap();
    let contest_san_fail = SanitizerReport {
        problem_id: "apb-san".to_owned(),
        package_hash: snap_hash.clone(),
        status: SanitizerStatus::Failed,
        ok: false,
        subset: false,
        checked_at_epoch_secs: 1_700_000_001,
        compiler: None,
        unsupported_reason: None,
        relaxed_time_limit_ms: 5000,
        compile_failures: Vec::new(),
        targets: Vec::new(),
        findings: vec![SanitizerFinding {
            target: "std".to_owned(),
            kind: SanitizerTargetKind::Solution,
            test_index: Some(1),
            test_name: Some("01".to_owned()),
            summary: "AddressSanitizer: stack-buffer-overflow".to_owned(),
            stack_summary: Vec::new(),
            raw_stderr: String::new(),
        }],
        diagnostics: Vec::new(),
        next_steps: Vec::new(),
    };
    fs::write(
        contest_bdir.join("sanitizer-report.json"),
        serde_json::to_string_pretty(&contest_san_fail).unwrap(),
    )
    .unwrap();

    assert_eq!(
        load_sanitizer_report_in(&ws, "apb-san", Some("frozen-san"))
            .unwrap()
            .status,
        SanitizerStatus::Failed
    );
    assert_eq!(
        load_sanitizer_report(&ws, "apb-san").unwrap().status,
        SanitizerStatus::Passed
    );

    let audit = audit_contest(&ws, "frozen-san", &AuditOptions::default()).unwrap();
    assert_eq!(audit.problems.len(), 1);
    assert_eq!(
        audit.problems[0].sanitizer_status,
        SanitizerAuditStatus::Failed
    );
    assert_eq!(audit.problems[0].sanitizer_findings_count, 1);
    assert!(
        audit
            .risk_flags
            .iter()
            .any(|f| f.code == "sanitizer_ub_found"),
        "{audit:#?}"
    );
}

#[test]
fn external_verification_fails_fast_on_cyclic_subtasks_and_scores_partial_credit_min_dag() {
    if detect_toolchain(None).active.is_none() {
        return;
    }

    let (_dir, ws, cache) = setup_workspace();

    // 1. Cyclic subtask config must fail fast with JudgeError::InvalidConfig.
    let cyc_prob = ws.root().join("problems/subtask-cycle");
    fs::create_dir_all(cyc_prob.join("samples")).unwrap();
    fs::create_dir_all(cyc_prob.join("solutions")).unwrap();
    fs::write(
        cyc_prob.join("problem.toml"),
        r#"title = "Cycle"

[limits]
time = "1s"
memory = "256MB"

[solutions.std]
main = true

[[subtask]]
id = "s1"
score = 50
scoring = "min"
depends = ["s2"]

[[subtask]]
id = "s2"
score = 50
scoring = "min"
depends = ["s1"]

[[test]]
file = "samples/01.in"
subtask = "s1"

[[test]]
file = "samples/02.in"
subtask = "s2"
"#,
    )
    .unwrap();
    fs::write(cyc_prob.join("samples/01.in"), "1\n").unwrap();
    fs::write(cyc_prob.join("samples/01.ans"), "1\n").unwrap();
    fs::write(cyc_prob.join("samples/02.in"), "2\n").unwrap();
    fs::write(cyc_prob.join("samples/02.ans"), "2\n").unwrap();
    fs::write(cyc_prob.join("solutions/std.cpp"), "int main(){}\n").unwrap();

    let ext_dir = TempDir::new().unwrap();
    let ext_sol = ext_dir.path().join("sol.cpp");
    fs::write(
        &ext_sol,
        "#include <iostream>\nint main(){int x; if(std::cin>>x) std::cout<<x<<\"\\n\";}\n",
    )
    .unwrap();
    let opts = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    let err = run_external_solutions_for_problem(
        &ws,
        "subtask-cycle",
        std::slice::from_ref(&ext_sol),
        &opts,
        None,
    );
    assert!(
        matches!(err, Err(JudgeError::InvalidConfig(ref msg)) if msg.contains("循环依赖")),
        "expected cycle InvalidConfig error, got: {err:?}"
    );

    // 2. Forward-declared DAG + partial-credit `quitp` on `Min` subtasks.
    let dag_prob = ws.root().join("problems/subtask-dag");
    fs::create_dir_all(dag_prob.join("samples")).unwrap();
    fs::create_dir_all(dag_prob.join("solutions")).unwrap();
    fs::create_dir_all(dag_prob.join("tests/hand")).unwrap();
    fs::write(
        dag_prob.join("problem.toml"),
        r#"title = "DAG Partial"

[limits]
time = "1s"
memory = "256MB"

[package]
checker = "checker.cpp"

[solutions.std]
main = true

[[subtask]]
id = "s2"
score = 60
scoring = "min"
depends = ["s1"]

[[subtask]]
id = "s1"
score = 40
scoring = "min"

[[test]]
file = "tests/hand/t1.in"
subtask = "s1"

[[test]]
file = "tests/hand/t2.in"
subtask = "s2"
"#,
    )
    .unwrap();
    fs::write(dag_prob.join("samples/01.in"), "1\n").unwrap();
    fs::write(dag_prob.join("samples/01.ans"), "1\n").unwrap();
    fs::write(dag_prob.join("tests/hand/t1.in"), "1\n").unwrap();
    fs::write(dag_prob.join("tests/hand/t2.in"), "2\n").unwrap();
    // Custom checker: exact match -> AC (1.0); output == -input -> quitp(0.5) partial credit.
    fs::write(
        dag_prob.join("checker.cpp"),
        r#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    int x = inf.readInt();
    int pa = ouf.readInt();
    int ja = ans.readInt();
    if (pa == ja) quitf(_ok, "full");
    if (pa == -x) quitp(0.5, "half");
    quitf(_wa, "wrong");
}
"#,
    )
    .unwrap();
    fs::write(
        dag_prob.join("solutions/std.cpp"),
        "#include <iostream>\nint main(){int x; if(std::cin>>x) std::cout<<x<<\"\\n\";}\n",
    )
    .unwrap();

    // External solution gets 0.5 on t1 (s1) and 1.0 on t2 (s2).
    // With reference evaluator: s1 = 40 * 0.5 = 20, s2 = 60 * min(1.0, 0.5) = 30 -> total = 50.
    let partial_sol = ext_dir.path().join("partial.cpp");
    fs::write(
        &partial_sol,
        "#include <iostream>\nint main(){int x; if(std::cin>>x) std::cout<<(x==1 ? -1 : x)<<\"\\n\";}\n",
    )
    .unwrap();
    let run_opts = ExternalRunOptions {
        auto_build: true,
        cache_dir: Some(cache),
        jobs: Some(1),
        ..Default::default()
    };
    let rep = run_external_solutions_for_problem(
        &ws,
        "subtask-dag",
        std::slice::from_ref(&partial_sol),
        &run_opts,
        None,
    )
    .unwrap();
    assert_eq!(rep.submissions.len(), 1);
    let sub = &rep.submissions[0];
    assert_eq!(sub.verdict, Verdict::AC, "{sub:#?}");
    assert_eq!(sub.max_score, Some(100));
    assert!(
        (sub.total_score.unwrap_or(-1.0) - 50.0).abs() < 1e-6,
        "expected partial-credit Min DAG score 50.0, got {sub:#?}"
    );
}

#[test]
fn contest_scoped_sanitize_and_inspect_respect_overrides_and_frozen_snapshots() {
    if detect_toolchain(None).active.is_none() {
        return;
    }
    let (_dir, ws, cache) = setup_workspace();
    create_apb_package(&ws, "scope-prob", false);

    // Contest with a time-limit override so contest package_hash != standalone package_hash.
    ws.write(
        "contests/c-scope/contest.toml",
        b"name = \"Scope Contest\"\n\n[[problem]]\nid = \"scope-prob\"\nlabel = \"A\"\nlimits = { time = \"2s\" }\n",
    )
    .unwrap();

    // 1. Build standalone with Debug (leaves standalone report.json unverified/subset),
    //    while building contest scope with Verify.
    let standalone_opts = BuildOptions {
        mode: BuildMode::Debug,
        tests: vec!["1".to_owned()],
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    build_package(&ws, "scope-prob", &standalone_opts, None, None).unwrap();

    let contest_verify_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache.clone()),
        contest: Some("c-scope".to_owned()),
        ..Default::default()
    };
    let contest_report =
        build_package(&ws, "scope-prob", &contest_verify_opts, None, None).unwrap();
    assert!(contest_report.verified, "gates: {:?}", contest_report.gates);

    // inspect_package_in must load last_report & gates from build/contests/c-scope/A/ (verified),
    // NOT from standalone build/problems/scope-prob/ (subset Debug).
    let insp = xcpc_judge::inspect_package_in(&ws, "scope-prob", Some("c-scope")).unwrap();
    assert!(matches!(
        insp.freshness,
        xcpc_judge::PackageFreshness::VerifiedFresh { .. }
    ));
    let last_rep = insp.last_report.as_ref().expect("contest last_report");
    assert!(
        last_rep.verified,
        "expected contest verified report, got {last_rep:?}"
    );
    assert!(!last_rep.subset);

    // 2. Contest-scoped sanitize_package must write build/contests/c-scope/A/sanitizer-report.json
    //    with the contest package_hash and satisfy audit_contest as PassedFresh (when supported).
    let san_opts = SanitizeOptions {
        cache_dir: Some(cache.clone()),
        contest: Some("c-scope".to_owned()),
        ..Default::default()
    };
    let san = sanitize_package(&ws, "scope-prob", &san_opts, None, None).unwrap();
    assert!(
        ws.root()
            .join("build/contests/c-scope/A/sanitizer-report.json")
            .is_file(),
        "contest sanitizer report must be written under build/contests/c-scope/A/"
    );
    assert!(
        !ws.root()
            .join("build/problems/scope-prob/sanitizer-report.json")
            .exists(),
        "contest sanitizer run must not write to standalone problem build dir"
    );
    assert_eq!(san.package_hash, contest_report.package_hash);

    let audit = audit_contest(&ws, "c-scope", &AuditOptions::default()).unwrap();
    if san.status == SanitizerStatus::Passed {
        assert_eq!(
            audit.problems[0].sanitizer_status,
            SanitizerAuditStatus::PassedFresh
        );
    } else {
        assert_eq!(
            audit.problems[0].sanitizer_status,
            SanitizerAuditStatus::Unsupported
        );
    }

    // 3. Freeze contest, delete standalone sanitizer report (none exists) and contest sanitizer
    //    report, then run sanitize_package on the frozen contest -> must sanitize snapshot and
    //    produce PassedFresh in audit_contest.
    ws.freeze_commit("c-scope", &[], None).unwrap();
    fs::remove_file(
        ws.root()
            .join("build/contests/c-scope/A/sanitizer-report.json"),
    )
    .unwrap();
    let san_frozen = sanitize_package(&ws, "scope-prob", &san_opts, None, None).unwrap();
    assert_eq!(san_frozen.package_hash, contest_report.package_hash);
    let audit_frozen = audit_contest(&ws, "c-scope", &AuditOptions::default()).unwrap();
    if san_frozen.status == SanitizerStatus::Passed {
        assert_eq!(
            audit_frozen.problems[0].sanitizer_status,
            SanitizerAuditStatus::PassedFresh
        );
    } else {
        assert_eq!(
            audit_frozen.problems[0].sanitizer_status,
            SanitizerAuditStatus::Unsupported
        );
    }

    // 4. Unverified contest inspect_package_in must include `--contest c-unver` in next_steps.
    ws.write(
        "contests/c-unver/contest.toml",
        b"name = \"Unverified Contest\"\n\n[[problem]]\nid = \"scope-prob\"\nlabel = \"A\"\n",
    )
    .unwrap();
    let insp_unver = xcpc_judge::inspect_package_in(&ws, "scope-prob", Some("c-unver")).unwrap();
    assert!(
        insp_unver
            .next_steps
            .iter()
            .any(|s| s.contains("--contest c-unver")),
        "expected --contest c-unver in next_steps: {:?}",
        insp_unver.next_steps
    );
}
