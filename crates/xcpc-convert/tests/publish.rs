//! The pipeline end to end: workspace → Typst → pages, with the statement fonts
//! (run in the dev shell, which sets XCPC_FONT_DIRS).

use std::fs;
use std::path::Path;

use xcpc_convert::publish::{self, Kind, Report, Target};
use xcpc_engine::FontOptions;
use xcpc_storage::{Error as StorageError, Workspace};

fn fixture(name: &str) -> Workspace {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/olymp-ref")
        .join(name)
        .join("workspace");
    Workspace::open(root, true).unwrap()
}

fn non_fallback_diagnostics(
    diagnostics: &[xcpc_convert::publish::Diagnostic],
) -> Vec<&xcpc_convert::publish::Diagnostic> {
    diagnostics
        .iter()
        .filter(|d| !d.message.starts_with("FounderType CJK font(s) missing;"))
        .collect()
}

fn build(ws: &Workspace, target: Target, kind: Kind) -> (Option<xcpc_engine::Compiled>, Report) {
    let doc = publish::document(ws, &target, kind, None).unwrap();
    let mut engine = publish::engine(ws, &FontOptions::from_env());
    publish::compile(&mut engine, &doc)
}

fn seed_olymp(root: &Path) {
    fs::create_dir_all(root.join("templates")).unwrap();
    fs::write(
        root.join("templates/olymp-classic.typ"),
        xcpc_engine::preset_source("olymp-classic").unwrap(),
    )
    .unwrap();
}

/// A scratch workspace with one problem.
fn scratch(statement: &str) -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("problems/p");
    fs::create_dir_all(p.join("samples")).unwrap();
    fs::write(dir.path().join("workspace.toml"), "").unwrap();
    seed_olymp(dir.path());
    fs::write(
        p.join("problem.toml"),
        "title = \"P\"\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n",
    )
    .unwrap();
    fs::write(p.join("statement.md"), statement).unwrap();
    fs::write(p.join("samples/01.in"), "1\n").unwrap();
    fs::write(p.join("samples/01.ans"), "2\n").unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    (dir, ws)
}

#[test]
fn a_contest_book_has_its_cover_and_problem_pages() {
    let ws = fixture("contest-zh");
    let (compiled, report) = build(&ws, Target::Contest("contest-zh".into()), Kind::Statements);
    assert!(report.ok, "{:?}", report.diagnostics);
    assert_eq!(compiled.unwrap().page_count(), 5);
    let pages: Vec<_> = report
        .problems
        .iter()
        .map(|p| (p.label.as_str(), p.first, p.count))
        .collect();
    assert_eq!(pages, [("A", 2, 1), ("B", 3, 1), ("C", 4, 2)]);
}

#[test]
fn a_single_problem_has_no_cover() {
    let ws = fixture("contest-zh");
    let (compiled, report) = build(
        &ws,
        Target::Problem("contest-zh-a".into()),
        Kind::Statements,
    );
    assert!(report.ok, "{:?}", report.diagnostics);
    assert_eq!(compiled.unwrap().page_count(), 1);
    assert_eq!(report.problems[0].first, 1);
}

#[test]
fn errors_point_into_the_markdown() {
    // `\left(` without `\right` converts, but Typst cannot evaluate it.
    let (_dir, ws) = scratch("第一段。\n\n## 输入\n\n一行，$\\left( x$。\n");
    let (compiled, report) = build(&ws, Target::Problem("p".into()), Kind::Statements);
    assert!(compiled.is_none() && !report.ok);
    let d = &report.diagnostics[0];
    assert_eq!(
        (d.file.as_deref(), d.line, d.column),
        (Some("problems/p/statement.md"), Some(5), Some(4)),
        "{d:?}"
    );
}

#[test]
fn overflows_are_warnings_with_their_page() {
    let long = "x".repeat(200);
    let (_dir, ws) = scratch(&format!("看这一行：`{long}`\n"));
    let (compiled, report) = build(&ws, Target::Problem("p".into()), Kind::Statements);
    assert!(compiled.is_some());
    let d = report
        .diagnostics
        .iter()
        .find(|d| d.message.contains("right edge"))
        .expect("an overflow");
    assert_eq!((d.severity, d.page), ("warning", Some(1)));
    assert_eq!(d.file.as_deref(), Some("problems/p/statement.md"));
    // The fixtures fit.
    let ws = fixture("contest-en");
    let (_, report) = build(&ws, Target::Contest("contest-en".into()), Kind::Statements);
    let diags = non_fallback_diagnostics(&report.diagnostics);
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn pictures_from_the_problem() {
    let (dir, ws) = scratch("图：![一个点](assets/dot.svg)\n");
    fs::create_dir_all(dir.path().join("problems/p/assets")).unwrap();
    fs::write(
        dir.path().join("problems/p/assets/dot.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><circle cx="5" cy="5" r="4"/></svg>"#,
    )
    .unwrap();
    let (_, report) = build(&ws, Target::Problem("p".into()), Kind::Statements);
    assert!(report.ok, "{:?}", report.diagnostics);
}

#[test]
fn the_editorial_book() {
    let (dir, ws) = scratch("描述。\n");
    fs::write(
        dir.path().join("problems/p/editorial.md"),
        "## 做法\n\n贪心，复杂度 $O(n)$。\n",
    )
    .unwrap();
    let (compiled, report) = build(&ws, Target::Problem("p".into()), Kind::Editorial);
    assert!(report.ok, "{:?}", report.diagnostics);
    assert_eq!(compiled.unwrap().page_count(), 1);
    assert_eq!(
        (report.problems[0].label.as_str(), report.problems[0].first),
        ("A", 1)
    );
    // A contest whose problems have none: warnings, and an empty book still compiles.
    let ws = fixture("contest-zh");
    let (_, report) = build(&ws, Target::Contest("contest-zh".into()), Kind::Editorial);
    let diags = non_fallback_diagnostics(&report.diagnostics);
    assert_eq!(diags.len(), 3, "{diags:?}");
    assert!(diags.iter().all(|d| !d.is_error()));
}

#[test]
fn blank_pages_put_every_problem_on_an_odd_page() {
    let (dir, ws) = scratch("描述。\n");
    let c = dir.path().join("contests/c");
    fs::create_dir_all(&c).unwrap();
    fs::write(
        c.join("contest.toml"),
        "name = \"C\"\nblank-pages = true\n[[problem]]\nid = \"p\"\nlabel = \"A\"\n[[problem]]\nid = \"p\"\nlabel = \"B\"\n",
    )
    .unwrap();
    let (compiled, report) = build(&ws, Target::Contest("c".into()), Kind::Statements);
    assert!(report.ok, "{:?}", report.diagnostics);
    // Cover (page 0), A (1), blank (2), B (3), blank (4).
    assert_eq!(compiled.unwrap().page_count(), 5);
    let firsts: Vec<_> = report.problems.iter().map(|p| p.first).collect();
    assert_eq!(firsts, [2, 4], "{:?}", report.problems);
}

/// Every symbol of the bundled MiTeX scope, through the converter, evaluates in the
/// Typst we use: catches symbols Typst renamed (MiTeX's names are older).
#[test]
fn every_mitex_symbol_evaluates() {
    let spec = include_str!("../../xcpc-engine/templates/mitex/latex/standard.typ");
    let mut commands: Vec<&str> = spec
        .lines()
        .filter(|l| l.contains("define-sym(\""))
        .filter_map(|l| l.trim().split(':').next())
        .map(|k| k.trim_matches('"'))
        .filter(|k| k.chars().all(|c| c.is_ascii_alphabetic()))
        .collect();
    commands.sort();
    commands.dedup();
    assert!(commands.len() > 500, "{}", commands.len());
    let statement: String = commands
        .iter()
        .map(|c| format!("${{\\{c}}}$\n\n"))
        .collect();
    let (_dir, ws) = scratch(&statement);
    let (compiled, report) = build(&ws, Target::Problem("p".into()), Kind::Statements);
    let errors: Vec<_> = report.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert!(compiled.is_some() && errors.is_empty(), "{errors:#?}");
}

/// A table that fits on a page moves whole to the next one (the reference's way); one
/// taller than a page breaks across pages instead of running off it.
#[test]
fn samples_taller_than_a_page_break_across_pages() {
    let (dir, ws) = scratch("描述。\n\n## 输入格式\n\n很多行。\n\n## 输出格式\n\n很多行。\n");
    let long: String = (1..=120).map(|i| format!("{i} {}\n", i * 7)).collect();
    fs::write(dir.path().join("problems/p/samples/01.in"), &long).unwrap();
    fs::write(dir.path().join("problems/p/samples/01.ans"), &long).unwrap();
    let (compiled, report) = build(&ws, Target::Problem("p".into()), Kind::Statements);
    assert!(report.ok, "{:?}", report.diagnostics);
    let pages = compiled.unwrap().page_count();
    assert!(pages >= 3, "{pages}");
    let diags = non_fallback_diagnostics(&report.diagnostics);
    assert!(diags.is_empty(), "nothing runs off a page: {diags:?}");
}

/// A contest's editorial book: a title page with the contents, each editorial from a
/// new page, problems without one left out.
#[test]
fn a_contests_editorial_book_has_a_title_page_and_a_page_per_problem() {
    let (dir, ws) = scratch("描述。\n");
    for (id, editorial) in [
        ("q", Some("## 做法\n\n```cpp\nint main() {}\n```\n")),
        ("r", None),
        ("s", Some("> 引用。\n")),
    ] {
        let p = dir.path().join("problems").join(id);
        fs::create_dir_all(&p).unwrap();
        fs::write(
            p.join("problem.toml"),
            format!("title = \"{id}\"\ntags = [\"dp\"]\n"),
        )
        .unwrap();
        fs::write(p.join("statement.md"), "描述。\n").unwrap();
        if let Some(text) = editorial {
            fs::write(p.join("editorial.md"), text).unwrap();
        }
    }
    let c = dir.path().join("contests/c");
    fs::create_dir_all(&c).unwrap();
    fs::write(
        c.join("contest.toml"),
        "name = \"C\"\n[[problem]]\nid = \"q\"\nlabel = \"A\"\n[[problem]]\nid = \"r\"\nlabel = \"B\"\n[[problem]]\nid = \"s\"\nlabel = \"C\"\n",
    )
    .unwrap();
    let (compiled, report) = build(&ws, Target::Contest("c".into()), Kind::Editorial);
    assert!(compiled.is_some());
    assert_eq!(report.pages, Some(3), "{:?}", report.diagnostics);
    let pages: Vec<_> = report
        .problems
        .iter()
        .map(|p| (p.label.as_str(), p.first))
        .collect();
    assert_eq!(pages, [("A", 2), ("C", 3)]);
    let diags = non_fallback_diagnostics(&report.diagnostics);
    assert_eq!(diags.len(), 1, "B has none: {diags:?}");
}

// ---- Phase 2 Wave 2A: lint + check + locate_point + freeze_contest ---------------------

const TINY_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24"/></svg>"#;

fn write_problem(
    root: &Path,
    id: &str,
    title: &str,
    statement: &str,
    editorial: Option<&str>,
    samples: &[(&str, &str)],
) {
    let p = root.join("problems").join(id);
    fs::create_dir_all(p.join("samples")).unwrap();
    fs::write(
        p.join("problem.toml"),
        format!("title = \"{title}\"\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n"),
    )
    .unwrap();
    fs::write(p.join("statement.md"), statement).unwrap();
    if let Some(ed) = editorial {
        fs::write(p.join("editorial.md"), ed).unwrap();
    }
    for (name, content) in samples {
        fs::write(p.join("samples").join(name), content).unwrap();
    }
}

fn empty_ws() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("workspace.toml"), "").unwrap();
    seed_olymp(dir.path());
    let ws = Workspace::open(dir.path(), false).unwrap();
    (dir, ws)
}

#[test]
fn check_merges_lint_and_compile_without_duplicates_and_supports_unsaved() {
    let (dir, ws) = empty_ws();
    // Problem has:
    // - missing image on disk (line 3, col 1)
    // - external URL image (line 4, col 1)
    // - escaping image path (line 5, col 1)
    // - missing output section (warning)
    // - unpaired sample 02.in + non-contiguous samples 01, 03 (warnings)
    let stmt = "描述。\n\n![miss](assets/miss.svg)\n![ext](https://example.com/x.png)\n![esc](../other/x.png)\n\n## 输入格式\n\n给定整数 $n$。\n";
    write_problem(
        dir.path(),
        "p",
        "P",
        stmt,
        None,
        &[
            ("01.in", "1\n"),
            ("01.ans", "1\n"),
            ("03.in", "3\n"),
            ("03.ans", "3\n"),
            ("04.in", "4\n"),
        ],
    );

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let (compiled, doc, report) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("p".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(compiled.is_none());
    assert!(doc.is_some());
    assert!(!report.ok);

    // Exactly 3 missing_image errors (no duplicates from markdown.rs or Typst file-not-found).
    let img_errs: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.is_error() && d.code.as_deref() == Some(xcpc_lint::code::MISSING_IMAGE))
        .collect();
    assert_eq!(img_errs.len(), 3, "{:#?}", report.diagnostics);
    let mut locs: Vec<_> = img_errs
        .iter()
        .map(|d| (d.file.as_deref(), d.line, d.column))
        .collect();
    locs.sort();
    assert_eq!(
        locs,
        vec![
            (Some("problems/p/statement.md"), Some(3), Some(1)),
            (Some("problems/p/statement.md"), Some(4), Some(1)),
            (Some("problems/p/statement.md"), Some(5), Some(1)),
        ]
    );
    // No duplicate raw Typst `file not found` errors alongside `missing_image`.
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|d| d.code.is_none() && d.message.contains("file not found")),
        "{:#?}",
        report.diagnostics
    );

    // Warnings: missing output section (1), unpaired 04.in (1), non-contiguous (1),
    // and NO missing_editorial when checking Statements!
    assert_eq!(
        report
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_IO_SECTION))
            .count(),
        1
    );
    assert_eq!(
        report
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some(xcpc_lint::code::SAMPLE_UNPAIRED))
            .count(),
        1
    );
    assert_eq!(
        report
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some(xcpc_lint::code::SAMPLE_NON_CONTIGUOUS))
            .count(),
        1
    );
    assert_eq!(
        report
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_EDITORIAL))
            .count(),
        0
    );

    // JSON serialization includes `code` for lint diagnostics and omits it when `None`.
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["ok"], false);
    assert!(
        json["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "missing_image")
    );

    // Unsaved overlay fixes all image errors and adds `## 交互协议` (exempting missing I/O).
    let (compiled_live, _doc_live, report_live) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("p".into()),
        Kind::Statements,
        None,
        Some((
            "problems/p/statement.md",
            "描述。\n\n## 交互协议\n\n交互。\n",
        )),
    )
    .unwrap();
    assert!(compiled_live.is_some());
    assert!(report_live.ok, "{:#?}", report_live.diagnostics);
    assert!(
        !report_live
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_IO_SECTION)),
        "{:#?}",
        report_live.diagnostics
    );
    assert!(
        !report_live
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_IMAGE))
    );

    // Unsaved overlay introducing a missing image on a clean problem triggers live error.
    let (_c2, _d2, report_bad_live) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("p".into()),
        Kind::Statements,
        None,
        Some((
            "problems/p/statement.md",
            "## 输入\nx\n## 输出\n![live](assets/not-there.png)\n",
        )),
    )
    .unwrap();
    assert!(!report_bad_live.ok);
    let live_img: Vec<_> = report_bad_live
        .diagnostics
        .iter()
        .filter(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_IMAGE))
        .collect();
    assert_eq!(live_img.len(), 1, "{:#?}", report_bad_live.diagnostics);
    assert_eq!((live_img[0].line, live_img[0].column), (Some(4), Some(1)));

    // Checking Kind::Editorial reports missing_editorial ONCE (not duplicated with editorials()).
    let (_ce, _de, report_ed) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("p".into()),
        Kind::Editorial,
        None,
        Some(("problems/p/statement.md", "## 输入\nx\n## 输出\ny\n")),
    )
    .unwrap();
    let missing_ed: Vec<_> = report_ed
        .diagnostics
        .iter()
        .filter(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_EDITORIAL))
        .collect();
    assert_eq!(missing_ed.len(), 1, "{:#?}", report_ed.diagnostics);
    assert!(!missing_ed[0].is_error());
}

#[test]
fn check_handles_missing_target_and_contest_missing_problem_gracefully() {
    let (dir, ws) = empty_ws();
    write_problem(dir.path(), "a", "A", "## Input\nx\n", None, &[]); // missing output
    write_problem(
        dir.path(),
        "c",
        "C",
        "## Input\n![m](assets/missing.png)\n## Output\ny\n",
        None,
        &[],
    );
    let cdir = dir.path().join("contests/broken");
    fs::create_dir_all(&cdir).unwrap();
    fs::write(
        cdir.join("contest.toml"),
        "name = \"Broken\"\n\
         [[problem]]\nid = \"a\"\nlabel = \"A\"\n\
         [[problem]]\nid = \"missing-one\"\nlabel = \"B\"\n\
         [[problem]]\nid = \"c\"\nlabel = \"C\"\n",
    )
    .unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // Missing target itself still returns Err(NotFound).
    assert!(matches!(
        publish::check(
            &ws,
            &mut engine,
            &Target::Problem("does-not-exist".into()),
            Kind::Statements,
            None,
            None,
        ),
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        publish::check(
            &ws,
            &mut engine,
            &Target::Contest("does-not-exist".into()),
            Kind::Statements,
            None,
            None,
        ),
        Err(StorageError::NotFound(_))
    ));

    // Contest with an internal missing problem does NOT fail with NotFound:
    // returns Ok((None, None, report)) with missing_problem AND lint results for A & C.
    let (compiled, doc, report) = publish::check(
        &ws,
        &mut engine,
        &Target::Contest("broken".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(compiled.is_none());
    assert!(doc.is_none());
    assert!(!report.ok);
    assert!(report.diagnostics.iter().any(|d| {
        d.is_error()
            && d.code.as_deref() == Some(xcpc_lint::code::MISSING_PROBLEM)
            && d.message.contains("missing-one")
    }));
    assert!(report.diagnostics.iter().any(|d| {
        !d.is_error()
            && d.code.as_deref() == Some(xcpc_lint::code::MISSING_IO_SECTION)
            && d.file.as_deref() == Some("problems/a/statement.md")
    }));
    assert!(report.diagnostics.iter().any(|d| {
        d.is_error()
            && d.code.as_deref() == Some(xcpc_lint::code::MISSING_IMAGE)
            && d.file.as_deref() == Some("problems/c/statement.md")
    }));
}

#[test]
fn freeze_contest_rejects_errors_without_touching_disk_and_respects_guards() {
    let (dir, ws) = empty_ws();
    write_problem(
        dir.path(),
        "a",
        "A",
        "描述。\n\n## 输入\n\n![miss](assets/miss.svg)\n\n## 输出\n\n答案。\n",
        None,
        &[("01.in", "1\n"), ("01.ans", "1\n")],
    );
    let cdir = dir.path().join("contests/c");
    fs::create_dir_all(&cdir).unwrap();
    fs::write(
        cdir.join("contest.toml"),
        "name = \"FreezeTest\"\n[[problem]]\nid = \"a\"\nlabel = \"A\"\n",
    )
    .unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // Read-only workspace is rejected.
    let ro_ws = Workspace::open(dir.path(), true).unwrap();
    assert!(matches!(
        publish::freeze_contest(&ro_ws, &mut engine, "c"),
        Err(StorageError::ReadOnly)
    ));
    // Non-existent contest returns NotFound.
    assert!(matches!(
        publish::freeze_contest(&ws, &mut engine, "no-such-contest"),
        Err(StorageError::NotFound(_))
    ));

    // 1. Missing image blocks freeze without writing snapshot/ or flipping frozen.
    let res = publish::freeze_contest(&ws, &mut engine, "c").unwrap();
    assert!(!res.frozen);
    assert!(!res.report.ok);
    assert!(res.outputs.is_empty());
    assert!(
        res.report
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.code.as_deref() == Some(xcpc_lint::code::MISSING_IMAGE))
    );
    assert!(!cdir.join("snapshot").exists());
    assert!(!ws.load_contest("c").unwrap().meta.frozen);

    // 2. Fix image on disk, introduce statement compile error -> still blocked, no disk write.
    fs::create_dir_all(dir.path().join("problems/a/assets")).unwrap();
    fs::write(dir.path().join("problems/a/assets/miss.svg"), TINY_SVG).unwrap();
    fs::write(
        dir.path().join("problems/a/statement.md"),
        "## 输入\n\n坏公式 $\\left( x$。\n\n## 输出\n\n答案。\n",
    )
    .unwrap();
    let res = publish::freeze_contest(&ws, &mut engine, "c").unwrap();
    assert!(!res.frozen);
    assert!(!res.report.ok);
    assert!(res.outputs.is_empty());
    assert!(!cdir.join("snapshot").exists());

    // 3. Fix statement, add broken editorial.md -> statements pass, editorial error blocks freeze!
    fs::write(
        dir.path().join("problems/a/statement.md"),
        "## 输入\n\n![ok](assets/miss.svg)\n\n## 输出\n\n答案。\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("problems/a/editorial.md"),
        "## 做法\n\n坏题解公式 $\\left( x$。\n",
    )
    .unwrap();
    let res = publish::freeze_contest(&ws, &mut engine, "c").unwrap();
    assert!(!res.frozen);
    assert!(!res.report.ok);
    assert!(res.outputs.is_empty());
    assert!(
        res.report
            .diagnostics
            .iter()
            .any(|d| { d.is_error() && d.file.as_deref() == Some("problems/a/editorial.md") })
    );
    assert!(!cdir.join("snapshot").exists());
    assert!(!ws.load_contest("c").unwrap().meta.frozen);

    // 4. Contest with missing referenced problem blocks freeze cleanly (no NotFound panic/err).
    fs::write(
        cdir.join("contest.toml"),
        "name = \"FreezeTest\"\n[[problem]]\nid = \"a\"\nlabel = \"A\"\n[[problem]]\nid = \"ghost\"\nlabel = \"B\"\n",
    )
    .unwrap();
    let res = publish::freeze_contest(&ws, &mut engine, "c").unwrap();
    assert!(!res.frozen);
    assert!(!res.report.ok);
    assert!(
        res.report.diagnostics.iter().any(|d| {
            d.is_error() && d.code.as_deref() == Some(xcpc_lint::code::MISSING_PROBLEM)
        })
    );
    assert!(!cdir.join("snapshot").exists());

    // 5. Fix editorial & remove ghost -> freezing with the SAME engine succeeds (verifies reset_files).
    fs::write(
        cdir.join("contest.toml"),
        "name = \"FreezeTest\"\n[[problem]]\nid = \"a\"\nlabel = \"A\"\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("problems/a/editorial.md"),
        "## 做法\n\n直接做。\n",
    )
    .unwrap();
    let res = publish::freeze_contest(&ws, &mut engine, "c").unwrap();
    assert!(res.frozen, "{:#?}", res.report.diagnostics);
    assert!(res.report.ok);

    // Freezing again returns AlreadyFrozen.
    assert!(matches!(
        publish::freeze_contest(&ws, &mut engine, "c"),
        Err(StorageError::AlreadyFrozen(_))
    ));
}

#[test]
fn freeze_contest_succeeds_with_warnings_outputs_pdfs_excludes_package_files_and_isolates_snapshot()
{
    let (dir, ws) = empty_ws();
    // Problem A: has editorial, valid asset, plus solutions/ and tests/ that MUST NOT enter snapshot.
    // Also has warning: unpaired sample `02.in`.
    write_problem(
        dir.path(),
        "a",
        "Original A",
        "原始题面 A。\n\n![ok](assets/fig.svg)\n\n## 输入\n\nx\n\n## 输出\n\ny\n",
        Some("## 做法\n\n贪心。\n"),
        &[("01.in", "1\n"), ("01.ans", "2\n"), ("02.in", "orphan\n")],
    );
    fs::create_dir_all(dir.path().join("problems/a/assets")).unwrap();
    fs::write(dir.path().join("problems/a/assets/fig.svg"), TINY_SVG).unwrap();
    fs::create_dir_all(dir.path().join("problems/a/solutions")).unwrap();
    fs::write(
        dir.path().join("problems/a/solutions/std.cpp"),
        "int main(){}\n",
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("problems/a/tests")).unwrap();
    fs::write(dir.path().join("problems/a/tests/01.in"), "secret\n").unwrap();

    // Problem B: NO editorial (warning `missing_editorial`) and missing output section (warning).
    write_problem(
        dir.path(),
        "b",
        "Original B",
        "原始题面 B。\n\n## 输入\n\n输入。\n",
        None,
        &[("01.in", "3\n"), ("01.ans", "4\n")],
    );

    let cdir = dir.path().join("contests/with-ed");
    fs::create_dir_all(&cdir).unwrap();
    fs::write(
        cdir.join("contest.toml"),
        "name = \"With Editorial\"\n\
         [[problem]]\nid = \"a\"\nlabel = \"A\"\ntitle = \"Overridden A\"\n\
         [[problem]]\nid = \"b\"\nlabel = \"B\"\n",
    )
    .unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // Static/dynamic separation: problem `a` has `solutions/std.cpp` and no verified report yet,
    // so freeze_contest must reject without touching disk (never compiling/running silently).
    let unverified = publish::freeze_contest(&ws, &mut engine, "with-ed").unwrap();
    assert!(!unverified.frozen);
    assert!(!unverified.report.ok);
    assert!(
        unverified
            .report
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_lint::code::PACKAGE_UNVERIFIED)),
        "{:#?}",
        unverified.report.diagnostics
    );
    assert!(!cdir.join("snapshot").exists());

    // Seed a fresh strict-verified report matching `a`'s contest-scoped package hash, then freeze succeeds.
    let pkg_hash = xcpc_judge::inspect_package_in(&ws, "a", Some("with-ed"))
        .unwrap()
        .package_hash;
    let build_dir = ws.root().join("build/contests/with-ed/A");
    let verified_path = build_dir.join("verified_report.json");
    let tests_dir = build_dir.join("tests");
    fs::create_dir_all(&tests_dir).unwrap();
    let sample = b"1 2\n";
    fs::write(tests_dir.join("001.in"), sample).unwrap();
    let verified_report = xcpc_judge::BuildReport {
        problem_id: "a".to_owned(),
        package_hash: pkg_hash,
        mode: xcpc_judge::BuildMode::Verify,
        verified: true,
        ok: true,
        subset: false,
        built_at_epoch_secs: 1_700_000_000,
        compiler: None,
        checker: "wcmp".to_owned(),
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
            relative_name: "001.in".to_owned(),
            size_bytes: sample.len() as u64,
            sha256: xcpc_storage::content_hash(sample),
        }],
        compiled_deps: Some(Vec::new()),
        solutions: Vec::new(),
        matrix: Vec::new(),
        gates: Vec::new(),
        safety_margin: xcpc_judge::SafetyMargin::default(),
        diagnostics: Vec::new(),
        repro_commands: Vec::new(),
        next_steps: Vec::new(),
    };
    fs::write(
        &verified_path,
        serde_json::to_vec_pretty(&verified_report).unwrap(),
    )
    .unwrap();

    let outcome = publish::freeze_contest(&ws, &mut engine, "with-ed").unwrap();
    assert!(outcome.frozen, "{:#?}", outcome.report.diagnostics);
    assert!(outcome.report.ok);
    assert_eq!(
        outcome.outputs,
        vec![
            "contests/with-ed/snapshot/with-ed.pdf",
            "contests/with-ed/snapshot/with-ed-editorial.pdf",
        ]
    );

    // Warnings were collected (not blocking) and missing_editorial was NOT duplicated!
    assert_eq!(
        outcome
            .report
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_EDITORIAL))
            .count(),
        1,
        "{:#?}",
        outcome.report.diagnostics
    );
    assert!(
        outcome
            .report
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_lint::code::SAMPLE_UNPAIRED))
    );
    assert!(
        outcome
            .report
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_lint::code::MISSING_IO_SECTION))
    );

    // Both PDFs exist and are valid PDF files.
    let stmts_pdf = fs::read(cdir.join("snapshot/with-ed.pdf")).unwrap();
    let ed_pdf = fs::read(cdir.join("snapshot/with-ed-editorial.pdf")).unwrap();
    assert!(stmts_pdf.starts_with(b"%PDF-"));
    assert!(ed_pdf.starts_with(b"%PDF-"));

    // Snapshot includes assets/, editorial.md, solutions/, tests/, and merged problem.toml.
    assert!(cdir.join("snapshot/A/assets/fig.svg").is_file());
    assert!(cdir.join("snapshot/A/editorial.md").is_file());
    assert!(cdir.join("snapshot/A/solutions/std.cpp").is_file());
    assert!(cdir.join("snapshot/A/tests/01.in").is_file());
    assert!(
        fs::read_to_string(cdir.join("snapshot/A/problem.toml"))
            .unwrap()
            .contains("Overridden A")
    );

    // Modify library problem A (even introducing a broken image) and delete library problem B!
    fs::write(
        dir.path().join("problems/a/statement.md"),
        "已修改！![broken](assets/broken.png)\n",
    )
    .unwrap();
    ws.delete_problem("b").unwrap();

    // Frozen contest still checks & compiles identically from snapshot/.
    let (compiled_after, doc_after, report_after) = publish::check(
        &ws,
        &mut engine,
        &Target::Contest("with-ed".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(compiled_after.is_some());
    assert!(report_after.ok, "{:#?}", report_after.diagnostics);
    let src = &doc_after.unwrap().source;
    assert!(src.contains("原始题面 A"));
    assert!(src.contains("原始题面 B"));
    assert!(!src.contains("已修改"));

    // A contest where NO problem has `editorial.md` generates ONLY statements PDF.
    write_problem(
        dir.path(),
        "noed",
        "NoEd",
        "## Input\nx\n## Output\ny\n",
        None,
        &[],
    );
    let c2 = dir.path().join("contests/no-ed");
    fs::create_dir_all(&c2).unwrap();
    fs::write(
        c2.join("contest.toml"),
        "name = \"No Editorial\"\n[[problem]]\nid = \"noed\"\nlabel = \"A\"\n",
    )
    .unwrap();
    let outcome2 = publish::freeze_contest(&ws, &mut engine, "no-ed").unwrap();
    assert!(outcome2.frozen);
    assert_eq!(outcome2.outputs, vec!["contests/no-ed/snapshot/no-ed.pdf"]);
    assert!(c2.join("snapshot/no-ed.pdf").is_file());
    assert!(!c2.join("snapshot/no-ed-editorial.pdf").exists());
}

#[test]
fn pdf_metadata_sets_title_author_creator_and_preserves_producer() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("workspace.toml"), "").unwrap();
    seed_olymp(dir.path());

    let p = dir.path().join("problems/alpha");
    fs::create_dir_all(&p).unwrap();
    fs::write(
        p.join("problem.toml"),
        "title = \"灯笼小径\"\nauthor = \"chumeng\"\n",
    )
    .unwrap();
    fs::write(
        p.join("statement.md"),
        "正文。\n\n## 输入格式\n\n一个数。\n\n## 输出格式\n\n一个数。\n",
    )
    .unwrap();
    fs::write(p.join("editorial.md"), "## 思路\n\n直接输出。\n").unwrap();

    let c = dir.path().join("contests/spring");
    fs::create_dir_all(&c).unwrap();
    fs::write(
        c.join("contest.toml"),
        "name = \"春季训练赛\"\nauthor = \"命题组\"\nlanguage = \"chinese\"\n[[problem]]\nid = \"alpha\"\nlabel = \"A\"\n",
    )
    .unwrap();

    let ws = Workspace::open(dir.path(), false).unwrap();
    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // 1. Contest statements PDF
    let doc = publish::document(
        &ws,
        &Target::Contest("spring".into()),
        Kind::Statements,
        None,
    )
    .unwrap();
    let (compiled, report) = publish::compile(&mut engine, &doc);
    assert!(report.ok, "{:#?}", report.diagnostics);
    let pdf = compiled.unwrap().pdf().unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(
        text.contains("春季训练赛 试题册"),
        "missing contest statements title in PDF"
    );
    assert!(text.contains("命题组"), "missing contest author in PDF");
    assert!(
        text.contains(&format!("XCPC Workstation {}", env!("CARGO_PKG_VERSION"))),
        "missing Creator in PDF"
    );
    assert!(
        text.contains("dc:title") && text.contains("dc:creator"),
        "expected XMP title/author metadata in PDF"
    );

    // 2. Contest editorial PDF
    let ed_doc = publish::document(
        &ws,
        &Target::Contest("spring".into()),
        Kind::Editorial,
        None,
    )
    .unwrap();
    let (ed_compiled, ed_report) = publish::compile(&mut engine, &ed_doc);
    assert!(ed_report.ok, "{:#?}", ed_report.diagnostics);
    let ed_pdf = ed_compiled.unwrap().pdf().unwrap();
    let ed_text = String::from_utf8_lossy(&ed_pdf);
    assert!(
        ed_text.contains("春季训练赛 题解"),
        "missing contest editorial title in PDF"
    );
    assert!(
        ed_text.contains("命题组"),
        "missing contest author in editorial PDF"
    );

    // 3. Single problem statements PDF
    let p_doc = publish::document(
        &ws,
        &Target::Problem("alpha".into()),
        Kind::Statements,
        None,
    )
    .unwrap();
    let (p_compiled, p_report) = publish::compile(&mut engine, &p_doc);
    assert!(p_report.ok, "{:#?}", p_report.diagnostics);
    let p_pdf = p_compiled.unwrap().pdf().unwrap();
    let p_text = String::from_utf8_lossy(&p_pdf);
    assert!(p_text.contains("灯笼小径"), "missing problem title in PDF");
    assert!(
        !p_text.contains("A. 灯笼小径"),
        "single problem PDF title should not include label prefix"
    );
    assert!(p_text.contains("chumeng"), "missing problem author in PDF");
}

#[test]
fn default_output_uses_sanitized_titles_with_id_fallback() {
    assert_eq!(
        publish::sanitize_filename("  A / B: *?\"<>|  "),
        "A - B- ------"
    );
    assert_eq!(publish::sanitize_filename("   ...  "), "");
    assert_eq!(publish::sanitize_filename("CON"), "");
    assert_eq!(publish::sanitize_filename("nul.txt"), "");
    assert_eq!(publish::sanitize_filename("LPT1"), "");
    assert!(publish::sanitize_filename(&"a".repeat(300)).len() <= 160);
    assert!(publish::sanitize_filename(&"测".repeat(200)).len() <= 160);

    assert_eq!(
        publish::default_output_for_title(
            &Target::Contest("spring".into()),
            Kind::Statements,
            Some("春季训练赛"),
        ),
        "build/春季训练赛-试题册.pdf"
    );
    assert_eq!(
        publish::default_output_for_title(
            &Target::Contest("spring".into()),
            Kind::Editorial,
            Some("春季训练赛"),
        ),
        "build/春季训练赛-题解.pdf"
    );
    assert_eq!(
        publish::default_output_for_title(
            &Target::Problem("alpha".into()),
            Kind::Statements,
            Some("灯笼小径"),
        ),
        "build/灯笼小径.pdf"
    );
    assert_eq!(
        publish::default_output_for_title(
            &Target::Problem("alpha".into()),
            Kind::Statements,
            Some("   "),
        ),
        "build/alpha.pdf"
    );
    assert_eq!(
        publish::default_output_for_title(
            &Target::Contest("empty-name".into()),
            Kind::Statements,
            Some("///"),
        ),
        "build/empty-name-试题册.pdf"
    );
}

#[test]
fn raw_typst_block_passthrough_and_image_width_attribute() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("workspace.toml"), "").unwrap();
    seed_olymp(dir.path());

    let p = dir.path().join("problems/diagram");
    fs::create_dir_all(p.join("assets")).unwrap();
    fs::write(p.join("problem.toml"), "title = \"图示测试\"\n").unwrap();
    fs::write(
        p.join("assets/box.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40"><rect width="120" height="40" fill="#ddd"/></svg>"##,
    )
    .unwrap();
    let statement = concat!(
        "请看下图：\n\n",
        "![图示](assets/box.svg){width=60%}\n\n",
        "```typst\n",
        "#align(center, rect(width: 40%, stroke: 0.5pt)[Typst 直出块])\n",
        "```\n\n",
        "非法范围不吞掉：![原样](assets/box.svg){width=5%}\n\n",
        "## 输入格式\n\n无。\n\n## 输出格式\n\n无。\n",
    );
    fs::write(p.join("statement.md"), statement).unwrap();

    let ws = Workspace::open(dir.path(), false).unwrap();
    let doc = publish::document(
        &ws,
        &Target::Problem("diagram".into()),
        Kind::Statements,
        None,
    )
    .unwrap();

    assert!(
        doc.source.contains(
            "#align(center, image(\"/problems/diagram/assets/box.svg\", alt: \"图示\", width: 60%))"
        ),
        "expected #align(center, image(..., width: 60%)) in:\n{}",
        doc.source
    );
    assert!(
        doc.source
            .contains("#align(center, rect(width: 40%, stroke: 0.5pt)[Typst 直出块])"),
        "expected raw typst block passthrough in:\n{}",
        doc.source
    );
    assert!(!doc.source.contains("lang: \"typst\""));
    // Out-of-range `{width=5%}` falls back to inline `#box(image(...));` + literal text.
    assert!(
        doc.source
            .contains("#box(image(\"/problems/diagram/assets/box.svg\", alt: \"原样\"));")
    );

    // SourceMap points lines inside the `typst` block back to their exact line in `statement.md`.
    let typst_offset = doc.source.find("#align(center, rect").unwrap();
    let (file, line, _) = doc.map.locate(typst_offset).unwrap();
    assert_eq!(file, "problems/diagram/statement.md");
    assert_eq!(line, 6);

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let (compiled, report) = publish::compile(&mut engine, &doc);
    assert!(compiled.is_some());
    assert!(report.ok, "{:#?}", report.diagnostics);
}

#[test]
fn embedded_example_workspace_compiles_cleanly_for_statements_and_editorial() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_example_workspace(dir.path()).unwrap();
    assert_eq!(
        ws.list_problems().unwrap(),
        vec![
            "bipartite-coloring",
            "bracket-balance",
            "crc-check",
            "flow-network-cut",
            "hidden-peak",
            "interval-sum",
            "secret-relay",
            "sliding-window-median",
            "suffix-automaton-lcp",
            "tree-beacon",
            "typst-showcase",
            "weighted-walk",
        ]
    );
    assert_eq!(
        ws.list_contests().unwrap(),
        vec!["oi-mock", "welcome-round"]
    );

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    for (target, kind) in [
        (Target::Contest("welcome-round".into()), Kind::Statements),
        (Target::Contest("welcome-round".into()), Kind::Editorial),
        (Target::Contest("oi-mock".into()), Kind::Statements),
        (Target::Contest("oi-mock".into()), Kind::Editorial),
        (Target::Problem("crc-check".into()), Kind::Statements),
        (Target::Problem("tree-beacon".into()), Kind::Statements),
        (Target::Problem("typst-showcase".into()), Kind::Statements),
        (Target::Problem("interval-sum".into()), Kind::Statements),
        (Target::Problem("hidden-peak".into()), Kind::Statements),
        (Target::Problem("secret-relay".into()), Kind::Statements),
        (Target::Problem("weighted-walk".into()), Kind::Statements),
    ] {
        let (compiled, _, report) =
            publish::check(&ws, &mut engine, &target, kind, None, None).unwrap();
        assert!(compiled.is_some());
        let diags: Vec<_> = non_fallback_diagnostics(&report.diagnostics)
            .into_iter()
            .filter(|d| d.code.as_deref() != Some("package_unverified"))
            .collect();
        assert!(
            diags.is_empty(),
            "example workspace check had diagnostics for {target:?} {kind:?}: {diags:#?}"
        );
    }
}

#[test]
fn embedded_english_example_workspace_compiles_cleanly_for_statements_and_editorial() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_example_workspace_with_options(
        dir.path(),
        None,
        xcpc_domain::Language::English,
    )
    .unwrap();
    assert_eq!(
        ws.list_problems().unwrap(),
        vec![
            "bipartite-coloring",
            "bracket-balance",
            "crc-check",
            "flow-network-cut",
            "hidden-peak",
            "interval-sum",
            "secret-relay",
            "sliding-window-median",
            "suffix-automaton-lcp",
            "tree-beacon",
            "typst-showcase",
            "weighted-walk",
        ]
    );
    assert_eq!(
        ws.list_contests().unwrap(),
        vec!["minimal-round", "welcome-round"]
    );
    assert!(
        dir.path()
            .join("problems/crc-check/statement.en.md")
            .is_file()
    );
    assert!(
        ws.load_problem("crc-check").unwrap().default_language() == xcpc_domain::Language::English
    );

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    for (target, kind) in [
        (Target::Contest("welcome-round".into()), Kind::Statements),
        (Target::Contest("welcome-round".into()), Kind::Editorial),
        (Target::Contest("minimal-round".into()), Kind::Statements),
        (Target::Contest("minimal-round".into()), Kind::Editorial),
        (Target::Problem("crc-check".into()), Kind::Statements),
        (Target::Problem("tree-beacon".into()), Kind::Statements),
        (Target::Problem("typst-showcase".into()), Kind::Statements),
        (Target::Problem("interval-sum".into()), Kind::Statements),
        (Target::Problem("hidden-peak".into()), Kind::Statements),
        (Target::Problem("secret-relay".into()), Kind::Statements),
        (Target::Problem("weighted-walk".into()), Kind::Statements),
    ] {
        let (compiled, _, report) =
            publish::check(&ws, &mut engine, &target, kind, None, None).unwrap();
        assert!(compiled.is_some());
        let diags: Vec<_> = non_fallback_diagnostics(&report.diagnostics)
            .into_iter()
            .filter(|d| d.code.as_deref() != Some("package_unverified"))
            .collect();
        assert!(
            diags.is_empty(),
            "english example workspace check had diagnostics for {target:?} {kind:?}: {diags:#?}"
        );
    }
}

#[test]
fn custom_template_cnoi_and_workspace_preamble_compile_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_example_workspace(dir.path()).unwrap();

    // 1. Switch workspace default template to built-in `cnoi-classic`.
    fs::write(
        dir.path().join("workspace.toml"),
        "template = \"cnoi-classic\"\n",
    )
    .unwrap();

    // 2. Append a custom macro & style tweak to `templates/preamble.typ`.
    let preamble_path = dir.path().join("templates/preamble.typ");
    let mut preamble = fs::read_to_string(&preamble_path).unwrap_or_default();
    preamble.push_str("\n#let xcpc-custom-badge(s) = strong(s)\n#set text(tracking: 0pt)\n");
    fs::write(&preamble_path, preamble).unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let (compiled, doc, report) = publish::check(
        &ws,
        &mut engine,
        &Target::Contest("welcome-round".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(report.ok, "cnoi-classic failed: {:#?}", report.diagnostics);
    assert!(compiled.is_some());
    let doc = doc.unwrap();
    assert!(doc.source.contains("\"/templates/cnoi-classic.typ\""));
    assert!(doc.source.contains("xcpc-custom-badge"));

    // 3. Custom workspace `templates/my-oi.typ` takes precedence when selected.
    fs::create_dir_all(dir.path().join("templates")).unwrap();
    fs::write(
        dir.path().join("templates/my-oi.typ"),
        "#import \"/templates/cnoi-classic.typ\": *\n",
    )
    .unwrap();
    fs::write(dir.path().join("workspace.toml"), "template = \"my-oi\"\n").unwrap();
    let (compiled, doc, report) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("crc-check".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(compiled.is_some());
    assert!(
        report.ok,
        "custom template failed: {:#?}",
        report.diagnostics
    );
    assert!(doc.unwrap().source.contains("\"/templates/my-oi.typ\""));
}

#[test]
fn missing_template_errors_without_fallback_and_local_template_freezes_with_logo_asset() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("p1", "第一题").unwrap();
    ws.write(
        "problems/p1/statement.md",
        "给定正整数 $n$。\n\n## 输入格式\n\n一行一个整数。\n\n## 输出格式\n\n输出答案。\n"
            .as_bytes(),
    )
    .unwrap();
    ws.write("problems/p1/samples/01.in", b"1\n").unwrap();
    ws.write("problems/p1/samples/01.ans", b"1\n").unwrap();
    ws.compose_contest("cup", &["p1".into()], None).unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // 1. Removing templates/olymp-classic.typ causes `missing_template` error (no fallback).
    fs::remove_file(dir.path().join("templates/olymp-classic.typ")).unwrap();
    let (compiled, _doc, report) = publish::check(
        &ws,
        &mut engine,
        &Target::Contest("cup".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(compiled.is_none());
    assert!(!report.ok);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.code.as_deref() == Some(publish::MISSING_TEMPLATE)),
        "expected missing_template error: {:#?}",
        report.diagnostics
    );

    // 2. Re-install olymp-classic preset, detach to contest-local template, and import a logo SVG.
    ws.install_preset_template("olymp-classic", None).unwrap();
    ws.detach_contest_template("cup").unwrap();
    let local_info = publish::inspect_contest_template(&ws, &engine, "cup").unwrap();
    assert_eq!(local_info.id, "local");
    assert_eq!(local_info.path, "contests/cup/template.typ");

    let svg_src_dir = tempfile::tempdir().unwrap();
    let svg_src = svg_src_dir.path().join("badge.svg");
    fs::write(
        &svg_src,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="28" fill="#0B6989"/></svg>"##,
    )
    .unwrap();
    let logo_rel = ws.import_template_image(Some("cup"), &svg_src).unwrap();
    assert_eq!(logo_rel, "contests/cup/assets/badge.svg");

    let mut local_opts = std::collections::BTreeMap::new();
    let mut inner = std::collections::BTreeMap::new();
    inner.insert(
        "cover".to_owned(),
        xcpc_domain::Patch::Set(xcpc_domain::TemplateOptionValue::String("on".into())),
    );
    inner.insert(
        "logo".to_owned(),
        xcpc_domain::Patch::Set(xcpc_domain::TemplateOptionValue::String(logo_rel.clone())),
    );
    local_opts.insert("local".to_owned(), inner);
    ws.update_contest_meta(
        "cup",
        &xcpc_domain::ContestMetaPatch {
            template_options: local_opts,
            ..Default::default()
        },
    )
    .unwrap();

    // 3. Freeze contest: snapshot archives template.typ, template.toml, and snapshot/assets/badge.svg!
    let outcome = publish::freeze_contest(&ws, &mut engine, "cup").unwrap();
    assert!(
        outcome.frozen,
        "freeze failed: {:#?}",
        outcome.report.diagnostics
    );
    assert!(
        dir.path()
            .join("contests/cup/snapshot/template.typ")
            .is_file()
    );
    assert!(
        dir.path()
            .join("contests/cup/snapshot/template.toml")
            .is_file()
    );
    assert!(
        dir.path()
            .join("contests/cup/snapshot/assets/badge.svg")
            .is_file()
    );
    let snap_meta = ws.load_snapshot_template("cup").unwrap();
    assert_eq!(snap_meta.template, "local");
    assert_eq!(
        snap_meta.options.get("logo"),
        Some(&xcpc_domain::TemplateOptionValue::String(
            "contests/cup/snapshot/assets/badge.svg".into()
        ))
    );

    // 4. Delete original template & logo outside snapshot: frozen contest still compiles cleanly!
    fs::remove_file(dir.path().join("templates/olymp-classic.typ")).unwrap();
    fs::remove_file(dir.path().join("contests/cup/template.typ")).unwrap();
    fs::remove_file(dir.path().join(&logo_rel)).unwrap();
    let (recompiled, _doc, re_report) = publish::check(
        &ws,
        &mut engine,
        &Target::Contest("cup".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        re_report.ok && recompiled.is_some(),
        "frozen snapshot failed after deleting external files: {:#?}",
        re_report.diagnostics
    );
    assert_eq!(recompiled.unwrap().page_count(), 2); // cover with logo + 1 problem
}

#[test]
fn freeze_contest_rejects_archived_before_compiling_or_frozen_check() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("p1", "Broken").unwrap();
    // Missing image lint error inside p1.
    ws.write(
        "problems/p1/statement.md",
        b"![missing](assets/nope.png)\n\n## Input\n\nx\n\n## Output\n\ny\n",
    )
    .unwrap();
    ws.compose_contest("c1", &["p1".into()], None).unwrap();
    ws.set_contest_archived("c1", true).unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // 1. Archived contest with lint errors returns Err(Error::Archived), not Ok(frozen: false).
    let err = publish::freeze_contest(&ws, &mut engine, "c1").unwrap_err();
    assert_eq!(err.code(), "contest_archived");

    // 2. Unarchive, fix image, freeze, then archive -> freeze_contest returns Archived (not AlreadyFrozen).
    ws.set_contest_archived("c1", false).unwrap();
    ws.write(
        "problems/p1/statement.md",
        b"Clean.\n\n## Input\n\nx\n\n## Output\n\ny\n",
    )
    .unwrap();
    let frozen = publish::freeze_contest(&ws, &mut engine, "c1").unwrap();
    assert!(frozen.frozen);
    ws.set_contest_archived("c1", true).unwrap();

    let err_both = publish::freeze_contest(&ws, &mut engine, "c1").unwrap_err();
    assert_eq!(err_both.code(), "contest_archived");
}

#[test]
fn minimal_preset_compiles_cjk_math_and_code_blocks_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace_with_template(dir.path(), Some("minimal")).unwrap();
    ws.create_problem("math-code", "公式与代码测试").unwrap();
    ws.write(
        "problems/math-code/statement.md",
        "给定正整数 $n$ 与序列 $a_1, a_2, \\ldots, a_n$，计算：\n\n\
         $$\\sum_{i=1}^{n} a_i^2 \\bmod 998244353$$\n\n\
         行内代码 `int ans = 0;` 与代码块：\n\n\
         ```cpp\nint main() { return 0; }\n```\n\n\
         ## 输入格式\n\n第一行一个整数 $n$。\n\n## 输出格式\n\n输出一个整数。\n"
            .as_bytes(),
    )
    .unwrap();
    ws.write("problems/math-code/samples/01.in", b"3\n1 2 3\n")
        .unwrap();
    ws.write("problems/math-code/samples/01.ans", b"14\n")
        .unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let (compiled, _doc, report) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("math-code".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        report.ok,
        "minimal preset failed with diagnostics: {:#?}",
        report.diagnostics
    );
    assert!(
        non_fallback_diagnostics(&report.diagnostics).is_empty(),
        "unexpected non-fallback warnings: {:#?}",
        report.diagnostics
    );
    assert!(compiled.unwrap().page_count() >= 1);
}

#[test]
fn merged_pdf_statements_and_editorial_without_creating_contest() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();

    for (id, title) in [("p-alpha", "第一题"), ("p-beta", "第二题")] {
        ws.create_problem(id, title).unwrap();
        ws.write(
            &format!("problems/{id}/statement.md"),
            "求 $a + b$。\n\n## 输入格式\n\n两个整数。\n\n## 输出格式\n\n一个整数。\n".as_bytes(),
        )
        .unwrap();
        ws.write(
            &format!("problems/{id}/editorial.md"),
            format!("直接输出 $a + b$ 即可（{title}）。\n").as_bytes(),
        )
        .unwrap();
        ws.write(&format!("problems/{id}/samples/01.in"), b"1 2\n")
            .unwrap();
        ws.write(&format!("problems/{id}/samples/01.ans"), b"3\n")
            .unwrap();
    }

    let ids = vec!["p-alpha".to_owned(), "p-beta".to_owned()];
    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // 1. Statements booklet with custom title -> A, B labels & default filename.
    let opts_stmt = publish::MergedBookOptions {
        title: Some("春季训练题集".into()),
        language: Some(xcpc_domain::Language::Chinese),
        kind: Kind::Statements,
        template: None,
        cover: Some(true),
    };
    let doc = publish::document_problems(&ws, &ids, &opts_stmt).unwrap();
    assert_eq!(
        doc.problems,
        vec![
            ("A".to_owned(), "p-alpha".to_owned()),
            ("B".to_owned(), "p-beta".to_owned()),
        ]
    );

    let outcome = publish::export_merged_pdf(&ws, &mut engine, &ids, &opts_stmt, None).unwrap();
    assert!(
        outcome.report.ok,
        "diagnostics: {:#?}",
        outcome.report.diagnostics
    );
    assert_eq!(outcome.path, "build/春季训练题集-试题册.pdf");
    assert!(outcome.pages >= 2);
    let pdf_bytes = ws.read_bytes(&outcome.path).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"));
    assert!(
        ws.list_contests().unwrap().is_empty(),
        "export_merged_pdf must not create any contests/<id>/ directory"
    );

    // 2. Editorial booklet with default title -> `build/题集-2题-题解.pdf`.
    let opts_ed = publish::MergedBookOptions {
        title: None,
        language: Some(xcpc_domain::Language::Chinese),
        kind: Kind::Editorial,
        template: None,
        cover: None,
    };
    let ed_outcome = publish::export_merged_pdf(&ws, &mut engine, &ids, &opts_ed, None).unwrap();
    assert!(
        ed_outcome.report.ok,
        "diagnostics: {:#?}",
        ed_outcome.report.diagnostics
    );
    assert_eq!(ed_outcome.path, "build/题集-2题-题解.pdf");
    assert!(ed_outcome.pages >= 1);
    assert!(
        ws.read_bytes(&ed_outcome.path)
            .unwrap()
            .starts_with(b"%PDF-")
    );

    // 3. Read-only workspace is rejected upfront.
    let ro_ws = Workspace::open(dir.path(), true).unwrap();
    let err = publish::export_merged_pdf(&ro_ws, &mut engine, &ids, &opts_stmt, None).unwrap_err();
    assert_eq!(err.code(), "read_only");
}

#[test]
fn merged_pdf_over_26_problems_uses_numeric_labels() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();

    let mut ids = Vec::new();
    for i in 1..=28 {
        let id = format!("prob-{i:02}");
        ws.create_problem(&id, &format!("Problem {i}")).unwrap();
        ws.write(
            &format!("problems/{id}/statement.md"),
            b"Body.\n\n## Input\n\nx\n\n## Output\n\ny\n",
        )
        .unwrap();
        ids.push(id);
    }

    let opts = publish::MergedBookOptions {
        title: Some("28 Problems".into()),
        language: Some(xcpc_domain::Language::English),
        kind: Kind::Statements,
        template: None,
        cover: Some(false),
    };
    let doc = publish::document_problems(&ws, &ids, &opts).unwrap();
    assert_eq!(doc.problems.len(), 28);
    assert_eq!(doc.problems[0], ("1".to_owned(), "prob-01".to_owned()));
    assert_eq!(doc.problems[25], ("26".to_owned(), "prob-26".to_owned()));
    assert_eq!(doc.problems[27], ("28".to_owned(), "prob-28".to_owned()));

    // Compile in-memory bytes helper works without writing to disk.
    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let (bytes, report, title) =
        publish::compile_merged_pdf_bytes(&ws, &mut engine, &ids[..2], &opts).unwrap();
    assert!(report.ok, "diagnostics: {:#?}", report.diagnostics);
    assert_eq!(title, "28 Problems");
    assert!(bytes.unwrap().starts_with(b"%PDF-"));
    assert!(ws.list_contests().unwrap().is_empty());
}

#[test]
fn check_stages_draft_ready_release_and_freeze_gating() {
    use xcpc_domain::CheckStage;

    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("stage-p", "Stage Problem").unwrap();
    ws.write(
        "problems/stage-p/statement.md",
        b"Solve it.\n\n## Input\n\nOne integer.\n\n## Output\n\nOne integer.\n",
    )
    .unwrap();
    ws.write("problems/stage-p/samples/01.in", b"1\n").unwrap();
    ws.write("problems/stage-p/samples/01.ans", b"1\n").unwrap();
    ws.write("problems/stage-p/editorial.md", b"Trivial.\n")
        .unwrap();
    ws.write(
        "problems/stage-p/solutions/std.cpp",
        b"int main() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "problems/stage-p/problem.toml",
        b"title = \"Stage Problem\"\n\n[limits]\ntime = \"1s\"\nmemory = \"256MiB\"\n\n[solutions.std]\nmain = true\nexpect = \"AC\"\n",
    )
    .unwrap();
    ws.write(
        "problems/stage-p/validator.cpp",
        b"int main() { return 0; }\n",
    )
    .unwrap();

    // Seed a passing debug build report (`verified: false`) so the package is unverified.
    let debug_hash = xcpc_judge::compute_package_hash(&ws, "stage-p").unwrap();
    let latest_path = xcpc_judge::report_path_for(&ws, "stage-p");
    std::fs::create_dir_all(latest_path.parent().unwrap()).unwrap();
    let debug_report = xcpc_judge::BuildReport {
        problem_id: "stage-p".to_owned(),
        package_hash: debug_hash,
        mode: xcpc_judge::BuildMode::Debug,
        verified: false,
        ok: true,
        subset: false,
        built_at_epoch_secs: 1_700_000_000,
        compiler: None,
        checker: "wcmp".to_owned(),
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
        test_outputs: Vec::new(),
        compiled_deps: Some(Vec::new()),
        solutions: Vec::new(),
        matrix: Vec::new(),
        gates: Vec::new(),
        safety_margin: xcpc_judge::SafetyMargin::default(),
        diagnostics: Vec::new(),
        repro_commands: Vec::new(),
        next_steps: Vec::new(),
    };
    std::fs::write(
        &latest_path,
        serde_json::to_vec_pretty(&debug_report).unwrap(),
    )
    .unwrap();

    ws.write(
        "contests/stage-c/contest.toml",
        b"name = \"Stage Contest\"\n[[problem]]\nid = \"stage-p\"\nlabel = \"A\"\n",
    )
    .unwrap();
    let mut engine = publish::engine(&ws, &FontOptions::from_env());

    // 1. Draft stage passes on debug-built unverified package and downgrades package_unverified to warning.
    let (compiled_draft, _, report_draft) = publish::check_with_stage(
        &ws,
        &mut engine,
        &Target::Problem("stage-p".into()),
        Kind::Statements,
        None,
        None,
        CheckStage::Draft,
    )
    .unwrap();
    assert_eq!(report_draft.stage, CheckStage::Draft);
    assert!(
        report_draft.ok,
        "draft check should pass on unverified package: {:#?}",
        report_draft.diagnostics
    );
    assert!(compiled_draft.is_some());
    assert!(report_draft.diagnostics.iter().any(|d| {
        d.code.as_deref() == Some(xcpc_lint::code::PACKAGE_UNVERIFIED) && d.severity == "warning"
    }));

    // 2. Ready stage (default) fails on package_unverified.
    let (_, _, report_ready) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("stage-p".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report_ready.stage, CheckStage::Ready);
    assert!(!report_ready.ok);
    assert!(report_ready.diagnostics.iter().any(|d| {
        d.code.as_deref() == Some(xcpc_lint::code::PACKAGE_UNVERIFIED) && d.is_error()
    }));

    // 3. Seed a fresh strict verified report, but with release audit failures:
    //    missing_independent_ac, missing_wrong_solution, tight_ac_tle_margin, sanitizer_ub_found,
    //    and missing validator self-test.
    let hash_ready = xcpc_judge::compute_package_hash(&ws, "stage-p").unwrap();
    let verified_path = xcpc_judge::verified_report_path_for(&ws, "stage-p");
    let contest_bdir = ws.root().join("build/contests/stage-c/A");
    let contest_verified_path = contest_bdir.join("verified_report.json");
    let tests_dir = verified_path.parent().unwrap().join("tests");
    let contest_tests_dir = contest_bdir.join("tests");
    std::fs::create_dir_all(&tests_dir).unwrap();
    std::fs::create_dir_all(&contest_tests_dir).unwrap();
    let sample_in = b"1 2\n";
    std::fs::write(tests_dir.join("001.in"), sample_in).unwrap();
    std::fs::write(contest_tests_dir.join("001.in"), sample_in).unwrap();
    let mut verified_report = debug_report.clone();
    verified_report.package_hash = hash_ready.clone();
    verified_report.mode = xcpc_judge::BuildMode::Verify;
    verified_report.verified = true;
    verified_report.test_outputs = vec![xcpc_judge::TestOutputEntry {
        relative_name: "001.in".to_owned(),
        size_bytes: sample_in.len() as u64,
        sha256: xcpc_storage::content_hash(sample_in),
    }];
    verified_report.safety_margin = xcpc_judge::SafetyMargin {
        time_limit_ms: 1000,
        std_max_time_ms: 200,
        std_time_ratio: 0.20,
        slowest_ac_time_ms: Some(400),
        fastest_tle_time_ms: Some(500),
        ..Default::default()
    };
    let verified_bytes = serde_json::to_vec_pretty(&verified_report).unwrap();
    std::fs::write(&verified_path, &verified_bytes).unwrap();
    std::fs::write(&contest_verified_path, &verified_bytes).unwrap();

    let san_path = xcpc_judge::sanitizer_report_path_for(&ws, "stage-p");
    let san_report = xcpc_judge::SanitizerReport {
        problem_id: "stage-p".to_owned(),
        package_hash: hash_ready,
        status: xcpc_judge::SanitizerStatus::Failed,
        ok: false,
        subset: false,
        checked_at_epoch_secs: 1_700_000_000,
        compiler: None,
        unsupported_reason: None,
        relaxed_time_limit_ms: 5000,
        compile_failures: Vec::new(),
        targets: Vec::new(),
        findings: vec![xcpc_judge::SanitizerFinding {
            target: "std".to_owned(),
            kind: xcpc_judge::SanitizerTargetKind::Solution,
            test_index: Some(1),
            test_name: Some("01".to_owned()),
            summary: "AddressSanitizer: heap-buffer-overflow".to_owned(),
            stack_summary: Vec::new(),
            raw_stderr: String::new(),
        }],
        diagnostics: Vec::new(),
        next_steps: Vec::new(),
    };
    std::fs::write(&san_path, serde_json::to_vec_pretty(&san_report).unwrap()).unwrap();

    // Ready passes now, while Release fails with all readiness audit codes!
    let (_, _, report_ready_ok) = publish::check(
        &ws,
        &mut engine,
        &Target::Contest("stage-c".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        report_ready_ok.ok,
        "ready should pass: {:#?}",
        report_ready_ok.diagnostics
    );

    let (_, _, report_release_fail) = publish::check_with_stage(
        &ws,
        &mut engine,
        &Target::Contest("stage-c".into()),
        Kind::Statements,
        None,
        None,
        CheckStage::Release,
    )
    .unwrap();
    assert_eq!(report_release_fail.stage, CheckStage::Release);
    assert!(!report_release_fail.ok);
    for expected_code in [
        "sanitizer_ub_found",
        "tight_ac_tle_margin",
        "missing_independent_ac",
        "missing_wrong_solution",
        "validator_self_test_missing",
    ] {
        assert!(
            report_release_fail
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some(expected_code) && d.is_error()),
            "expected error code {expected_code} in release diagnostics: {:#?}",
            report_release_fail.diagnostics
        );
    }

    // Release freeze refuses to freeze without touching disk.
    let blocked_freeze =
        publish::freeze_contest_with_stage(&ws, &mut engine, "stage-c", CheckStage::Release)
            .unwrap();
    assert!(!blocked_freeze.frozen);
    assert_eq!(blocked_freeze.report.stage, CheckStage::Release);
    assert!(!dir.path().join("contests/stage-c/snapshot").exists());
    assert!(!ws.load_contest("stage-c").unwrap().meta.frozen);

    // 4. Fix all release readiness issues -> Release check and freeze succeed!
    ws.write(
        "problems/stage-p/solutions/alt_ac.cpp",
        b"int main() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "problems/stage-p/solutions/wrong_wa.cpp",
        b"int main() { return 1; }\n",
    )
    .unwrap();
    ws.write(
        "problems/stage-p/problem.toml",
        b"title = \"Stage Problem\"\n\n[limits]\ntime = \"1s\"\nmemory = \"256MiB\"\n\n[solutions.std]\nmain = true\nexpect = \"AC\"\n\n[solutions.alt_ac]\nexpect = \"AC\"\n\n[solutions.wrong_wa]\nexpect = \"WA\"\n",
    )
    .unwrap();

    let clean_hash = xcpc_judge::compute_package_hash(&ws, "stage-p").unwrap();
    verified_report.package_hash = clean_hash.clone();
    verified_report.safety_margin = xcpc_judge::SafetyMargin {
        time_limit_ms: 1000,
        std_max_time_ms: 100,
        std_time_ratio: 0.10,
        slowest_ac_time_ms: Some(150),
        fastest_tle_time_ms: Some(1000),
        ..Default::default()
    };
    verified_report.gates = vec![xcpc_judge::GateResult {
        id: "validator".to_owned(),
        title: "Validator".to_owned(),
        status: xcpc_judge::GateStatus::Pass,
        message: "validator passed".to_owned(),
        file: None,
    }];
    let verified_bytes = serde_json::to_vec_pretty(&verified_report).unwrap();
    std::fs::write(&verified_path, &verified_bytes).unwrap();
    std::fs::write(&contest_verified_path, &verified_bytes).unwrap();

    let mut san_ok = san_report;
    san_ok.package_hash = clean_hash;
    san_ok.status = xcpc_judge::SanitizerStatus::Passed;
    san_ok.ok = true;
    san_ok.findings.clear();
    std::fs::write(&san_path, serde_json::to_vec_pretty(&san_ok).unwrap()).unwrap();

    let (_, _, report_release_prob_ok) = publish::check_with_stage(
        &ws,
        &mut engine,
        &Target::Problem("stage-p".into()),
        Kind::Statements,
        None,
        None,
        CheckStage::Release,
    )
    .unwrap();
    assert_eq!(report_release_prob_ok.stage, CheckStage::Release);
    assert!(
        report_release_prob_ok.ok,
        "problem release check should pass: {:#?}",
        report_release_prob_ok.diagnostics
    );

    let frozen_release =
        publish::freeze_contest_with_stage(&ws, &mut engine, "stage-c", CheckStage::Release)
            .unwrap();
    assert!(
        frozen_release.frozen,
        "release freeze should succeed: {:#?}",
        frozen_release.report.diagnostics
    );
    assert_eq!(frozen_release.report.stage, CheckStage::Release);
    assert!(ws.load_contest("stage-c").unwrap().meta.frozen);
}

#[test]
fn freeze_trd_archives_book_image_assets_and_preflight_validates_snapshot() {
    use std::collections::BTreeMap;

    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();

    // Create a custom TRD template with a `TemplateFieldType::Image` book option.
    ws.write(
        "templates/trd-branded.typ",
        br#"#let schema = (
  fields: (
    (
      key: "cover_logo",
      label: (zh: "Logo", en: "Logo"),
      type: "image",
      scope: "book",
      default: "",
    ),
  ),
)
#let render(doc) = {
  let logo = doc.options.at("cover_logo", default: none)
  if logo != none {
    let path = if logo.starts-with("/") { logo } else { "/" + logo }
    image(path, width: 20pt)
  }
  [= #doc.name]
  for ch in doc.chapters {
    [== #ch.title]
    for sn in ch.items {
      [=== #sn.title]
    }
  }
}
"#,
    )
    .unwrap();

    // Minimal valid 1x1 PNG.
    let png_bytes: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    ws.write("assets/trd-logo.png", png_bytes).unwrap();

    // Create a snippet and a TRD referencing it.
    ws.write(
        "snippets/dsu/snippet.toml",
        b"title = \"Disjoint Set Union\"\n",
    )
    .unwrap();
    ws.write("snippets/dsu/code.hpp", b"struct DSU { int n; };\n")
        .unwrap();
    ws.write(
        "trds/finals-trd/trd.toml",
        br#"name = "Finals TRD"
template = "trd-branded"

[template-options.trd-branded]
cover_logo = "assets/trd-logo.png"

[[chapter]]
title = "DS"
items = ["dsu"]
"#,
    )
    .unwrap();

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let prepared =
        publish::prepare_freeze_trd(&ws, &mut engine, "finals-trd", false, &BTreeMap::new())
            .unwrap();
    let (res, report) = publish::commit_freeze_trd(&ws, prepared, &BTreeMap::new()).unwrap();
    assert!(report.ok, "freeze_trd failed: {:#?}", report.diagnostics);
    assert!(res.is_some());

    // Image asset was archived into trds/finals-trd/snapshot/assets/ and option rewritten.
    assert!(
        ws.root()
            .join("trds/finals-trd/snapshot/assets/trd-logo.png")
            .is_file()
    );
    let snap_tpl_toml = ws
        .read_text("trds/finals-trd/snapshot/template.toml")
        .unwrap();
    assert!(
        snap_tpl_toml.contains("trds/finals-trd/snapshot/assets/trd-logo.png"),
        "expected rewritten snapshot asset path, got:\n{snap_tpl_toml}"
    );

    // Delete live snippet, live image asset, and live custom template.
    fs::remove_dir_all(ws.root().join("snippets/dsu")).unwrap();
    fs::remove_file(ws.root().join("assets/trd-logo.png")).unwrap();
    fs::remove_file(ws.root().join("templates/trd-branded.typ")).unwrap();

    // preflight_trd validates against the frozen snapshot (not live snippets/) and succeeds.
    let preflight = ws.preflight_trd("finals-trd", &BTreeMap::new()).unwrap();
    assert!(preflight.is_empty(), "unexpected preflight: {preflight:?}");

    // Compiling the frozen TRD still succeeds with archived image & snippet.
    let (compiled, _doc, recompile_report) =
        publish::compile_trd(&ws, &mut engine, "finals-trd").unwrap();
    assert!(
        recompile_report.ok && compiled.is_some(),
        "frozen TRD recompile failed: {:#?}",
        recompile_report.diagnostics
    );
}

#[test]
fn check_ready_stage_detects_mutated_problem_subdir_and_workspace_headers() {
    if xcpc_judge::detect_toolchain(None).active.is_none() {
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("hdr-ready", "Header Ready Problem")
        .unwrap();
    ws.write(
        "problems/hdr-ready/statement.md",
        b"Add two integers.\n\n## Input\n\nTwo integers $a, b$.\n\n## Output\n\n$a + b$.\n",
    )
    .unwrap();
    ws.write("problems/hdr-ready/samples/01.in", b"1 2\n")
        .unwrap();
    ws.write("problems/hdr-ready/samples/01.ans", b"3\n")
        .unwrap();
    ws.write("problems/hdr-ready/tests/01.in", b"10 20\n")
        .unwrap();
    ws.write(
        "problems/hdr-ready/problem.toml",
        br#"title = "Header Ready Problem"

[limits]
time = "1s"
memory = "256MiB"

[package]
checker = "ncmp"

[[test]]
file = "tests/01.in"

[solutions.std]
main = true
expect = "AC"
"#,
    )
    .unwrap();
    ws.write(
        "problems/hdr-ready/validator.cpp",
        br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 1000, "a");
    inf.readSpace();
    inf.readInt(1, 1000, "b");
    inf.readEoln();
    inf.readEof();
}
"#,
    )
    .unwrap();
    ws.write("problems/hdr-ready/tests/validator/valid/01.in", b"1 2\n")
        .unwrap();
    ws.write(
        "problems/hdr-ready/tests/validator/invalid/01.in",
        b"-1 2\n",
    )
    .unwrap();
    ws.write(
        "problems/hdr-ready/include/local.hpp",
        b"#pragma once\ninline int local_delta() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "shared/ws_helper.hpp",
        b"#pragma once\ninline int ws_delta() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "problems/hdr-ready/solutions/std.cpp",
        br#"#include <iostream>
#include "../include/local.hpp"
#include "../../../shared/ws_helper.hpp"
int main() {
    int a, b;
    if (std::cin >> a >> b) {
        std::cout << (a + b + local_delta() + ws_delta()) << "\n";
    }
    return 0;
}
"#,
    )
    .unwrap();

    let cache = tempfile::tempdir().unwrap();
    let rep = xcpc_judge::build_package(
        &ws,
        "hdr-ready",
        &xcpc_judge::BuildOptions {
            mode: xcpc_judge::BuildMode::Verify,
            cache_dir: Some(cache.path().to_path_buf()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(rep.verified, "gates: {:?}", rep.gates);

    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let (_, _, ready_ok) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("hdr-ready".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        ready_ok.ok,
        "ready check should pass after verified build: {:#?}",
        ready_ok.diagnostics
    );

    // Mutate problem subdirectory header -> Ready check must fail with PACKAGE_STALE.
    ws.write(
        "problems/hdr-ready/include/local.hpp",
        b"#pragma once\ninline int local_delta() { return 1; }\n",
    )
    .unwrap();
    let (_, _, ready_stale_local) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("hdr-ready".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(!ready_stale_local.ok);
    assert!(
        ready_stale_local
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_lint::code::PACKAGE_STALE)),
        "expected package_stale after problem subdir header mutation: {:#?}",
        ready_stale_local.diagnostics
    );

    // Restore subdirectory header, then mutate workspace-shared header -> PACKAGE_STALE.
    ws.write(
        "problems/hdr-ready/include/local.hpp",
        b"#pragma once\ninline int local_delta() { return 0; }\n",
    )
    .unwrap();
    ws.write(
        "shared/ws_helper.hpp",
        b"#pragma once\ninline int ws_delta() { return 2; }\n",
    )
    .unwrap();
    let (_, _, ready_stale_shared) = publish::check(
        &ws,
        &mut engine,
        &Target::Problem("hdr-ready".into()),
        Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(!ready_stale_shared.ok);
    assert!(
        ready_stale_shared
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(xcpc_lint::code::PACKAGE_STALE)),
        "expected package_stale after workspace-shared header mutation: {:#?}",
        ready_stale_shared.diagnostics
    );
}
