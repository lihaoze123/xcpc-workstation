use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use xcpc_domain::{
    ExpectVerdict, Language, Limits, PackageConfig, ProblemMeta, SolutionSpec, TestSpec,
};
use xcpc_judge::{BuildMode, BuildOptions, build_package};
use xcpc_packages::{ExportOjOptions, ExportTarget, OjFormat, export_oj_package};
use xcpc_storage::{Workspace, init_workspace};
use zip::ZipArchive;

fn shared_test_cache_dir() -> PathBuf {
    let dir = std::env::var_os("XCPC_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn read_zip_entries(path: &Path) -> BTreeMap<String, (Vec<u8>, Option<u32>)> {
    let file = File::open(path).expect("open output zip");
    let mut archive = ZipArchive::new(file).expect("read output zip");
    let mut map = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).expect("zip entry");
        let name = entry.name().to_owned();
        let mode = entry.unix_mode();
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).expect("read zip bytes");
        map.insert(name, (buf, mode));
    }
    map
}

fn seed_verifiable_problem(ws: &Workspace, slug: &str, custom_checker: bool) {
    let checker_name = if custom_checker {
        "checker.cpp"
    } else {
        "rcmp6"
    };
    let mut solutions = BTreeMap::new();
    solutions.insert(
        "std".to_owned(),
        SolutionSpec {
            main: Some(true),
            expect: Some(ExpectVerdict::Single("AC".to_owned())),
            tags: None,
            score: None,
            subtasks: BTreeMap::new(),
        },
    );
    solutions.insert(
        "wa".to_owned(),
        SolutionSpec {
            main: None,
            expect: Some(ExpectVerdict::Single("WA".to_owned())),
            tags: None,
            score: None,
            subtasks: BTreeMap::new(),
        },
    );

    let meta = ProblemMeta {
        title: format!("Sum Problem {slug}"),
        tags: vec!["math".into(), "easy".into()],
        limits: Limits {
            time: Some("1s".into()),
            memory: Some("256MB".into()),
            ..Default::default()
        },
        package: Some(PackageConfig {
            checker: Some(checker_name.to_owned()),
            runs: None,
        }),
        test: vec![TestSpec {
            file: Some("tests/01.in".into()),
            ..Default::default()
        }],
        solutions,
        ..Default::default()
    };

    ws.save_problem_meta(slug, &meta).unwrap();
    ws.write(
        &format!("problems/{slug}/statement.zh.md"),
        b"Compute $a + b$.\n\n![fig](assets/fig.png)\n\n## \xE8\xBE\x93\xE5\x85\xA5\xE6\xA0\xBC\xE5\xBC\x8F\n\nTwo integers $a, b$.\n\n## \xE8\xBE\x93\xE5\x87\xBA\xE6\xA0\xBC\xE5\xBC\x8F\n\nOne integer $a + b$.\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/editorial.md"),
        b"Just print `a + b`.\n",
    )
    .unwrap();
    // 1x1 transparent PNG so Typst PDF compilation succeeds cleanly with image embedded.
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    ws.write(&format!("problems/{slug}/assets/fig.png"), png_1x1)
        .unwrap();

    ws.write(&format!("problems/{slug}/samples/01.in"), b"1 2\n")
        .unwrap();
    ws.write(&format!("problems/{slug}/samples/01.ans"), b"3\n")
        .unwrap();
    ws.write(&format!("problems/{slug}/tests/01.in"), b"10 20\n")
        .unwrap();

    let validator_cpp = br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 1000, "a");
    inf.readSpace();
    inf.readInt(1, 1000, "b");
    inf.readEoln();
    inf.readEof();
}
"#;
    ws.write(&format!("problems/{slug}/validator.cpp"), validator_cpp)
        .unwrap();
    ws.write(
        &format!("problems/{slug}/tests/validator/valid/01.in"),
        b"3 4\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/tests/validator/invalid/01.in"),
        b"-5 4\n",
    )
    .unwrap();

    let std_cpp = br#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b) << "\n";
}
"#;
    let wa_cpp = br#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b + 1) << "\n";
}
"#;
    ws.write(&format!("problems/{slug}/solutions/std.cpp"), std_cpp)
        .unwrap();
    ws.write(&format!("problems/{slug}/solutions/wa.cpp"), wa_cpp)
        .unwrap();

    if custom_checker {
        let checker_cpp = br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    long long ja = ans.readLong();
    long long pa = ouf.readLong();
    if (ja != pa) quitf(_wa, "expected %lld, found %lld", ja, pa);
    quitf(_ok, "ok");
}
"#;
        ws.write(&format!("problems/{slug}/checker.cpp"), checker_cpp)
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/ok-01/in"), b"1 2\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/ok-01/out"), b"3\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/ok-01/ans"), b"3\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/wa-01/in"), b"1 2\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/wa-01/out"), b"4\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/wa-01/ans"), b"3\n")
            .unwrap();
    }
}

#[test]
fn frozen_contest_end_to_end_isolation_after_live_deletion_and_build_wipe() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let slug = "frozen-iso";
    let contest_id = "icpc-frozen-e2e";

    // Seed workspace-root testlib.h with a unique marker comment.
    let frozen_testlib = format!(
        "// FROZEN_WORKSPACE_TESTLIB_MARKER\n{}",
        xcpc_judge::TESTLIB_H
    );
    ws.write("testlib.h", frozen_testlib.as_bytes()).unwrap();

    // Seed workspace preamble.typ.
    ws.write(
        "templates/preamble.typ",
        b"#let frozen_badge = \"FROZEN-PREAMBLE-OK\"\n",
    )
    .unwrap();

    // Seed a verifiable problem with custom checker, then add attachments, local Typst helper, and custom marker.
    seed_verifiable_problem(&ws, slug, true);
    let orig_toml = ws
        .read_text(&format!("problems/{slug}/problem.toml"))
        .unwrap();
    ws.write(
        &format!("problems/{slug}/problem.toml"),
        format!("{orig_toml}\n[[attachment]]\nfile = \"attachments/hint.txt\"\n").as_bytes(),
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/figures.typ"),
        b"#let helper_note() = [FROZEN_HELPER_OK]\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/statement.md"),
        format!(
            "Read $a, b$ and output $a + b$.\n\n```typst\n#import \"/problems/{slug}/figures.typ\": helper_note\n#helper_note()\n```\n\n## Input\n\nTwo integers.\n\n## Output\n\nOne integer.\n"
        )
        .as_bytes(),
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/attachments/hint.txt"),
        b"frozen-attachment-v1\n",
    )
    .unwrap();
    let orig_checker = ws
        .read_text(&format!("problems/{slug}/checker.cpp"))
        .unwrap();
    ws.write(
        &format!("problems/{slug}/checker.cpp"),
        format!("// FROZEN_CHECKER_MARKER\n{orig_checker}").as_bytes(),
    )
    .unwrap();

    ws.write(
        &format!("contests/{contest_id}/contest.toml"),
        format!(
            "name = \"Frozen E2E Contest\"\nlanguage = \"english\"\n\n[[problem]]\nid = \"{slug}\"\nlabel = \"A\"\n"
        )
        .as_bytes(),
    )
    .unwrap();

    // Verify package before freezing (strict freeze requires verified packages).
    let pre_build = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some(contest_id.to_owned()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(
        pre_build.verified,
        "pre-freeze build failed: {:?}",
        pre_build.gates
    );

    // Freeze contest via publish::freeze_contest.
    let mut engine = xcpc_app::publish::engine(&ws, &xcpc_engine::FontOptions::from_env());
    let freeze_outcome = xcpc_app::publish::freeze_contest(&ws, &mut engine, contest_id).unwrap();
    assert!(
        freeze_outcome.report.ok && freeze_outcome.frozen,
        "freeze_contest failed: {:#?}",
        freeze_outcome.report.diagnostics
    );

    // Verify self-contained snapshot files exist (including workspace testlib.h and helper).
    assert!(
        ws.root()
            .join(format!("contests/{contest_id}/snapshot/testlib.h"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!("contests/{contest_id}/snapshot/A/figures.typ"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!("contests/{contest_id}/snapshot/A/checker.cpp"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!(
                "contests/{contest_id}/snapshot/A/attachments/hint.txt"
            ))
            .is_file()
    );

    // Now delete live problem, break live preamble, mutate live testlib.h, and wipe build/.
    ws.delete_problem(slug).unwrap();
    ws.write("templates/preamble.typ", b"#let broken = (\n")
        .unwrap();
    ws.write("testlib.h", b"// MUTATED_LIVE_TESTLIB\n#error live leak\n")
        .unwrap();
    let build_root = ws.root().join("build");
    if build_root.exists() {
        std::fs::remove_dir_all(&build_root).unwrap();
    }

    // 1. Rebuild strictly for the frozen contest -> writes to build/contests/<id>/A/.
    let build_res = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some(contest_id.to_owned()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(
        build_res.verified,
        "frozen contest rebuild failed: {:?}",
        build_res.gates
    );
    assert!(
        ws.root()
            .join(format!(
                "build/contests/{contest_id}/A/verified_report.json"
            ))
            .is_file()
    );

    // 2. publish::check on frozen contest renders cleanly without live problem or broken preamble.
    let (_compiled, _doc, check_report) = xcpc_app::publish::check(
        &ws,
        &mut engine,
        &xcpc_app::publish::Target::Contest(contest_id.to_owned()),
        xcpc_app::publish::Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        check_report.ok,
        "frozen contest check failed: {:#?}",
        check_report.diagnostics
    );

    // 3. audit_contest succeeds against the frozen snapshot.
    let audit =
        xcpc_judge::audit_contest(&ws, contest_id, &xcpc_judge::AuditOptions::default()).unwrap();
    assert!(
        audit.problems.len() == 1 && audit.problems[0].problem_id == slug,
        "unexpected audit result: {audit:?}"
    );

    // 4. DOMjudge and Hydro exports succeed as verified, using frozen checker/testlib/attachments.
    let dj_out = tmp.path().join("frozen-dj");
    let dj_res = export_oj_package(
        &ws,
        &ExportTarget::Contest(contest_id.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_out.clone(),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(dj_res.artifacts.len(), 1);
    assert!(dj_res.artifacts[0].verified && !dj_res.artifacts[0].forced);
    let dj_entries = read_zip_entries(Path::new(&dj_res.artifacts[0].zip_path));
    let dj_testlib = String::from_utf8_lossy(&dj_entries["output_validators/checker/testlib.h"].0);
    assert!(dj_testlib.contains("FROZEN_WORKSPACE_TESTLIB_MARKER"));
    assert!(!dj_testlib.contains("MUTATED_LIVE_TESTLIB"));
    let dj_checker =
        String::from_utf8_lossy(&dj_entries["output_validators/checker/checker.cpp"].0);
    assert!(dj_checker.contains("FROZEN_CHECKER_MARKER"));

    let hydro_out = tmp.path().join("frozen-hydro");
    let hydro_res = export_oj_package(
        &ws,
        &ExportTarget::Contest(contest_id.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: hydro_out.clone(),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(hydro_res.artifacts.len(), 1);
    assert!(hydro_res.artifacts[0].verified && !hydro_res.artifacts[0].forced);
    let hydro_entries = read_zip_entries(Path::new(&hydro_res.artifacts[0].zip_path));
    assert_eq!(
        hydro_entries["additional_file/hint.txt"].0,
        b"frozen-attachment-v1\n"
    );

    // 5. XCPC export produces non-empty manifest.problems from snapshot and imports cleanly.
    let xcpc_zip = tmp.path().join("frozen.xcpc.zip");
    let xcpc_res = xcpc_packages::export_xcpc_package(
        &ws,
        &ExportTarget::Contest(contest_id.to_owned()),
        &xcpc_packages::ExportXcpcOptions {
            output_path: xcpc_zip.clone(),
        },
    )
    .unwrap();
    assert_eq!(xcpc_res.artifacts[0].problems_count, 1);

    let dst_ws = init_workspace(tmp.path().join("dst-ws")).unwrap();
    let imported = xcpc_packages::import_xcpc_package(
        &dst_ws,
        &xcpc_zip,
        &xcpc_packages::ImportXcpcOptions::default(),
    )
    .unwrap();
    let imported_ids: Vec<&str> = imported.problems.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(imported_ids, vec![slug]);
    assert!(
        dst_ws
            .root()
            .join(format!("problems/{slug}/checker.cpp"))
            .is_file()
    );
}

#[test]
fn contest_build_freeze_audit_release_check_export_without_post_freeze_rebuild() {
    use xcpc_app::publish::{self, Kind, Target};
    use xcpc_domain::{AuditFailOn, CheckStage};
    use xcpc_engine::FontOptions;
    use xcpc_judge::{AuditOptions, VerificationStatus, audit_contest};

    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();

    // Seed two verifiable problems with full release-readiness metadata
    // (statement, editorial, validator self-tests, independent AC, wrong WA).
    for slug in ["plain-prob", "override-prob"] {
        seed_verifiable_problem(&ws, slug, false);
        ws.write(
            &format!("problems/{slug}/editorial.md"),
            b"## Editorial\n\nSum the two integers.\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/solutions/alt_ac.cpp"),
            b"#include <iostream>\nint main(){long long a,b;if(std::cin>>a>>b)std::cout<<(a+b)<<\"\\n\";}\n",
        )
        .unwrap();
        let mut toml =
            std::fs::read_to_string(ws.root().join(format!("problems/{slug}/problem.toml")))
                .unwrap();
        toml.push_str("\n[solutions.alt_ac]\nexpect = \"AC\"\n");
        ws.write(&format!("problems/{slug}/problem.toml"), toml.as_bytes())
            .unwrap();
    }

    let cid = "unified-round";
    ws.write(
        &format!("contests/{cid}/contest.toml"),
        br#"name = "Unified Contest"
language = "english"

[[problem]]
label = "A"
id = "plain-prob"

[[problem]]
label = "B"
id = "override-prob"
title = "Overridden Contest Title B"

[problem.limits]
time = "2s"
memory = "512MB"
"#,
    )
    .unwrap();

    let cache = shared_test_cache_dir();
    for slug in ["plain-prob", "override-prob"] {
        let rep = build_package(
            &ws,
            slug,
            &BuildOptions {
                mode: BuildMode::Verify,
                contest: Some(cid.to_owned()),
                cache_dir: Some(cache.clone()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(
            rep.verified,
            "pre-freeze build failed for {slug}: {:?}",
            rep.gates
        );
    }

    // Both unfrozen contest builds must live under `build/contests/<cid>/<label>/`,
    // with no standalone `build/problems/` artifacts created.
    assert!(
        ws.root()
            .join(format!("build/contests/{cid}/A/verified_report.json"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!("build/contests/{cid}/B/verified_report.json"))
            .is_file()
    );
    assert!(!ws.root().join("build/problems").exists());

    // Freeze the contest (with CheckStage::Release) — must succeed without rebuilding.
    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let freeze_res =
        publish::freeze_contest_with_stage(&ws, &mut engine, cid, CheckStage::Release).unwrap();
    assert!(
        freeze_res.frozen,
        "freeze should succeed with pre-freeze contest-scoped builds: {:#?}",
        freeze_res.report.diagnostics
    );

    // Zero post-freeze rebuilds: audit_contest (fail_on: Error) must pass with both problems Fresh.
    let audit = audit_contest(
        &ws,
        cid,
        &AuditOptions {
            fail_on: AuditFailOn::Error,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        audit.policy_result.passed,
        "post-freeze audit failed: {:#?}",
        audit.policy_result.violations
    );
    assert_eq!(audit.problems.len(), 2);
    assert_eq!(
        audit.problems[0].verification_status,
        VerificationStatus::Fresh
    );
    assert_eq!(
        audit.problems[1].verification_status,
        VerificationStatus::Fresh
    );
    assert_eq!(audit.problems[1].time_limit_ms, Some(2000));

    // Zero post-freeze rebuilds: check --stage release must pass.
    let (_, _, release_check) = publish::check_with_stage(
        &ws,
        &mut engine,
        &Target::Contest(cid.to_owned()),
        Kind::Statements,
        None,
        None,
        CheckStage::Release,
    )
    .unwrap();
    assert!(
        release_check.ok,
        "post-freeze release check failed: {:#?}",
        release_check.diagnostics
    );

    // Zero post-freeze rebuilds: DOMjudge export (force = false) must succeed for both problems.
    let out_dir = tmp.path().join("domjudge-frozen");
    let export_res = export_oj_package(
        &ws,
        &ExportTarget::Contest(cid.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: out_dir.clone(),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(export_res.artifacts.len(), 2);
    for art in &export_res.artifacts {
        assert!(art.verified, "artifact should be verified: {art:?}");
        assert!(!art.forced, "artifact should not be forced: {art:?}");
    }
    let b_entries = read_zip_entries(&out_dir.join("B-override-prob.zip"));
    let b_yaml = String::from_utf8(b_entries["problem.yaml"].0.clone()).unwrap();
    assert!(
        b_yaml.contains("name: Overridden Contest Title B\n"),
        "overridden title missing from exported problem.yaml:\n{b_yaml}"
    );
}
