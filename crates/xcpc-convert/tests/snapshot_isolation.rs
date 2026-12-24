use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use xcpc_convert::publish::{self, Kind, Target};
use xcpc_domain::{ContestMetaPatch, Language, SnippetMeta, TrdChapter, TrdMetaPatch};
use xcpc_engine::{Engine, FontOptions};
use xcpc_storage::{init_example_workspace_with_options, init_workspace};

fn engine_for(root: &Path) -> Engine {
    Engine::new(&FontOptions::from_env(), Some(root.to_path_buf()))
}

fn seed_problem(ws: &xcpc_storage::Workspace, id: &str, title: &str, statement_en: &str) {
    ws.create_problem(id, title).unwrap();
    ws.write(
        &format!("problems/{id}/statement.en.md"),
        statement_en.as_bytes(),
    )
    .unwrap();
}

#[test]
fn frozen_welcome_round_isolated_from_live_mutation_and_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_example_workspace_with_options(dir.path(), None, Language::English).unwrap();
    let mut engine = engine_for(ws.root());

    // Freeze `welcome-round` (where `typst-showcase` imports `/problems/crc-check/figures.typ`).
    let outcome = publish::freeze_contest(&ws, &mut engine, "welcome-round").unwrap();
    assert!(
        outcome.frozen,
        "welcome-round freeze failed: {:?}",
        outcome.report.diagnostics
    );

    let target = Target::Contest("welcome-round".into());

    // Build frozen PDF before mutating live `problems/crc-check/figures.typ`.
    let (compiled_before, _, report_before) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        report_before.ok,
        "frozen check before mutation failed: {:?}",
        report_before.diagnostics
    );
    let pdf_before = compiled_before.unwrap().pdf().unwrap();

    // Mutate live `problems/crc-check/figures.typ` dramatically.
    let mut live_figures = ws.read_text("problems/crc-check/figures.typ").unwrap();
    live_figures.push_str("\n#let mutated_marker = \"LIVE_MUTATED_SHOULD_NOT_APPEAR\"\n");
    let altered = live_figures.replace("= [", "= [\nLIVE_MUTATION_BREACH ");
    ws.write("problems/crc-check/figures.typ", altered.as_bytes())
        .unwrap();

    // Rebuild frozen contest -> must produce byte-identical PDF.
    let (compiled_after_edit, _, report_after_edit) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        report_after_edit.ok,
        "frozen check after mutation failed: {:?}",
        report_after_edit.diagnostics
    );
    let pdf_after_edit = compiled_after_edit.unwrap().pdf().unwrap();
    assert_eq!(
        pdf_before, pdf_after_edit,
        "frozen welcome-round PDF changed after mutating live problems/crc-check/figures.typ"
    );

    // Delete live `problems/crc-check` completely -> both `check` and `build` must succeed.
    fs::remove_dir_all(ws.root().join("problems/crc-check")).unwrap();
    assert!(!ws.root().join("problems/crc-check").exists());

    let (compiled_after_delete, _, report_after_delete) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        report_after_delete.ok,
        "frozen check after deleting live crc-check failed: {:?}",
        report_after_delete.diagnostics
    );
    let pdf_after_delete = compiled_after_delete.unwrap().pdf().unwrap();
    assert_eq!(
        pdf_before, pdf_after_delete,
        "frozen welcome-round PDF changed after deleting live problems/crc-check"
    );

    let build_doc = publish::document(&ws, &target, Kind::Statements, None).unwrap();
    let (built_compiled, build_report) = publish::compile(&mut engine, &build_doc);
    assert!(
        build_report.ok,
        "frozen build after deleting live crc-check failed: {:?}",
        build_report.diagnostics
    );
    let built_bytes = built_compiled.unwrap().pdf().unwrap();
    assert_eq!(
        pdf_before, built_bytes,
        "built frozen welcome-round PDF differs from initial frozen PDF"
    );
}

#[test]
fn frozen_contest_transitive_typ_import_resolves_inside_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    seed_problem(
        &ws,
        "alpha",
        "Alpha",
        "## Statement\n\nAlpha body.\n\n## Input\n\nOne integer.\n\n## Output\n\nOne integer.\n",
    );
    ws.write(
        "problems/alpha/helper.typ",
        b"#import \"sub.typ\": tag\n#let banner() = [Snapshot Tag: #tag]\n",
    )
    .unwrap();
    ws.write("problems/alpha/sub.typ", b"#let tag = \"FROZEN_V1\"\n")
        .unwrap();

    seed_problem(
        &ws,
        "beta",
        "Beta",
        "## Statement\n\n```typst\n#import \"/problems/alpha/helper.typ\": banner\n#banner()\n```\n\n## Input\n\nOne integer.\n\n## Output\n\nOne integer.\n",
    );

    ws.compose_contest(
        "round1",
        &["alpha".into(), "beta".into()],
        Some(&ContestMetaPatch {
            name: Some("Round 1".into()),
            language: Some(Language::English),
            ..Default::default()
        }),
    )
    .unwrap();

    let mut engine = engine_for(ws.root());
    let outcome = publish::freeze_contest(&ws, &mut engine, "round1").unwrap();
    assert!(
        outcome.frozen,
        "freeze failed: {:?}",
        outcome.report.diagnostics
    );

    let target = Target::Contest("round1".into());
    let (c1, _, r1) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(r1.ok, "{:?}", r1.diagnostics);
    let pdf1 = c1.unwrap().pdf().unwrap();

    // Mutate transitive live dependency and then delete live `problems/alpha`.
    ws.write("problems/alpha/sub.typ", b"#let tag = \"LIVE_V2\"\n")
        .unwrap();
    let (c2, _, r2) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(r2.ok, "{:?}", r2.diagnostics);
    assert_eq!(pdf1, c2.unwrap().pdf().unwrap());

    fs::remove_dir_all(ws.root().join("problems/alpha")).unwrap();
    let (c3, _, r3) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(r3.ok, "{:?}", r3.diagnostics);
    assert_eq!(pdf1, c3.unwrap().pdf().unwrap());
}

#[test]
fn frozen_trd_with_snippet_typ_helper_isolated_after_live_mutation_and_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    ws.create_snippet(
        "dsu",
        &SnippetMeta {
            title: "Disjoint Set Union".into(),
            tags: vec!["ds".into()],
            ..Default::default()
        },
        Some("struct DSU { int n; };\n"),
        Some(
            "Notes with local Typst helper:\n\n```typst\n#import \"/snippets/dsu/helper.typ\": badge\n#badge()\n```\n",
        ),
    )
    .unwrap();
    ws.write(
        "snippets/dsu/helper.typ",
        b"#import \"sub.typ\": label\n#let badge() = [#label #image(\"assets/dot.svg\", width: 10pt)]\n",
    )
    .unwrap();
    ws.write("snippets/dsu/sub.typ", b"#let label = \"DSU_FROZEN\"\n")
        .unwrap();
    ws.write(
        "snippets/dsu/assets/dot.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><circle cx=\"5\" cy=\"5\" r=\"4\" fill=\"black\"/></svg>\n",
    )
    .unwrap();

    ws.compose_trd(
        "icpc-regional",
        &[TrdChapter {
            title: "Data Structures".into(),
            items: vec!["dsu".into()],
        }],
        Some(&TrdMetaPatch {
            name: Some("ICPC Regional TRD".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    let mut engine = engine_for(ws.root());
    let statuses = BTreeMap::new();
    let (freeze_res, freeze_report) =
        publish::freeze_trd_with_pdf(&ws, &mut engine, "icpc-regional", false, &statuses).unwrap();
    assert!(
        freeze_res.is_some() && freeze_report.ok,
        "TRD freeze failed: {:?}",
        freeze_report.diagnostics
    );

    let (pdf_before, _, rep_before) =
        publish::compile_trd_pdf_bytes(&ws, &mut engine, "icpc-regional").unwrap();
    assert!(rep_before.ok, "{:?}", rep_before.diagnostics);
    let pdf_before = pdf_before.unwrap();

    // Mutate live snippet `.typ` helper and `assets/` -> frozen TRD output must remain identical.
    ws.write(
        "snippets/dsu/sub.typ",
        b"#let label = \"DSU_LIVE_MUTATED\"\n",
    )
    .unwrap();
    ws.write(
        "snippets/dsu/assets/dot.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"><rect width=\"40\" height=\"40\" fill=\"red\"/></svg>\n",
    )
    .unwrap();

    let (pdf_after_edit, _, rep_after_edit) =
        publish::compile_trd_pdf_bytes(&ws, &mut engine, "icpc-regional").unwrap();
    assert!(rep_after_edit.ok, "{:?}", rep_after_edit.diagnostics);
    assert_eq!(pdf_before, pdf_after_edit.unwrap());

    // Delete live `snippets/dsu` completely -> frozen TRD check & PDF build must still succeed identically.
    fs::remove_dir_all(ws.root().join("snippets/dsu")).unwrap();
    let (_, _, check_rep) =
        publish::check_trd(&ws, &mut engine, "icpc-regional", &statuses).unwrap();
    assert!(check_rep.ok, "{:?}", check_rep.diagnostics);

    let (pdf_after_delete, _, rep_after_delete) =
        publish::compile_trd_pdf_bytes(&ws, &mut engine, "icpc-regional").unwrap();
    assert!(rep_after_delete.ok, "{:?}", rep_after_delete.diagnostics);
    assert_eq!(pdf_before, pdf_after_delete.unwrap());
}

#[test]
fn out_of_snapshot_imports_fail_with_access_denied_before_and_after_freeze() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    // Problem `secret` is NOT part of contest `round1`.
    seed_problem(
        &ws,
        "secret",
        "Secret",
        "## Statement\n\nSecret.\n\n## Input\n\nNone.\n\n## Output\n\nNone.\n",
    );
    ws.write(
        "problems/secret/helper.typ",
        b"#let leaked = \"SHOULD_NOT_LOAD\"\n",
    )
    .unwrap();

    // Problem `p1` imports `/problems/secret/helper.typ` (out of contest).
    seed_problem(
        &ws,
        "p1",
        "P1",
        "## Statement\n\n```typst\n#import \"/problems/secret/helper.typ\": leaked\n#leaked\n```\n\n## Input\n\nOne integer.\n\n## Output\n\nOne integer.\n",
    );

    ws.compose_contest(
        "round1",
        &["p1".into()],
        Some(&ContestMetaPatch {
            name: Some("Round 1".into()),
            language: Some(Language::English),
            ..Default::default()
        }),
    )
    .unwrap();

    let mut engine = engine_for(ws.root());

    // Live check succeeds (unfrozen behavior preserved).
    let target = Target::Contest("round1".into());
    let (_, _, live_rep) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        live_rep.ok,
        "live unfrozen check should still succeed: {:?}",
        live_rep.diagnostics
    );

    // Freeze must reject the out-of-snapshot import BEFORE committing.
    let blocked = publish::freeze_contest(&ws, &mut engine, "round1").unwrap();
    assert!(
        !blocked.frozen,
        "freeze must fail for out-of-snapshot import"
    );
    assert!(!blocked.report.ok);
    assert!(
        blocked
            .report
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.message.to_lowercase().contains("access denied")),
        "expected access-denied diagnostic, got: {:?}",
        blocked.report.diagnostics
    );
    assert!(!ws.load_contest("round1").unwrap().meta.frozen);
    assert!(!ws.root().join("contests/round1/snapshot").exists());

    // TRD with snippet importing an unincluded snippet must also fail before freeze commits.
    ws.create_snippet(
        "other-snip",
        &SnippetMeta {
            title: "Other".into(),
            ..Default::default()
        },
        None,
        Some("Other.\n"),
    )
    .unwrap();
    ws.write(
        "snippets/other-snip/helper.typ",
        b"#let leaked = \"NOPE\"\n",
    )
    .unwrap();
    ws.create_snippet(
        "my-snip",
        &SnippetMeta {
            title: "Mine".into(),
            ..Default::default()
        },
        None,
        Some("```typst\n#import \"/snippets/other-snip/helper.typ\": leaked\n#leaked\n```\n"),
    )
    .unwrap();
    ws.compose_trd(
        "bad-trd",
        &[TrdChapter {
            title: "Ch1".into(),
            items: vec!["my-snip".into()],
        }],
        Some(&TrdMetaPatch {
            name: Some("Bad TRD".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    let (trd_res, trd_rep) =
        publish::freeze_trd_with_pdf(&ws, &mut engine, "bad-trd", false, &BTreeMap::new()).unwrap();
    assert!(trd_res.is_none());
    assert!(!trd_rep.ok);
    assert!(
        trd_rep
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.message.to_lowercase().contains("access denied")),
        "expected access-denied diagnostic for TRD freeze, got: {:?}",
        trd_rep.diagnostics
    );
    assert!(!ws.load_trd("bad-trd").unwrap().meta.frozen);
    assert!(!ws.root().join("trds/bad-trd/snapshot").exists());

    // Also verify an already-frozen contest rejects out-of-snapshot imports during check.
    ws.write(
        "problems/p1/statement.en.md",
        b"## Statement\n\nClean.\n\n## Input\n\nOne integer.\n\n## Output\n\nOne integer.\n",
    )
    .unwrap();
    let ok_freeze = publish::freeze_contest(&ws, &mut engine, "round1").unwrap();
    assert!(ok_freeze.frozen, "{:?}", ok_freeze.report.diagnostics);

    // Inject an out-of-snapshot import directly into the frozen snapshot file on disk.
    fs::write(
        ws.root().join("contests/round1/snapshot/A/statement.en.md"),
        "## Statement\n\n```typst\n#import \"/problems/secret/helper.typ\": leaked\n#leaked\n```\n\n## Input\n\nOne integer.\n\n## Output\n\nOne integer.\n",
    )
    .unwrap();
    let (compiled_escaped, _, escaped_rep) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(compiled_escaped.is_none());
    assert!(!escaped_rep.ok);
    assert!(
        escaped_rep
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.message.to_lowercase().contains("access denied")),
        "expected access-denied diagnostic on frozen check, got: {:?}",
        escaped_rep.diagnostics
    );
}
