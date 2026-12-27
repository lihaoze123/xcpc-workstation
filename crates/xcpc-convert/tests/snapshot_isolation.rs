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

fn seed_multifile_contest_template(ws: &xcpc_storage::Workspace, name: &str, marker: &str) {
    let base = xcpc_domain::preset_source("olymp-classic").unwrap();
    let mut files = BTreeMap::new();
    files.insert("core/base.typ".to_owned(), base.as_bytes().to_vec());
    files.insert(
        "banner.typ".to_owned(),
        format!("#let template_marker = \"{marker}\"\n").into_bytes(),
    );
    files.insert(
        "entry.typ".to_owned(),
        b"#import \"core/base.typ\": *\n#import \"banner.typ\": template_marker\n".to_vec(),
    );
    let wrapper = format!("#import \"{name}/entry.typ\": *\n");
    ws.eject_template_bundle(name, wrapper.as_bytes(), &files)
        .unwrap();
}

fn seed_multifile_trd_template(ws: &xcpc_storage::Workspace, name: &str, marker: &str) {
    let base = xcpc_engine::preset_source("trd-compact").unwrap();
    let mut files = BTreeMap::new();
    files.insert("core/base.typ".to_owned(), base.as_bytes().to_vec());
    files.insert(
        "meta.typ".to_owned(),
        format!("#let trd_marker = \"{marker}\"\n").into_bytes(),
    );
    files.insert(
        "entry.typ".to_owned(),
        b"#import \"core/base.typ\": *\n#import \"meta.typ\": trd_marker\n".to_vec(),
    );
    let wrapper = format!("#import \"{name}/entry.typ\": *\n");
    ws.eject_template_bundle(name, wrapper.as_bytes(), &files)
        .unwrap();
}

#[test]
fn multifile_contest_statement_and_editorial_freeze_reproduces_after_deleting_workspace_templates()
{
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    seed_problem(
        &ws,
        "p1",
        "Sum",
        "## Statement\n\nCompute $a + b$.\n\n## Input\n\nTwo integers.\n\n## Output\n\nOne integer.\n",
    );
    ws.write(
        "problems/p1/editorial.md",
        b"Add the two integers directly.\n",
    )
    .unwrap();

    seed_multifile_contest_template(&ws, "stmt-pack", "STMT_PACK_V1");
    seed_multifile_contest_template(&ws, "ed-pack", "ED_PACK_V1");

    ws.compose_contest(
        "multi-round",
        &["p1".to_owned()],
        Some(&ContestMetaPatch {
            name: Some("Multi-file Round".into()),
            language: Some(Language::English),
            template: xcpc_domain::Patch::Set("stmt-pack".into()),
            editorial_template: xcpc_domain::Patch::Set("ed-pack".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    let mut engine = engine_for(ws.root());
    let outcome = publish::freeze_contest(&ws, &mut engine, "multi-round").unwrap();
    assert!(
        outcome.frozen,
        "multi-file contest freeze failed: {:?}",
        outcome.report.diagnostics
    );

    // Verify full bundles were archived into `snapshot/template/` and `snapshot/editorial-template/`.
    assert!(
        ws.root()
            .join("contests/multi-round/snapshot/template/stmt-pack.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("contests/multi-round/snapshot/template/stmt-pack/entry.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("contests/multi-round/snapshot/template/stmt-pack/core/base.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("contests/multi-round/snapshot/editorial-template/ed-pack.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("contests/multi-round/snapshot/editorial-template/ed-pack/entry.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("contests/multi-round/snapshot/editorial-template/ed-pack/core/base.typ")
            .is_file()
    );

    let target = Target::Contest("multi-round".into());
    let (stmt_before, _, stmt_rep_before) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(stmt_rep_before.ok, "{:?}", stmt_rep_before.diagnostics);
    let stmt_pdf_before = stmt_before.unwrap().pdf().unwrap();

    let (ed_before, _, ed_rep_before) =
        publish::check(&ws, &mut engine, &target, Kind::Editorial, None, None).unwrap();
    assert!(ed_rep_before.ok, "{:?}", ed_rep_before.diagnostics);
    let ed_pdf_before = ed_before.unwrap().pdf().unwrap();

    // Delete both original workspace templates completely.
    fs::remove_file(ws.root().join("templates/stmt-pack.typ")).unwrap();
    fs::remove_dir_all(ws.root().join("templates/stmt-pack")).unwrap();
    fs::remove_file(ws.root().join("templates/ed-pack.typ")).unwrap();
    fs::remove_dir_all(ws.root().join("templates/ed-pack")).unwrap();

    // Re-rendering both frozen statements and frozen editorial must succeed identically.
    let (stmt_after, _, stmt_rep_after) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        stmt_rep_after.ok,
        "frozen statements re-render failed after deleting stmt-pack: {:?}",
        stmt_rep_after.diagnostics
    );
    assert_eq!(stmt_pdf_before, stmt_after.unwrap().pdf().unwrap());

    let (ed_after, _, ed_rep_after) =
        publish::check(&ws, &mut engine, &target, Kind::Editorial, None, None).unwrap();
    assert!(
        ed_rep_after.ok,
        "frozen editorial re-render failed after deleting ed-pack: {:?}",
        ed_rep_after.diagnostics
    );
    assert_eq!(ed_pdf_before, ed_after.unwrap().pdf().unwrap());
}

#[test]
fn multifile_trd_freeze_reproduces_after_deleting_workspace_template() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    ws.create_snippet(
        "dsu",
        &SnippetMeta {
            title: "Disjoint Set Union".into(),
            ..Default::default()
        },
        Some("int find(int x) { return x; }\n"),
        Some("Union-Find structure.\n"),
    )
    .unwrap();
    seed_multifile_trd_template(&ws, "trd-pack", "TRD_PACK_V1");
    ws.compose_trd(
        "team-book",
        &[TrdChapter {
            title: "Data Structures".into(),
            items: vec!["dsu".into()],
        }],
        Some(&TrdMetaPatch {
            name: Some("Team Book".into()),
            template: xcpc_domain::Patch::Set("trd-pack".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    let mut engine = engine_for(ws.root());
    let (trd_res, trd_rep) =
        publish::freeze_trd_with_pdf(&ws, &mut engine, "team-book", false, &BTreeMap::new())
            .unwrap();
    assert!(
        trd_res.is_some() && trd_rep.ok,
        "multi-file TRD freeze failed: {:?}",
        trd_rep.diagnostics
    );

    assert!(
        ws.root()
            .join("trds/team-book/snapshot/template/trd-pack.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("trds/team-book/snapshot/template/trd-pack/core/base.typ")
            .is_file()
    );

    let (pdf_before, _, before_rep) =
        publish::compile_trd_pdf_bytes(&ws, &mut engine, "team-book").unwrap();
    assert!(before_rep.ok, "{:?}", before_rep.diagnostics);
    let pdf_before = pdf_before.unwrap();

    // Delete original workspace template completely.
    fs::remove_file(ws.root().join("templates/trd-pack.typ")).unwrap();
    fs::remove_dir_all(ws.root().join("templates/trd-pack")).unwrap();

    // Re-rendering frozen TRD must succeed identically.
    let (pdf_after, _, after_rep) =
        publish::compile_trd_pdf_bytes(&ws, &mut engine, "team-book").unwrap();
    assert!(
        after_rep.ok,
        "frozen TRD re-render failed after deleting trd-pack: {:?}",
        after_rep.diagnostics
    );
    assert_eq!(pdf_before, pdf_after.unwrap());
}

#[test]
fn multifile_fork_template_is_decoupled_from_source() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    seed_problem(
        &ws,
        "p1",
        "ForkTest",
        "## Statement\n\nBody.\n\n## Input\n\nIn.\n\n## Output\n\nOut.\n",
    );
    seed_multifile_contest_template(&ws, "src-pack", "SRC_V1");

    let rel = publish::fork_template(&ws, "src-pack", "forked-pack").unwrap();
    assert_eq!(rel, "templates/forked-pack.typ");
    assert!(ws.root().join("templates/forked-pack/entry.typ").is_file());
    assert!(
        ws.root()
            .join("templates/forked-pack/core/base.typ")
            .is_file()
    );

    // Delete the source template completely.
    fs::remove_file(ws.root().join("templates/src-pack.typ")).unwrap();
    fs::remove_dir_all(ws.root().join("templates/src-pack")).unwrap();

    ws.compose_contest(
        "fork-round",
        &["p1".to_owned()],
        Some(&ContestMetaPatch {
            name: Some("Fork Round".into()),
            language: Some(Language::English),
            template: xcpc_domain::Patch::Set("forked-pack".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    let mut engine = engine_for(ws.root());
    let target = Target::Contest("fork-round".into());
    let (compiled, _, report) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        compiled.is_some() && report.ok,
        "compiling with forked multi-file template after deleting source failed: {:?}",
        report.diagnostics
    );
}

#[test]
fn multifile_detach_build_freeze_and_remove_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    seed_problem(
        &ws,
        "p1",
        "DetachTest",
        "## Statement\n\nBody.\n\n## Input\n\nIn.\n\n## Output\n\nOut.\n",
    );
    seed_multifile_contest_template(&ws, "detach-pack", "DETACH_V1");

    ws.compose_contest(
        "detach-round",
        &["p1".to_owned()],
        Some(&ContestMetaPatch {
            name: Some("Detach Round".into()),
            language: Some(Language::English),
            template: xcpc_domain::Patch::Set("detach-pack".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    ws.detach_contest_template("detach-round").unwrap();
    assert!(
        ws.root()
            .join("contests/detach-round/template/entry.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("contests/detach-round/template/core/base.typ")
            .is_file()
    );

    // Delete the original workspace template completely.
    fs::remove_file(ws.root().join("templates/detach-pack.typ")).unwrap();
    fs::remove_dir_all(ws.root().join("templates/detach-pack")).unwrap();

    // Live build & freeze must succeed using only `contests/detach-round/template.{typ,/}`.
    let mut engine = engine_for(ws.root());
    let target = Target::Contest("detach-round".into());
    let (live_compiled, _, live_report) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        live_compiled.is_some() && live_report.ok,
        "live check with detached multi-file template failed: {:?}",
        live_report.diagnostics
    );

    let outcome = publish::freeze_contest(&ws, &mut engine, "detach-round").unwrap();
    assert!(
        outcome.frozen,
        "freeze with detached multi-file template failed: {:?}",
        outcome.report.diagnostics
    );
    assert!(
        ws.root()
            .join("contests/detach-round/snapshot/template/template.typ")
            .is_file()
    );
    assert!(
        ws.root()
            .join("contests/detach-round/snapshot/template/template/core/base.typ")
            .is_file()
    );

    // Re-render frozen snapshot cleanly.
    let (frozen_compiled, _, frozen_report) =
        publish::check(&ws, &mut engine, &target, Kind::Statements, None, None).unwrap();
    assert!(
        frozen_compiled.is_some() && frozen_report.ok,
        "frozen check after detaching multi-file template failed: {:?}",
        frozen_report.diagnostics
    );

    // Unfreeze and remove detached template -> both `template.typ` and `template/` are deleted.
    ws.unfreeze_contest("detach-round").unwrap();
    ws.remove_contest_template("detach-round").unwrap();
    assert!(
        !ws.root()
            .join("contests/detach-round/template.typ")
            .exists()
    );
    assert!(!ws.root().join("contests/detach-round/template").exists());
}
