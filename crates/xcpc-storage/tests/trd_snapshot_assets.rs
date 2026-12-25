use std::collections::BTreeMap;
use std::fs;

use xcpc_domain::{SnippetMeta, TrdChapter, TrdMetaPatch, TrdSnippetDiffKind};
use xcpc_storage::{Error, Workspace, init_workspace};

fn setup_trd_workspace() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    ws.create_snippet(
        "dsu",
        &SnippetMeta {
            title: "Disjoint Set Union".into(),
            tags: vec!["ds".into()],
            ..Default::default()
        },
        Some("struct DSU {};\n"),
        Some("See helper diagram.\n"),
    )
    .unwrap();
    ws.write("snippets/dsu/helper.typ", b"#let badge = \"v1\"\n")
        .unwrap();
    ws.write(
        "snippets/dsu/assets/fig.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"></svg>\n",
    )
    .unwrap();

    ws.compose_trd(
        "regional",
        &[TrdChapter {
            title: "Data Structures".into(),
            items: vec!["dsu".into()],
        }],
        Some(&TrdMetaPatch {
            name: Some("Regional TRD".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    (dir, ws)
}

#[test]
fn freeze_trd_archives_typ_helpers_and_assets_and_diff_detects_changes() {
    let (_dir, ws) = setup_trd_workspace();

    let res = ws
        .freeze_trd("regional", false, &BTreeMap::new(), None, None)
        .unwrap();
    assert_eq!(res.snippet_count, 1);

    // Archived snapshot contains snippet-root `.typ` helper and `assets/` file.
    assert_eq!(
        ws.read_text("trds/regional/snapshot/snippets/dsu/helper.typ")
            .unwrap(),
        "#let badge = \"v1\"\n"
    );
    assert!(
        ws.resolve("trds/regional/snapshot/snippets/dsu/assets/fig.svg")
            .unwrap()
            .is_file()
    );

    // Initially no diff between snapshot and live snippet.
    let diff0 = ws.diff_trd_for_unfreeze("regional").unwrap();
    assert!(!diff0.has_changes);

    // Editing live `helper.typ` is detected by `diff_trd_for_unfreeze`.
    ws.write("snippets/dsu/helper.typ", b"#let badge = \"v2\"\n")
        .unwrap();
    let diff1 = ws.diff_trd_for_unfreeze("regional").unwrap();
    assert!(diff1.has_changes);
    assert_eq!(diff1.diffs.len(), 1);
    assert_eq!(diff1.diffs[0].slug, "dsu");
    assert_eq!(diff1.diffs[0].kinds, vec![TrdSnippetDiffKind::NotesChanged]);
    assert_eq!(diff1.diffs[0].changed_files, vec!["helper.typ".to_owned()]);

    // Restore `helper.typ` and edit `assets/fig.svg` -> detected as changed asset.
    ws.write("snippets/dsu/helper.typ", b"#let badge = \"v1\"\n")
        .unwrap();
    ws.write(
        "snippets/dsu/assets/fig.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"></svg>\n",
    )
    .unwrap();
    let diff2 = ws.diff_trd_for_unfreeze("regional").unwrap();
    assert!(diff2.has_changes);
    assert_eq!(diff2.diffs.len(), 1);
    assert_eq!(diff2.diffs[0].kinds, vec![TrdSnippetDiffKind::NotesChanged]);
    assert_eq!(
        diff2.diffs[0].changed_files,
        vec!["assets/fig.svg".to_owned()]
    );
}

#[cfg(unix)]
#[test]
fn freeze_trd_rejects_symlinks_in_snippet_typ_and_assets() {
    let (_dir, ws) = setup_trd_workspace();
    let outside = tempfile::NamedTempFile::new().unwrap();
    fs::write(outside.path(), "#let leaked = 1\n").unwrap();

    // Symlink at snippet root `*.typ` must be rejected with PathEscape.
    std::os::unix::fs::symlink(outside.path(), ws.root().join("snippets/dsu/evil.typ")).unwrap();
    let err = ws
        .freeze_trd("regional", false, &BTreeMap::new(), None, None)
        .unwrap_err();
    assert!(
        matches!(err, Error::PathEscape(_)),
        "expected PathEscape for symlinked .typ, got {err:?}"
    );
    fs::remove_file(ws.root().join("snippets/dsu/evil.typ")).unwrap();

    // Symlink inside `assets/` must also be rejected with PathEscape.
    std::os::unix::fs::symlink(
        outside.path(),
        ws.root().join("snippets/dsu/assets/evil.svg"),
    )
    .unwrap();
    let err2 = ws
        .freeze_trd("regional", false, &BTreeMap::new(), None, None)
        .unwrap_err();
    assert!(
        matches!(err2, Error::PathEscape(_)),
        "expected PathEscape for symlinked asset, got {err2:?}"
    );
}
