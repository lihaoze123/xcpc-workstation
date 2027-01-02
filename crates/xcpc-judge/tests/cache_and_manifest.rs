//! Integration tests for transitive header depfile caching, expanded v3 package hashing,
//! compiler identity tracking, advisory build locking, atomic test staging, and test output
//! manifest validation in `xcpc-judge`.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use xcpc_judge::assets::resolve_testlib;
use xcpc_judge::toolchain::compile_cached;
use xcpc_judge::{
    BuildMode, BuildOptions, ExternalRunOptions, JudgeCache, JudgeError, PackageFreshness,
    SourceLanguage, Verdict, build_dir_for, build_package, check_package_freshness,
    check_package_freshness_in_with_cxx, compute_package_hash, detect_toolchain,
    load_verified_report, run_external_solutions_for_problem, verified_report_path_for,
};
use xcpc_storage::{Workspace, init_workspace};

fn setup_workspace() -> (tempfile::TempDir, Workspace, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    let cache = tempfile::tempdir().unwrap();
    (dir, ws, cache)
}

fn create_ab_problem(ws: &Workspace, slug: &str) -> PathBuf {
    ws.create_problem(slug, "A + B").unwrap();
    let prob = ws.root().join("problems").join(slug);
    fs::create_dir_all(prob.join("samples")).unwrap();
    fs::create_dir_all(prob.join("solutions")).unwrap();
    fs::create_dir_all(prob.join("tests/validator/valid")).unwrap();
    fs::create_dir_all(prob.join("tests/validator/invalid")).unwrap();

    fs::write(
        prob.join("problem.toml"),
        r#"title = "A + B"

[limits]
time = "1s"
memory = "256 MiB"

[package]
checker = "wcmp"

[solutions.std]
main = true
expect = "AC"

[solutions.alt]
expect = "AC"

[[test]]
file = "tests/hand-01.in"
"#,
    )
    .unwrap();

    fs::write(prob.join("samples/01.in"), "1 2\n").unwrap();
    fs::write(prob.join("samples/01.ans"), "3\n").unwrap();
    fs::write(prob.join("tests/hand-01.in"), "10 20\n").unwrap();

    fs::write(
        prob.join("validator.cpp"),
        r#"#include "testlib.h"
int main(int argc, char** argv) {
    registerValidation(argc, argv);
    inf.readInt(-1000000, 1000000, "a");
    inf.readSpace();
    inf.readInt(-1000000, 1000000, "b");
    inf.readEoln();
    inf.readEof();
}
"#,
    )
    .unwrap();

    fs::write(prob.join("tests/validator/valid/01.in"), "10 20\n").unwrap();
    fs::write(prob.join("tests/validator/invalid/01.in"), "bad\n").unwrap();

    fs::write(
        prob.join("solutions/helper.h"),
        "inline int compute_sum(int a, int b) { return a + b; }\n",
    )
    .unwrap();

    fs::write(
        prob.join("solutions/std.cpp"),
        r#"#include <iostream>
#include "helper.h"
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << compute_sum(a, b) << "\n";
}
"#,
    )
    .unwrap();

    // Independent AC solution that does NOT include `helper.h`.
    fs::write(
        prob.join("solutions/alt.cpp"),
        r#"#include <iostream>
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b) << "\n";
}
"#,
    )
    .unwrap();

    prob
}

#[test]
fn mutating_solution_local_header_recompiles_only_affected_target_and_fails_verify() {
    let Some(compiler) = detect_toolchain(None).active else {
        return;
    };
    let (_dir, ws, cache_dir) = setup_workspace();
    let prob = create_ab_problem(&ws, "hdr-wa");

    let opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };

    let r1 = build_package(&ws, "hdr-wa", &opts, None, None).unwrap();
    assert!(r1.verified, "initial verify failed: {:?}", r1.diagnostics);
    assert!(r1.ok);

    // Before mutation, both std.cpp and alt.cpp must hit Level 1 cache.
    let cache = JudgeCache::open(cache_dir.path()).unwrap();
    let testlib = resolve_testlib(ws.root(), &prob);
    let std_path = prob.join("solutions/std.cpp");
    let alt_path = prob.join("solutions/alt.cpp");
    let std_bytes = fs::read(&std_path).unwrap();
    let alt_bytes = fs::read(&alt_path).unwrap();
    let lang = SourceLanguage::from_path(&std_path).unwrap();

    let hit_std = compile_cached(
        &cache,
        &compiler,
        lang,
        "sol:std",
        "solutions/std.cpp",
        &std_bytes,
        Some(&std_path),
        &testlib,
    )
    .unwrap();
    assert!(hit_std.cache_hit, "std.cpp should hit cache before edit");

    let hit_alt = compile_cached(
        &cache,
        &compiler,
        lang,
        "sol:alt",
        "solutions/alt.cpp",
        &alt_bytes,
        Some(&alt_path),
        &testlib,
    )
    .unwrap();
    assert!(hit_alt.cache_hit, "alt.cpp should hit cache before edit");

    // Introduce a WA bug into `solutions/helper.h` (same length, rapid rewrite!).
    fs::write(
        prob.join("solutions/helper.h"),
        "inline int compute_sum(int a, int b) { return a - b; }\n",
    )
    .unwrap();

    // Only `std.cpp` (which includes `helper.h`) should miss cache; `alt.cpp` must still hit!
    let miss_std = compile_cached(
        &cache,
        &compiler,
        lang,
        "sol:std",
        "solutions/std.cpp",
        &std_bytes,
        Some(&std_path),
        &testlib,
    )
    .unwrap();
    assert!(
        !miss_std.cache_hit,
        "std.cpp must miss Level 1 cache after helper.h changed"
    );
    assert_ne!(
        miss_std.binary_hash, hit_std.binary_hash,
        "std.cpp binary_hash must change so Level 3 run cache is invalidated"
    );

    let still_hit_alt = compile_cached(
        &cache,
        &compiler,
        lang,
        "sol:alt",
        "solutions/alt.cpp",
        &alt_bytes,
        Some(&alt_path),
        &testlib,
    )
    .unwrap();
    assert!(
        still_hit_alt.cache_hit,
        "alt.cpp does not include helper.h and must stay a cache hit"
    );

    // Full Verify build must now detect WA on `std` against manual sample `01.ans` (`3` vs `-1`).
    let r2 = build_package(&ws, "hdr-wa", &opts, None, None).unwrap();
    assert!(!r2.verified, "broken helper.h must fail strict verify");
    assert!(!r2.ok);
    let std_summary = r2
        .solutions
        .iter()
        .find(|s| s.name == "std")
        .expect("std summary");
    assert_eq!(std_summary.actual_verdict, Verdict::WA);
}

#[test]
fn mutating_resources_root_headers_and_external_checker_invalidates_freshness() {
    if detect_toolchain(None).active.is_none() {
        return;
    }
    let (_dir, ws, cache_dir) = setup_workspace();
    let prob = create_ab_problem(&ws, "res-hash");
    fs::create_dir_all(prob.join("resources")).unwrap();
    fs::write(prob.join("resources/defs.h"), "#define OFFSET 0\n").unwrap();
    fs::write(
        prob.join("solutions/std.cpp"),
        r#"#include <iostream>
#include "../resources/defs.h"
int main() {
    int a, b;
    std::cin >> a >> b;
    std::cout << (a + b + OFFSET) << "\n";
}
"#,
    )
    .unwrap();

    let opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };
    let report = build_package(&ws, "res-hash", &opts, None, None).unwrap();
    assert!(report.verified);
    assert!(matches!(
        check_package_freshness(&ws, "res-hash").unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // Mutating `resources/defs.h` must immediately mark freshness Stale.
    fs::write(prob.join("resources/defs.h"), "#define OFFSET 1\n").unwrap();
    assert!(matches!(
        check_package_freshness(&ws, "res-hash").unwrap(),
        PackageFreshness::Stale { .. }
    ));

    // Adding/mutating a problem-root header (`*.hpp`) must change `compute_package_hash`.
    let h_before_root = compute_package_hash(&ws, "res-hash").unwrap();
    fs::write(prob.join("common.hpp"), "constexpr int K = 1;\n").unwrap();
    let h_after_root_add = compute_package_hash(&ws, "res-hash").unwrap();
    assert_ne!(h_before_root, h_after_root_add);
    fs::write(prob.join("common.hpp"), "constexpr int K = 2;\n").unwrap();
    let h_after_root_edit = compute_package_hash(&ws, "res-hash").unwrap();
    assert_ne!(h_after_root_add, h_after_root_edit);

    // Configuring a custom checker outside the problem root must include its contents in package hash.
    let shared_checker = ws.root().join("shared_checker.cpp");
    fs::write(&shared_checker, "// checker v1\n").unwrap();
    let toml_text = fs::read_to_string(prob.join("problem.toml")).unwrap();
    fs::write(
        prob.join("problem.toml"),
        toml_text.replace(
            "checker = \"wcmp\"",
            "checker = \"../../shared_checker.cpp\"",
        ),
    )
    .unwrap();
    let h_chk_v1 = compute_package_hash(&ws, "res-hash").unwrap();
    fs::write(&shared_checker, "// checker v2\n").unwrap();
    let h_chk_v2 = compute_package_hash(&ws, "res-hash").unwrap();
    assert_ne!(
        h_chk_v1, h_chk_v2,
        "mutating external custom checker must invalidate package hash"
    );
}

#[test]
fn switching_compiler_identity_marks_package_stale() {
    let status = detect_toolchain(None);
    let Some(compiler_a) = status.active.clone() else {
        return;
    };
    assert!(
        !compiler_a.target.is_empty(),
        "DetectedCompiler.target should be populated"
    );

    let (_dir, ws, cache_dir) = setup_workspace();
    create_ab_problem(&ws, "cc-switch");

    // Pick a second distinct compiler identity (another detected compiler such as clang++,
    // or on Unix a wrapper script pointing at compiler_a with a distinct path).
    let wrapper_dir = tempfile::tempdir().unwrap();
    let compiler_b_path: PathBuf =
        if let Some(other) = status.compilers.iter().find(|c| c.path != compiler_a.path) {
            PathBuf::from(&other.path)
        } else {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let p = wrapper_dir.path().join("alt-cxx");
                fs::write(
                    &p,
                    format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", compiler_a.path),
                )
                .unwrap();
                let mut perms = fs::metadata(&p).unwrap().permissions();
                perms.set_mode(0o755);
                fs::set_permissions(&p, perms).unwrap();
                p
            }
            #[cfg(not(unix))]
            {
                return;
            }
        };

    let compiler_a_path = PathBuf::from(&compiler_a.path);
    let opts = BuildOptions {
        mode: BuildMode::Verify,
        cxx_override: Some(compiler_a_path.clone()),
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };
    let report = build_package(&ws, "cc-switch", &opts, None, None).unwrap();
    assert!(report.verified);

    // Fresh under compiler A.
    assert!(matches!(
        check_package_freshness_in_with_cxx(&ws, "cc-switch", None, Some(&compiler_a_path))
            .unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // Switching to compiler B must report Stale.
    assert!(matches!(
        check_package_freshness_in_with_cxx(&ws, "cc-switch", None, Some(&compiler_b_path))
            .unwrap(),
        PackageFreshness::Stale { .. }
    ));
}

#[test]
fn tampering_tests_dir_or_subset_or_interrupted_build_is_handled_safely() {
    if detect_toolchain(None).active.is_none() {
        return;
    }
    let (_dir, ws, cache_dir) = setup_workspace();
    create_ab_problem(&ws, "manifest-guard");

    let verify_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };
    let report = build_package(&ws, "manifest-guard", &verify_opts, None, None).unwrap();
    assert!(report.verified);
    assert!(
        !report.test_outputs.is_empty(),
        "verified report must record test_outputs manifest"
    );
    let verified = load_verified_report(&ws, "manifest-guard").unwrap();
    assert_eq!(verified.test_outputs, report.test_outputs);

    // 1. Subset debug run must NOT mutate verified `tests/` or break VerifiedFresh.
    let subset_opts = BuildOptions {
        mode: BuildMode::Debug,
        tests: vec!["1".to_owned()],
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };
    let sub_rep = build_package(&ws, "manifest-guard", &subset_opts, None, None).unwrap();
    assert!(sub_rep.subset);
    assert!(sub_rep.test_outputs.is_empty());
    assert!(matches!(
        check_package_freshness(&ws, "manifest-guard").unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // 2. Simulated interrupted build (cancelled) must leave `tests/` intact and VerifiedFresh.
    let cancelled = Arc::new(AtomicBool::new(true));
    let cancel_err = build_package(&ws, "manifest-guard", &verify_opts, Some(cancelled), None);
    assert!(matches!(cancel_err, Err(JudgeError::Cancelled)));
    assert!(matches!(
        check_package_freshness(&ws, "manifest-guard").unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // Prepare an external AC submission for `resolve_built_tests` validation.
    let ext_dir = tempfile::tempdir().unwrap();
    let ext_sol = ext_dir.path().join("ext_ac.cpp");
    fs::write(
        &ext_sol,
        "#include <iostream>\nint main(){int a,b;std::cin>>a>>b;std::cout<<(a+b)<<\"\\n\";}\n",
    )
    .unwrap();
    let ext_opts = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };

    // Valid `tests/` succeeds for external runner with `auto_build: false`.
    let ok_ext = run_external_solutions_for_problem(
        &ws,
        "manifest-guard",
        std::slice::from_ref(&ext_sol),
        &ext_opts,
        None,
    )
    .unwrap();
    assert_eq!(ok_ext.submissions[0].verdict, Verdict::AC);

    // 3. Overwriting / truncating `build/problems/manifest-guard/tests/001.in` must make
    //    `check_package_freshness` return `Stale` AND `resolve_built_tests` reject it.
    let tests_dir = build_dir_for(&ws, "manifest-guard").join("tests");
    let test_in = tests_dir.join("001.in");
    let original_in = fs::read(&test_in).unwrap();
    fs::write(&test_in, b"999\n").unwrap();

    assert!(matches!(
        check_package_freshness(&ws, "manifest-guard").unwrap(),
        PackageFreshness::Stale { .. }
    ));
    let err_tampered = run_external_solutions_for_problem(
        &ws,
        "manifest-guard",
        std::slice::from_ref(&ext_sol),
        &ext_opts,
        None,
    );
    assert!(
        matches!(err_tampered, Err(JudgeError::InvalidConfig(_))),
        "tampered tests/ must be rejected by resolve_built_tests when auto_build=false: {err_tampered:?}"
    );

    // Restore `001.in`, then add an unexpected extra file `999.in` -> must also be Stale.
    fs::write(&test_in, &original_in).unwrap();
    assert!(matches!(
        check_package_freshness(&ws, "manifest-guard").unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));
    let extra = tests_dir.join("999.in");
    fs::write(&extra, b"extra\n").unwrap();
    assert!(matches!(
        check_package_freshness(&ws, "manifest-guard").unwrap(),
        PackageFreshness::Stale { .. }
    ));
    fs::remove_file(&extra).unwrap();

    // 4. Backward compatibility: an older `verified_report.json` without `test_outputs`
    //    deserializes cleanly and is treated as `Stale`.
    let verified_path = verified_report_path_for(&ws, "manifest-guard");
    let mut json_val: serde_json::Value =
        serde_json::from_slice(&fs::read(&verified_path).unwrap()).unwrap();
    json_val.as_object_mut().unwrap().remove("test_outputs");
    fs::write(
        &verified_path,
        serde_json::to_vec_pretty(&json_val).unwrap(),
    )
    .unwrap();
    let old_loaded = load_verified_report(&ws, "manifest-guard").expect("backward-compatible load");
    assert!(old_loaded.test_outputs.is_empty());
    assert!(matches!(
        check_package_freshness(&ws, "manifest-guard").unwrap(),
        PackageFreshness::Stale { .. }
    ));
}

#[test]
fn depfile_header_mutations_invalidate_package_freshness_and_legacy_reports_are_stale() {
    if detect_toolchain(None).active.is_none() {
        return;
    }
    let (_dir, ws, cache_dir) = setup_workspace();
    create_ab_problem(&ws, "hdr-guard");

    // 1. Add a problem subdirectory header (`problems/hdr-guard/include/local.hpp`) and a
    //    workspace-shared header (`shared/common.hpp`) outside `problems/hdr-guard/`.
    ws.write(
        "problems/hdr-guard/include/local.hpp",
        b"#pragma once\ninline int local_offset() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "shared/common.hpp",
        b"#pragma once\ninline int shared_offset() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "problems/hdr-guard/solutions/std.cpp",
        br#"#include <iostream>
#include "../include/local.hpp"
#include "../../../shared/common.hpp"
int main() {
    int a, b;
    if (std::cin >> a >> b) {
        std::cout << (a + b + local_offset() + shared_offset()) << "\n";
    }
    return 0;
}
"#,
    )
    .unwrap();

    let verify_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };
    let report = build_package(&ws, "hdr-guard", &verify_opts, None, None).unwrap();
    assert!(report.verified, "gates: {:?}", report.gates);
    let deps = report
        .compiled_deps
        .as_ref()
        .expect("verified build must persist compiled_deps manifest");
    assert!(
        deps.iter().any(|d| d.path.ends_with("include/local.hpp")),
        "compiled_deps should include problem subdirectory header: {deps:#?}"
    );
    assert!(
        deps.iter().any(|d| d.path.ends_with("shared/common.hpp")),
        "compiled_deps should include workspace-shared header: {deps:#?}"
    );
    assert!(matches!(
        check_package_freshness(&ws, "hdr-guard").unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // 2. Mutating the problem subdirectory header must invalidate freshness to Stale.
    ws.write(
        "problems/hdr-guard/include/local.hpp",
        b"#pragma once\ninline int local_offset() { return 1; }\n",
    )
    .unwrap();
    assert!(matches!(
        check_package_freshness(&ws, "hdr-guard").unwrap(),
        PackageFreshness::Stale { .. }
    ));
    // Restore subdirectory header -> VerifiedFresh again.
    ws.write(
        "problems/hdr-guard/include/local.hpp",
        b"#pragma once\ninline int local_offset() { return 0; }\n",
    )
    .unwrap();
    assert!(matches!(
        check_package_freshness(&ws, "hdr-guard").unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // 3. Mutating the workspace-shared header must invalidate freshness to Stale.
    ws.write(
        "shared/common.hpp",
        b"#pragma once\ninline int shared_offset() { return 7; }\n",
    )
    .unwrap();
    assert!(matches!(
        check_package_freshness(&ws, "hdr-guard").unwrap(),
        PackageFreshness::Stale { .. }
    ));
    // Restore workspace-shared header -> VerifiedFresh again.
    ws.write(
        "shared/common.hpp",
        b"#pragma once\ninline int shared_offset() { return 0; }\n",
    )
    .unwrap();
    assert!(matches!(
        check_package_freshness(&ws, "hdr-guard").unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // 4. Legacy `verified_report.json` without `compiled_deps` deserializes cleanly and is Stale.
    let verified_path = verified_report_path_for(&ws, "hdr-guard");
    let mut json_val: serde_json::Value =
        serde_json::from_slice(&fs::read(&verified_path).unwrap()).unwrap();
    json_val.as_object_mut().unwrap().remove("compiled_deps");
    fs::write(
        &verified_path,
        serde_json::to_vec_pretty(&json_val).unwrap(),
    )
    .unwrap();
    let legacy = load_verified_report(&ws, "hdr-guard").expect("legacy report must deserialize");
    assert!(legacy.compiled_deps.is_none());
    assert!(matches!(
        check_package_freshness(&ws, "hdr-guard").unwrap(),
        PackageFreshness::Stale { .. }
    ));
}

#[test]
fn frozen_contest_stays_fresh_after_live_header_and_testlib_edits_and_workspace_move() {
    if detect_toolchain(None).active.is_none() {
        return;
    }
    let parent = tempfile::tempdir().unwrap();
    let ws_a = parent.path().join("ws-a");
    let ws_b = parent.path().join("ws-b");
    fs::create_dir_all(&ws_a).unwrap();
    let ws = xcpc_storage::init_workspace(&ws_a).unwrap();
    let cache_dir = tempfile::tempdir().unwrap();

    create_ab_problem(&ws, "freeze-hdr");
    ws.write(
        "problems/freeze-hdr/solutions/local.hpp",
        b"#pragma once\ninline int local_delta() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "problems/freeze-hdr/solutions/std.cpp",
        br#"#include <iostream>
#include "local.hpp"
int main() {
    int a, b;
    if (std::cin >> a >> b) std::cout << (a + b + local_delta()) << "\n";
    return 0;
}
"#,
    )
    .unwrap();
    // Workspace-root testlib.h so validator compiles against testlib:testlib.h.
    ws.write("testlib.h", xcpc_judge::TESTLIB_H.as_bytes())
        .unwrap();

    ws.write(
        "contests/c-freeze/contest.toml",
        b"name = \"Freeze Test\"\n\n[[problem]]\nid = \"freeze-hdr\"\nlabel = \"A\"\n",
    )
    .unwrap();

    let verify_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        contest: Some("c-freeze".to_owned()),
        ..Default::default()
    };
    let report = build_package(&ws, "freeze-hdr", &verify_opts, None, None).unwrap();
    assert!(report.verified, "gates: {:?}", report.gates);
    let deps = report.compiled_deps.as_ref().expect("compiled_deps");
    assert!(
        deps.iter().any(|d| d.path == "problem:solutions/local.hpp"),
        "expected problem-relative header key, got {deps:#?}"
    );
    assert!(
        deps.iter().any(|d| d.path == "testlib:testlib.h"),
        "expected testlib key, got {deps:#?}"
    );

    // Freeze the contest (archives problem judge dir + workspace testlib.h into snapshot/).
    ws.freeze_commit("c-freeze", &[], None).unwrap();

    // Delete live problem header and mutate live workspace testlib.h.
    fs::remove_file(ws.root().join("problems/freeze-hdr/solutions/local.hpp")).unwrap();
    ws.write("testlib.h", b"// mutated live testlib\n").unwrap();

    assert!(matches!(
        xcpc_judge::check_package_freshness_in(&ws, "freeze-hdr", Some("c-freeze")).unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));
    let insp = xcpc_judge::inspect_package_in(&ws, "freeze-hdr", Some("c-freeze")).unwrap();
    assert!(matches!(
        insp.freshness,
        PackageFreshness::VerifiedFresh { .. }
    ));

    // Move workspace to a new directory -> frozen contest must stay VerifiedFresh.
    drop(ws);
    fs::rename(&ws_a, &ws_b).unwrap();
    let ws_moved = Workspace::open(&ws_b, false).unwrap();
    assert!(matches!(
        xcpc_judge::check_package_freshness_in(&ws_moved, "freeze-hdr", Some("c-freeze")).unwrap(),
        PackageFreshness::VerifiedFresh { .. }
    ));

    // Legacy verified_report.json with raw absolute path must evaluate as Stale.
    let verified_path = ws_b.join("build/contests/c-freeze/A/verified_report.json");
    let mut json_val: serde_json::Value =
        serde_json::from_slice(&fs::read(&verified_path).unwrap()).unwrap();
    let abs_snap_hdr = ws_b
        .join("contests/c-freeze/snapshot/A/solutions/local.hpp")
        .to_string_lossy()
        .into_owned();
    json_val["compiled_deps"][0]["path"] = serde_json::Value::String(abs_snap_hdr);
    fs::write(
        &verified_path,
        serde_json::to_vec_pretty(&json_val).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        xcpc_judge::check_package_freshness_in(&ws_moved, "freeze-hdr", Some("c-freeze")).unwrap(),
        PackageFreshness::Stale { .. }
    ));
}

#[test]
fn external_runner_rejects_stale_tests_after_source_header_or_contest_override_edits() {
    if detect_toolchain(None).active.is_none() {
        return;
    }
    let (_dir, ws, cache_dir) = setup_workspace();
    create_ab_problem(&ws, "ext-stale");
    ws.write(
        "problems/ext-stale/include/offset.hpp",
        b"#pragma once\ninline int extra_offset() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "problems/ext-stale/solutions/std.cpp",
        br#"#include <iostream>
#include "../include/offset.hpp"
int main() {
    int a, b;
    if (std::cin >> a >> b) std::cout << (a + b + extra_offset()) << "\n";
    return 0;
}
"#,
    )
    .unwrap();
    ws.write(
        "contests/c-ext/contest.toml",
        b"name = \"External Scope\"\n\n[[problem]]\nid = \"ext-stale\"\nlabel = \"A\"\n",
    )
    .unwrap();

    // Build and verify standalone problem first.
    let verify_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        ..Default::default()
    };
    let rep = build_package(&ws, "ext-stale", &verify_opts, None, None).unwrap();
    assert!(rep.verified, "gates: {:?}", rep.gates);

    let ext_dir = tempfile::tempdir().unwrap();
    let sol_plus_one = ext_dir.path().join("A.cpp");
    fs::write(
        &sol_plus_one,
        "#include <iostream>\nint main(){int a,b; if(std::cin>>a>>b) std::cout<<(a+b+1)<<\"\\n\";}\n",
    )
    .unwrap();

    // 1. Edit solutions/std.cpp (and sample answer) to output a + b + 1.
    ws.write("problems/ext-stale/samples/01.ans", b"4\n")
        .unwrap();
    ws.write(
        "problems/ext-stale/solutions/std.cpp",
        br#"#include <iostream>
#include "../include/offset.hpp"
int main() {
    int a, b;
    if (std::cin >> a >> b) std::cout << (a + b + 1 + extra_offset()) << "\n";
    return 0;
}
"#,
    )
    .unwrap();

    // With auto_build = false, stale tests must be rejected.
    let no_auto = ExternalRunOptions {
        auto_build: false,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        jobs: Some(1),
        ..Default::default()
    };
    let err = run_external_solutions_for_problem(
        &ws,
        "ext-stale",
        std::slice::from_ref(&sol_plus_one),
        &no_auto,
        None,
    )
    .expect_err("stale tests after std.cpp edit must be rejected when auto_build=false");
    assert!(matches!(err, JudgeError::InvalidConfig(_)), "{err:?}");

    // With auto_build = true, tests rebuild automatically and sol_plus_one gets AC.
    let with_auto = ExternalRunOptions {
        auto_build: true,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        jobs: Some(1),
        ..Default::default()
    };
    let ext_ok = run_external_solutions_for_problem(
        &ws,
        "ext-stale",
        std::slice::from_ref(&sol_plus_one),
        &with_auto,
        None,
    )
    .unwrap();
    assert_eq!(ext_ok.submissions[0].verdict, Verdict::AC);

    // 2. Edit local header -> auto_build = false rejects stale tests.
    ws.write(
        "problems/ext-stale/include/offset.hpp",
        b"#pragma once\ninline int extra_offset() { return 5; }\n",
    )
    .unwrap();
    let err_hdr = run_external_solutions_for_problem(
        &ws,
        "ext-stale",
        std::slice::from_ref(&sol_plus_one),
        &no_auto,
        None,
    )
    .expect_err("stale tests after local header edit must be rejected when auto_build=false");
    assert!(
        matches!(err_hdr, JudgeError::InvalidConfig(_)),
        "{err_hdr:?}"
    );
    ws.write(
        "problems/ext-stale/include/offset.hpp",
        b"#pragma once\ninline int extra_offset() { return 0; }\n",
    )
    .unwrap();

    // 3. Contest scope: build contest tests, then edit contest time override -> auto_build=false rejects.
    let contest_build_opts = BuildOptions {
        mode: BuildMode::Debug,
        cache_dir: Some(cache_dir.path().to_path_buf()),
        contest: Some("c-ext".to_owned()),
        ..Default::default()
    };
    build_package(&ws, "ext-stale", &contest_build_opts, None, None).unwrap();
    let ok_before_override = xcpc_judge::run_external_solutions_for_contest(
        &ws,
        "c-ext",
        ext_dir.path(),
        &no_auto,
        None,
    )
    .unwrap();
    assert_eq!(ok_before_override.submissions[0].verdict, Verdict::AC);

    ws.write(
        "contests/c-ext/contest.toml",
        b"name = \"External Scope\"\n\n[[problem]]\nid = \"ext-stale\"\nlabel = \"A\"\nlimits = { time = \"2s\" }\n",
    )
    .unwrap();
    let err_override = xcpc_judge::run_external_solutions_for_contest(
        &ws,
        "c-ext",
        ext_dir.path(),
        &no_auto,
        None,
    )
    .expect_err("stale contest tests after contest.toml override edit must be rejected");
    assert!(
        matches!(err_override, JudgeError::InvalidConfig(_)),
        "{err_override:?}"
    );
}
