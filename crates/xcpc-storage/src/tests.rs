use super::*;

fn workspace() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join(WORKSPACE_FILE), "").unwrap();
    let p = root.join("problems/two-sum");
    fs::create_dir_all(p.join("samples")).unwrap();
    fs::write(
        p.join("problem.toml"),
        "title = \"Two Sum\"\n[limits]\ntime = \"1s\"\n[[source]]\nplatform = \"codeforces\"\nid = \"1999A\"\n",
    )
    .unwrap();
    fs::write(p.join("statement.md"), "给定 $n$。\n").unwrap();
    fs::write(p.join("statement.en.md"), "Given $n$.\n").unwrap();
    fs::write(p.join("samples/02.in"), "2\n").unwrap();
    fs::write(p.join("samples/02.out"), "4\n").unwrap();
    fs::write(p.join("samples/01.in"), "1\n").unwrap();
    fs::write(p.join("samples/01.ans"), "2\n").unwrap();
    let c = root.join("contests/live");
    fs::create_dir_all(&c).unwrap();
    fs::write(
        c.join("contest.toml"),
        "name = \"Live\"\n[[problem]]\nid = \"two-sum\"\nlabel = \"A\"\ntitle = \"Renamed\"\n",
    )
    .unwrap();
    let ws = Workspace::open(root, false).unwrap();
    (dir, ws)
}

fn freeze(ws: &Workspace) {
    let c = ws.root().join("contests/old");
    fs::create_dir_all(c.join("snapshot/A")).unwrap();
    fs::write(
        c.join("contest.toml"),
        "name = \"Old\"\nfrozen = true\n[[problem]]\nid = \"two-sum\"\nlabel = \"A\"\n",
    )
    .unwrap();
    fs::write(
        c.join("snapshot/A/problem.toml"),
        "title = \"Frozen Sum\"\n",
    )
    .unwrap();
    fs::write(c.join("snapshot/A/statement.md"), "旧题面\n").unwrap();
}

#[test]
fn loads_a_problem() {
    let (_dir, ws) = workspace();
    assert_eq!(ws.list_problems().unwrap(), ["two-sum"]);
    let p = ws.load_problem("two-sum").unwrap();
    assert_eq!(p.meta.sources[0].id, "1999A");
    assert_eq!(p.statements.len(), 2);
    assert_eq!(
        p.statement(Language::English).unwrap().file.text,
        "Given $n$.\n"
    );
    assert_eq!(
        p.statement(Language::Chinese).unwrap().file.path,
        "problems/two-sum/statement.md"
    );
    let names: Vec<_> = p
        .samples
        .iter()
        .map(|s| (s.name.as_str(), s.output.as_str()))
        .collect();
    assert_eq!(names, [("01", "2\n"), ("02", "4\n")]);
    assert!(matches!(ws.load_problem("nope"), Err(Error::NotFound(_))));
    assert!(matches!(ws.load_problem("../x"), Err(Error::InvalidId(_))));
}

#[test]
fn contest_items_are_live_references() {
    let (_dir, ws) = workspace();
    let contest = ws.load_contest("live").unwrap();
    let problems = ws.contest_problems(&contest).unwrap();
    assert_eq!(problems[0].1.dir, "problems/two-sum");
    assert_eq!(problems[0].0.apply(&problems[0].1.meta).title, "Renamed");
}

#[test]
fn frozen_contests_render_from_their_snapshot_and_refuse_writes() {
    let (_dir, ws) = workspace();
    freeze(&ws);
    let contest = ws.load_contest("old").unwrap();
    let problems = ws.contest_problems(&contest).unwrap();
    assert_eq!(problems[0].1.meta.title, "Frozen Sum");
    assert_eq!(problems[0].1.dir, "contests/old/snapshot/A");
    for rel in [
        "contests/old/contest.toml",
        "contests/old/snapshot/A/statement.md",
        "contests/old/new.txt",
    ] {
        let err = ws.write(rel, b"x").unwrap_err();
        assert_eq!(err.code(), "contest_frozen", "{rel}");
    }
    let mut meta = contest.meta.clone();
    meta.frozen = false;
    assert!(matches!(
        ws.save_contest_meta("old", &meta),
        Err(Error::Frozen(_))
    ));
    // The problem library stays writable.
    ws.write("problems/two-sum/statement.md", "新题面\n".as_bytes())
        .unwrap();
    ws.write("contests/live/contest.toml", b"name = \"Live\"\n")
        .unwrap();
}

#[test]
fn paths_stay_inside() {
    let (_dir, ws) = workspace();
    for rel in ["../x", "/etc/passwd", "problems/../../x"] {
        assert_eq!(ws.resolve(rel).unwrap_err().code(), "path_escape", "{rel}");
    }
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), _dir.path().join("link")).unwrap();
        assert_eq!(
            ws.write("link/x.txt", b"x").unwrap_err().code(),
            "path_escape"
        );
        assert!(!outside.path().join("x.txt").exists());
    }
    assert!(ws.resolve("problems/new/deep/file").is_ok());
    ws.write("problems/demo/validator.cpp", b"int main(){}\n")
        .unwrap();
    let resolved = ws.resolve("problems/demo/validator.cpp").unwrap();
    let canon = crate::canonicalize_clean(&resolved).unwrap();
    assert!(canon.starts_with(ws.root()));
    assert!(!canon.to_string_lossy().starts_with(r"\\?\"));
}

#[test]
fn writes_are_atomic_and_leave_no_temporary_files() {
    let (_dir, ws) = workspace();
    ws.write("build/out/a.pdf", b"one").unwrap();
    ws.write("build/out/a.pdf", b"two").unwrap();
    let dir = ws.resolve("build/out").unwrap();
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.pdf"]);
    assert_eq!(fs::read(dir.join("a.pdf")).unwrap(), b"two");
}

#[test]
fn write_atomic_fails_when_parent_directory_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let missing_dir = tmp.path().join("does/not/exist");
    let target = missing_dir.join("file.txt");

    let err = write_atomic(&target, b"hello").unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert!(!missing_dir.exists());
    assert!(!target.exists());
}

#[test]
fn write_atomic_ensuring_parent_creates_missing_parents_and_writes_atomically() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join("nested/deep/dir");
    let target = parent.join("data.json");

    assert!(!parent.exists());
    write_atomic_ensuring_parent(&target, b"first").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"first");

    write_atomic_ensuring_parent(&target, b"second").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"second");

    let names: Vec<_> = fs::read_dir(&parent)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["data.json"]);
}

#[test]
fn read_only_refuses_writes() {
    let (dir, _) = workspace();
    let ws = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(ws.write("x.txt", b"x").unwrap_err().code(), "read_only");
    assert!(ws.load_problem("two-sum").is_ok());
}

#[test]
fn discovers_the_root_from_inside() {
    let (dir, _) = workspace();
    let ws = Workspace::discover(dir.path().join("problems/two-sum"), false).unwrap();
    assert_eq!(
        ws.root(),
        strip_verbatim_prefix(&dir.path().canonicalize().unwrap())
    );
}

#[test]
fn strip_verbatim_prefix_handles_windows_drive_unc_and_posix_paths() {
    assert_eq!(
        strip_verbatim_prefix(Path::new(r"\\?\C:\Users\alice\ws\solutions\std.cpp")),
        PathBuf::from(r"C:\Users\alice\ws\solutions\std.cpp")
    );
    assert_eq!(
        strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\ws")),
        PathBuf::from(r"\\server\share\ws")
    );
    assert_eq!(
        strip_verbatim_prefix(Path::new(r"\\?\Volume{1234}\foo")),
        PathBuf::from(r"\\?\Volume{1234}\foo")
    );
    assert_eq!(
        strip_verbatim_prefix(Path::new("/home/alice/ws/solutions/std.cpp")),
        PathBuf::from("/home/alice/ws/solutions/std.cpp")
    );
}

#[test]
fn meta_round_trips_through_disk() {
    let (_dir, ws) = workspace();
    let mut p = ws.load_problem("two-sum").unwrap();
    p.meta.tags.push("math".into());
    ws.save_problem_meta("two-sum", &p.meta).unwrap();
    assert_eq!(ws.load_problem("two-sum").unwrap().meta, p.meta);
}

#[test]
fn bad_toml_names_the_file() {
    let (_dir, ws) = workspace();
    ws.write("problems/two-sum/problem.toml", b"title = 1")
        .unwrap();
    let err = ws.load_problem("two-sum").unwrap_err();
    assert_eq!(err.code(), "invalid_file");
    assert!(
        err.to_string().starts_with("problems/two-sum/problem.toml"),
        "{err}"
    );
}

// ========================================================================================
// Phase 2 tests
// ========================================================================================

use std::collections::BTreeMap;
use std::time::Duration;

use xcpc_domain::{
    ContestMetaPatch, DiffKind, Difficulty, FuzzyMatchKind, LimitsPatch, OverridePatch, Patch,
    ProblemMetaPatch, SearchQuery, Source,
};

#[test]
fn content_hash_and_write_checked_detect_conflicts() {
    let (_dir, ws) = workspace();
    let (text, hash) = ws
        .read_text_with_hash("problems/two-sum/statement.md")
        .unwrap();
    assert_eq!(text, "给定 $n$。\n");
    assert_eq!(hash.len(), 64);
    assert!(
        hash.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(hash, content_hash(text.as_bytes()));

    // Matching hash succeeds and returns the new hash.
    let new_hash = ws
        .write_checked(
            "problems/two-sum/statement.md",
            "更新后的题面。\n".as_bytes(),
            Some(&hash),
        )
        .unwrap();
    assert_ne!(new_hash, hash);
    assert_eq!(new_hash, content_hash("更新后的题面。\n".as_bytes()));

    // Stale hash fails with `conflict` and preserves the newer file on disk.
    let err = ws
        .write_checked(
            "problems/two-sum/statement.md",
            b"stale overwrite",
            Some(&hash),
        )
        .unwrap_err();
    assert_eq!(err.code(), "conflict");
    assert!(matches!(
        err,
        Error::Conflict { ref expected, ref actual, .. }
            if expected == &hash && actual == &new_hash
    ));
    assert_eq!(
        ws.read_text("problems/two-sum/statement.md").unwrap(),
        "更新后的题面。\n"
    );

    // Expecting non-existent file ("") works for new files, conflicts if it already exists.
    let created_hash = ws
        .write_checked("problems/two-sum/editorial.md", b"editorial", Some(""))
        .unwrap();
    assert_eq!(created_hash, content_hash(b"editorial"));
    let err = ws
        .write_checked("problems/two-sum/editorial.md", b"again", Some(""))
        .unwrap_err();
    assert_eq!(err.code(), "conflict");
}

#[test]
fn load_samples_skips_orphans_and_inspect_samples_reports_issues() {
    let (_dir, ws) = workspace();
    // Add an unpaired `.in` and unpaired `.ans` / `.out`.
    ws.write("problems/two-sum/samples/03.in", b"3\n").unwrap();
    ws.write("problems/two-sum/samples/04.ans", b"8\n").unwrap();
    ws.write("problems/two-sum/samples/05.out", b"10\n")
        .unwrap();

    // `load_problem` must NOT fail on orphan `.in`; it gracefully skips 03.
    let p = ws.load_problem("two-sum").unwrap();
    let names: Vec<&str> = p.samples.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["01", "02"]);

    let inv = ws.inspect_samples("problems/two-sum/samples").unwrap();
    assert_eq!(inv.pairs, vec!["01", "02"]);
    assert_eq!(inv.orphan_inputs, vec!["03.in"]);
    assert_eq!(inv.orphan_outputs, vec!["04.ans", "05.out"]);
    assert!(!inv.non_contiguous);

    // Create a gap: pair `01` and `03` (missing `02`).
    ws.write("problems/two-sum/samples/03.ans", b"6\n").unwrap();
    fs::remove_file(ws.root().join("problems/two-sum/samples/02.in")).unwrap();
    let inv2 = ws.inspect_samples("problems/two-sum/samples").unwrap();
    assert_eq!(inv2.pairs, vec!["01", "03"]);
    assert!(inv2.non_contiguous);
    assert!(inv2.orphan_outputs.contains(&"02.out".to_owned()));
}

#[test]
fn save_samples_cleans_bom_cr_reorders_safely_and_prunes_surplus() {
    let (_dir, ws) = workspace();
    ws.write("problems/two-sum/samples/03.in", b"old3\n")
        .unwrap();
    ws.write("problems/two-sum/samples/03.ans", b"old3ans\n")
        .unwrap();

    // Swap 01 and 02, include UTF-8 BOM + CRLF, drop 03.
    ws.save_samples(
        "two-sum",
        &[
            ("\u{FEFF}2\r\n".to_owned(), "\u{FEFF}4\r\n".to_owned()),
            ("1\r\n10\r".to_owned(), "2\r\n".to_owned()),
        ],
    )
    .unwrap();

    let p = ws.load_problem("two-sum").unwrap();
    assert_eq!(p.samples.len(), 2);
    assert_eq!(p.samples[0].name, "01");
    assert_eq!(p.samples[0].input, "2\n");
    assert_eq!(p.samples[0].output, "4\n");
    assert_eq!(p.samples[1].name, "02");
    assert_eq!(p.samples[1].input, "1\n10");
    assert_eq!(p.samples[1].output, "2\n");

    // Old 02.out, 03.in, 03.ans must all be removed.
    let inv = ws.inspect_samples("problems/two-sum/samples").unwrap();
    assert_eq!(inv.pairs, vec!["01", "02"]);
    assert!(inv.orphan_inputs.is_empty());
    assert!(inv.orphan_outputs.is_empty());
    assert!(!inv.non_contiguous);
    assert!(!ws.root().join("problems/two-sum/samples/02.out").exists());
    assert!(!ws.root().join("problems/two-sum/samples/03.in").exists());

    // Saving empty samples clears all sample files.
    ws.save_samples("two-sum", &[]).unwrap();
    let inv_empty = ws.inspect_samples("problems/two-sum/samples").unwrap();
    assert!(inv_empty.pairs.is_empty());
    assert!(inv_empty.orphan_inputs.is_empty());
    assert!(inv_empty.orphan_outputs.is_empty());
}

#[test]
fn init_workspace_creates_structure_and_never_overwrites_agents_md() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("fresh-ws");

    let ws = init_workspace(&target).unwrap();
    assert!(ws.root().join("workspace.toml").is_file());
    assert!(ws.root().join("problems").is_dir());
    assert!(ws.root().join("contests").is_dir());
    let gi = fs::read_to_string(ws.root().join(".gitignore")).unwrap();
    assert!(gi.contains("build/"));
    assert!(gi.contains(".xcpc/cache/"));
    assert!(gi.contains(".xcpc/snippet-verify/"));
    assert!(!gitignore_ignores_whole_xcpc(ws.root()));
    assert!(!ws.root().join(".xcpc/profile.toml").exists());
    let agents = fs::read_to_string(ws.root().join("AGENTS.md")).unwrap();
    assert!(agents.contains("XCPC Workstation"));

    // User customizes AGENTS.md, workspace.toml, and .gitignore.
    fs::write(ws.root().join("AGENTS.md"), "# My Custom Agent Guide\n").unwrap();
    fs::write(ws.root().join("workspace.toml"), "# user config\n").unwrap();
    fs::write(ws.root().join(".gitignore"), "*.log\nbuild/\n").unwrap();

    // Re-running init_workspace must NOT overwrite AGENTS.md, workspace.toml, or existing .gitignore.
    let _ws2 = init_workspace(&target).unwrap();
    assert_eq!(
        fs::read_to_string(target.join("AGENTS.md")).unwrap(),
        "# My Custom Agent Guide\n"
    );
    assert_eq!(
        fs::read_to_string(target.join("workspace.toml")).unwrap(),
        "# user config\n"
    );
    let gi2 = fs::read_to_string(target.join(".gitignore")).unwrap();
    assert_eq!(gi2, "*.log\nbuild/\n");
}

#[test]
fn create_and_update_problem_meta_preserve_comments_order_and_unknown_fields() {
    let (_dir, ws) = workspace();

    let created = ws.create_problem("new-prob", "线段树").unwrap();
    assert_eq!(created.id, "new-prob");
    assert_eq!(created.meta.title, "线段树");
    assert_eq!(created.meta.limits.time.as_deref(), Some("1s"));
    assert!(ws.root().join("problems/new-prob/samples").is_dir());
    assert_eq!(created.statements.len(), 1);
    assert!(created.statements[0].file.text.contains("## 输入格式"));

    // Creating the same ID again fails with `conflict`.
    assert_eq!(
        ws.create_problem("new-prob", "Dup").unwrap_err().code(),
        "conflict"
    );

    // Hand-craft a problem.toml with comments, key order, and Phase 3 unknown fields.
    let rich = r#"# Problem header comment
title = "Original Title" # inline title comment
difficulty = 3
custom_user_key = "keep-me"

[limits]
time = "1s" # inline time comment
memory = "256MB"
extra_limit_key = 99

[[test]]
gen = "random"
args = ["--n", "100000"]

[solutions.std]
main = true
"#;
    ws.write("problems/new-prob/problem.toml", rich.as_bytes())
        .unwrap();

    let updated = ws
        .update_problem_meta(
            "new-prob",
            &ProblemMetaPatch {
                title: Some("Updated Title".into()),
                difficulty: Patch::Set(Difficulty::Hard),
                tags: Some(vec!["dp".into(), "trees".into()]),
                author: Patch::Set("Alice".into()),
                limits: LimitsPatch {
                    time: Patch::Set("2s".into()),
                    ..Default::default()
                },
                sources: None,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated.title, "Updated Title");
    assert_eq!(updated.difficulty, Some(Difficulty::Hard));
    assert_eq!(updated.tags, vec!["dp", "trees"]);
    assert_eq!(updated.author.as_deref(), Some("Alice"));
    assert_eq!(updated.limits.time.as_deref(), Some("2s"));
    assert_eq!(updated.limits.memory.as_deref(), Some("256MB"));

    let raw = ws.read_text("problems/new-prob/problem.toml").unwrap();
    assert!(raw.contains("# Problem header comment"), "{raw}");
    assert!(raw.contains("# inline title comment"), "{raw}");
    assert!(raw.contains("# inline time comment"), "{raw}");
    assert!(raw.contains("custom_user_key = \"keep-me\""), "{raw}");
    assert!(raw.contains("extra_limit_key = 99"), "{raw}");
    assert!(raw.contains("[[test]]"), "{raw}");
    assert!(raw.contains("gen = \"random\""), "{raw}");
    assert!(raw.contains("[solutions.std]"), "{raw}");
    assert!(raw.contains("difficulty = 4"), "{raw}");
    // Key order preserved: title before difficulty before custom_user_key.
    assert!(raw.find("title =").unwrap() < raw.find("difficulty =").unwrap());
    assert!(raw.find("difficulty =").unwrap() < raw.find("custom_user_key =").unwrap());
}

#[test]
fn write_problem_files_enforces_whitelist_toml_validation_and_hashes() {
    let (_dir, ws) = workspace();

    // Disallowed paths are rejected before any file is written.
    for bad in [
        "evil.sh",
        "assets/pic.png",
        "../two-sum/statement.md",
        "samples/../statement.md",
        "samples/nested/01.in",
        "samples/.hidden",
        "/etc/passwd",
        "statement.fr.md",
    ] {
        let mut files = BTreeMap::new();
        files.insert("statement.md".into(), "should not write".into());
        files.insert(bad.into(), "bad".into());
        let err = ws.write_problem_files("two-sum", &files, None).unwrap_err();
        assert_eq!(err.code(), "disallowed_path", "bad path: {bad}");
    }
    assert_eq!(
        ws.read_text("problems/two-sum/statement.md").unwrap(),
        "给定 $n$。\n"
    );

    // Invalid problem.toml is rejected before writing sibling files.
    let mut bad_toml = BTreeMap::new();
    bad_toml.insert("problem.toml".into(), "title = [broken".into());
    bad_toml.insert("statement.md".into(), "should not land".into());
    let err = ws
        .write_problem_files("two-sum", &bad_toml, None)
        .unwrap_err();
    assert_eq!(err.code(), "invalid_file");
    assert_eq!(
        ws.read_text("problems/two-sum/statement.md").unwrap(),
        "给定 $n$。\n"
    );

    // Creating a new problem without problem.toml fails.
    let mut no_meta = BTreeMap::new();
    no_meta.insert("statement.md".into(), "hello".into());
    assert_eq!(
        ws.write_problem_files("brand-new", &no_meta, None)
            .unwrap_err()
            .code(),
        "invalid_file"
    );

    // Creating a new problem with whitelisted package files succeeds and returns hashes.
    let mut create = BTreeMap::new();
    create.insert("problem.toml".into(), "title = \"Brand New\"\n".into());
    create.insert("statement.md".into(), "Solve it.\n".into());
    create.insert("editorial.md".into(), "Easy.\n".into());
    create.insert("samples/01.in".into(), "1\n".into());
    create.insert("samples/01.ans".into(), "1\n".into());
    create.insert("solutions/std.cpp".into(), "int main(){}\n".into());
    create.insert("generators/gen.cpp".into(), "int main(){}\n".into());
    create.insert("tests/hand.in".into(), "42\n".into());
    create.insert("checker.cpp".into(), "int main(){}\n".into());
    create.insert("validator.cpp".into(), "int main(){}\n".into());
    create.insert("interactor.cpp".into(), "int main(){}\n".into());
    let hashes = ws.write_problem_files("brand-new", &create, None).unwrap();
    assert_eq!(hashes.len(), create.len());
    assert_eq!(hashes["statement.md"], content_hash(b"Solve it.\n"));

    // Solutions listing and sandboxed read.
    assert_eq!(ws.list_solutions("brand-new").unwrap(), vec!["std.cpp"]);
    assert_eq!(
        ws.read_solution("brand-new", "std.cpp").unwrap(),
        "int main(){}\n"
    );
    assert_eq!(
        ws.read_solution("brand-new", "../problem.toml")
            .unwrap_err()
            .code(),
        "path_escape"
    );

    // Conflict detection via expected_hash.
    let mut update = BTreeMap::new();
    update.insert("statement.md".into(), "Updated.\n".into());
    assert_eq!(
        ws.write_problem_files("brand-new", &update, Some("deadbeef"))
            .unwrap_err()
            .code(),
        "conflict"
    );
    let hashes2 = ws
        .write_problem_files("brand-new", &update, Some(&hashes["statement.md"]))
        .unwrap();
    assert_eq!(hashes2["statement.md"], content_hash(b"Updated.\n"));
}

#[test]
fn compose_reorder_add_remove_and_too_many_problems() {
    let (_dir, ws) = workspace();
    ws.create_problem("p-a", "Alpha").unwrap();
    ws.create_problem("p-b", "Beta").unwrap();
    ws.create_problem("p-c", "Gamma").unwrap();

    // Create a contest via compose_contest with metadata patch.
    let c = ws
        .compose_contest(
            "round-1",
            &["p-a".into(), "p-b".into()],
            Some(&ContestMetaPatch {
                name: Some("Round 1".into()),
                location: Patch::Set("Shanghai".into()),
                ..Default::default()
            }),
        )
        .unwrap();
    assert_eq!(c.meta.name, "Round 1");
    assert_eq!(c.meta.location.as_deref(), Some("Shanghai"));
    assert_eq!(
        c.meta
            .problems
            .iter()
            .map(|p| (p.label.as_str(), p.id.as_str()))
            .collect::<Vec<_>>(),
        vec![("A", "p-a"), ("B", "p-b")]
    );

    // Add comment, unknown keys/tables, and overrides to contest.toml to verify preservation.
    let custom_toml = r#"# Contest header comment
name = "Round 1" # inline name
location = "Shanghai"
custom_contest_key = "keep"

[before_extra]
flag = 1

[[problem]]
# Comment on Alpha
id = "p-a"
label = "A"
title = "Alpha Override"
custom_item_key = "keep-alpha"
[problem.limits]
time = "3s"

[[problem]]
id = "p-b"
label = "B"
show-metadata = false

[after_extra]
flag = 2
"#;
    ws.write("contests/round-1/contest.toml", custom_toml.as_bytes())
        .unwrap();

    // Add p-c -> becomes C.
    let c = ws.add_problem_to_contest("round-1", "p-c").unwrap();
    assert_eq!(c.meta.problems.len(), 3);
    assert_eq!(c.meta.problems[2].label, "C");
    assert_eq!(c.meta.problems[2].id, "p-c");

    // Reorder: [p-c, p-a, p-b] -> labels become A=p-c, B=p-a (with overrides!), C=p-b.
    let c = ws
        .reorder_contest_problems("round-1", &["p-c".into(), "p-a".into(), "p-b".into()])
        .unwrap();
    assert_eq!(
        c.meta
            .problems
            .iter()
            .map(|p| (p.label.as_str(), p.id.as_str()))
            .collect::<Vec<_>>(),
        vec![("A", "p-c"), ("B", "p-a"), ("C", "p-b")]
    );
    assert_eq!(c.meta.problems[1].title.as_deref(), Some("Alpha Override"));
    assert_eq!(
        c.meta.problems[1].limits.as_ref().unwrap().time.as_deref(),
        Some("3s")
    );
    assert_eq!(c.meta.problems[2].show_metadata, Some(false));

    let raw = ws.read_text("contests/round-1/contest.toml").unwrap();
    assert!(raw.contains("# Contest header comment"), "{raw}");
    assert!(raw.contains("# inline name"), "{raw}");
    assert!(raw.contains("custom_contest_key = \"keep\""), "{raw}");
    assert!(raw.contains("custom_item_key = \"keep-alpha\""), "{raw}");
    assert!(raw.contains("[before_extra]"), "{raw}");
    assert!(raw.contains("[after_extra]"), "{raw}");
    assert!(raw.find("[before_extra]").unwrap() < raw.find("[[problem]]").unwrap());
    assert!(raw.rfind("[[problem]]").unwrap() < raw.find("[after_extra]").unwrap());

    // Remove p-b -> drops its override, re-labels A=p-c, B=p-a.
    let c = ws.remove_problem_from_contest("round-1", "p-b").unwrap();
    assert_eq!(
        c.meta
            .problems
            .iter()
            .map(|p| (p.label.as_str(), p.id.as_str()))
            .collect::<Vec<_>>(),
        vec![("A", "p-c"), ("B", "p-a")]
    );
    assert_eq!(c.meta.problems[1].title.as_deref(), Some("Alpha Override"));

    // Duplicate IDs rejected.
    let err = ws
        .compose_contest("round-1", &["p-a".into(), "p-a".into()], None)
        .unwrap_err();
    assert_eq!(err.code(), "invalid_file");

    // Non-existent problem rejected.
    let err = ws
        .compose_contest("round-1", &["ghost".into()], None)
        .unwrap_err();
    assert_eq!(err.code(), "not_found");

    // > 26 problems rejected with `too_many_problems`.
    let mut many = Vec::new();
    for i in 0..27 {
        let pid = format!("prob-{i:02}");
        ws.create_problem(&pid, &format!("P{i}")).unwrap();
        many.push(pid);
    }
    let err = ws.compose_contest("huge", &many, None).unwrap_err();
    assert_eq!(err.code(), "too_many_problems");
    assert!(matches!(err, Error::TooManyProblems(27)));
    // Exactly 26 problems succeeds with labels A..Z.
    let c26 = ws.compose_contest("exact-26", &many[..26], None).unwrap();
    assert_eq!(c26.meta.problems[0].label, "A");
    assert_eq!(c26.meta.problems[25].label, "Z");
}

#[test]
fn set_override_applies_and_auto_cleans_matching_defaults() {
    let (_dir, ws) = workspace();
    ws.compose_contest("c1", &["two-sum".into()], None).unwrap();

    // Set title, limits.time, limits.input, show-metadata overrides.
    let c = ws
        .set_override(
            "c1",
            "A",
            &OverridePatch {
                title: Patch::Set("Two Sum (Hard)".into()),
                limits: LimitsPatch {
                    time: Patch::Set("3s".into()),
                    input: Patch::Set("sum.in".into()),
                    ..Default::default()
                },
                show_metadata: Patch::Set(false),
                ..Default::default()
            },
        )
        .unwrap();
    let item = &c.meta.problems[0];
    assert_eq!(item.title.as_deref(), Some("Two Sum (Hard)"));
    assert_eq!(item.show_metadata, Some(false));
    assert_eq!(item.limits.as_ref().unwrap().time.as_deref(), Some("3s"));
    assert_eq!(
        item.limits.as_ref().unwrap().input.as_deref(),
        Some("sum.in")
    );

    // Reverting to library original values and contest default show-metadata auto-deletes keys
    // and deletes the now-empty `[problem.limits]` table!
    let c = ws
        .set_override(
            "c1",
            "A",
            &OverridePatch {
                title: Patch::Set("Two Sum".into()),
                limits: LimitsPatch {
                    time: Patch::Set("1s".into()),
                    input: Patch::Set(String::new()),
                    ..Default::default()
                },
                show_metadata: Patch::Set(true),
                ..Default::default()
            },
        )
        .unwrap();
    let item = &c.meta.problems[0];
    assert_eq!(item.title, None);
    assert_eq!(item.show_metadata, None);
    assert_eq!(item.limits, None);

    let raw = ws.read_text("contests/c1/contest.toml").unwrap();
    assert!(!raw.contains("title"), "{raw}");
    assert!(!raw.contains("show-metadata"), "{raw}");
    assert!(!raw.contains("limits"), "{raw}");
}

#[test]
fn delete_problem_checks_unfrozen_references_only() {
    let (_dir, ws) = workspace();
    freeze(&ws); // `old` is frozen and references `two-sum`; `live` is unfrozen and references `two-sum`.

    let err = ws.delete_problem("two-sum").unwrap_err();
    assert_eq!(err.code(), "problem_referenced");
    assert!(matches!(
        err,
        Error::Referenced { ref id, ref contests }
            if id == "two-sum" && contests == &vec!["live".to_owned()]
    ));

    // Once removed from `live`, only frozen `old` references it -> deletion allowed!
    ws.remove_problem_from_contest("live", "two-sum").unwrap();
    ws.delete_problem("two-sum").unwrap();
    assert!(ws.list_problems().unwrap().is_empty());

    // Frozen contest still loads from its snapshot cleanly.
    let old = ws.load_contest("old").unwrap();
    let probs = ws.contest_problems(&old).unwrap();
    assert_eq!(probs[0].1.meta.title, "Frozen Sum");
}

#[test]
fn freeze_commit_excludes_package_files_and_unfreeze_diff_is_byte_accurate() {
    let (_dir, ws) = workspace();

    // Populate editorial, binary asset, AND problem-package files that must NOT enter snapshot.
    ws.write("problems/two-sum/editorial.md", b"Sort or hash.\n")
        .unwrap();
    ws.write("problems/two-sum/assets/fig.png", b"\x89PNG\r\n\x1a\nfake")
        .unwrap();
    ws.write("problems/two-sum/solutions/std.cpp", b"int main(){}\n")
        .unwrap();
    ws.write("problems/two-sum/generators/gen.cpp", b"int main(){}\n")
        .unwrap();
    ws.write("problems/two-sum/tests/01.in", b"secret\n")
        .unwrap();
    ws.write("problems/two-sum/checker.cpp", b"int main(){}\n")
        .unwrap();
    ws.write("problems/two-sum/validator.cpp", b"int main(){}\n")
        .unwrap();
    ws.write("problems/two-sum/interactor.cpp", b"int main(){}\n")
        .unwrap();

    // Add comment & override in `live` contest.
    let contest_toml = r#"# Live contest comment
name = "Live"
custom_flag = true

[[problem]]
id = "two-sum"
label = "A"
title = "Renamed"
[problem.limits]
time = "2s"
"#;
    ws.write("contests/live/contest.toml", contest_toml.as_bytes())
        .unwrap();

    // Cannot unfreeze or diff an unfrozen contest.
    assert_eq!(ws.unfreeze_diff("live").unwrap_err().code(), "not_frozen");
    assert_eq!(
        ws.unfreeze_contest("live").unwrap_err().code(),
        "not_frozen"
    );

    // Freeze commit.
    let frozen = ws
        .freeze_commit("live", b"%PDF-statements", Some(b"%PDF-editorial"))
        .unwrap();
    assert!(frozen.meta.frozen);

    // Double freeze fails with `already_frozen`.
    assert_eq!(
        ws.freeze_commit("live", b"%PDF", None).unwrap_err().code(),
        "already_frozen"
    );

    // Snapshot has PDFs, merged problem.toml, statements, editorial, samples, assets...
    let snap = ws.root().join("contests/live/snapshot");
    assert_eq!(fs::read(snap.join("live.pdf")).unwrap(), b"%PDF-statements");
    assert_eq!(
        fs::read(snap.join("live-editorial.pdf")).unwrap(),
        b"%PDF-editorial"
    );
    let snap_a = snap.join("A");
    assert!(snap_a.join("problem.toml").is_file());
    assert!(snap_a.join("statement.md").is_file());
    assert!(snap_a.join("statement.en.md").is_file());
    assert!(snap_a.join("editorial.md").is_file());
    assert!(snap_a.join("samples/01.in").is_file());
    assert!(snap_a.join("assets/fig.png").is_file());

    // ...and INCLUDES all problem-package source files for self-contained frozen builds/exports!
    for included in [
        "solutions",
        "generators",
        "tests",
        "checker.cpp",
        "validator.cpp",
        "interactor.cpp",
    ] {
        assert!(
            snap_a.join(included).exists(),
            "must copy {included} into self-contained snapshot"
        );
    }

    // Snapshot problem.toml has merged overrides (`Renamed`, `2s`).
    let probs = ws.contest_problems(&frozen).unwrap();
    assert_eq!(probs[0].1.meta.title, "Renamed");
    assert_eq!(probs[0].1.meta.limits.time.as_deref(), Some("2s"));

    // Frozen contest refuses all normal mutations.
    assert_eq!(
        ws.update_contest_meta(
            "live",
            &ContestMetaPatch {
                name: Some("Hacked".into()),
                ..Default::default()
            }
        )
        .unwrap_err()
        .code(),
        "contest_frozen"
    );
    assert_eq!(
        ws.set_override("live", "A", &OverridePatch::default())
            .unwrap_err()
            .code(),
        "contest_frozen"
    );

    // Immediately after freeze (even with overrides!), unfreeze_diff reports NO differences.
    assert!(ws.unfreeze_diff("live").unwrap().is_empty());

    // Modifying package files (`solutions/`) triggers `DiffKind::PackageChanged`.
    ws.write("problems/two-sum/solutions/brute.cpp", b"int main(){}\n")
        .unwrap();
    let pkg_diffs = ws.unfreeze_diff("live").unwrap();
    assert_eq!(pkg_diffs.len(), 1);
    assert_eq!(pkg_diffs[0].kinds, vec![DiffKind::PackageChanged]);
    assert!(
        pkg_diffs[0]
            .changed_files
            .contains(&"solutions/brute.cpp".to_owned())
    );

    // Modify statement, sample, editorial, binary asset, and non-overridden meta field.
    ws.write("problems/two-sum/statement.md", "改动题面\n".as_bytes())
        .unwrap();
    ws.write("problems/two-sum/samples/01.ans", b"999\n")
        .unwrap();
    ws.write("problems/two-sum/editorial.md", b"New editorial.\n")
        .unwrap();
    ws.write("problems/two-sum/assets/fig.png", b"\x89PNG-changed")
        .unwrap();
    ws.update_problem_meta(
        "two-sum",
        &ProblemMetaPatch {
            difficulty: Patch::Set(Difficulty::Easy),
            ..Default::default()
        },
    )
    .unwrap();

    let diffs = ws.unfreeze_diff("live").unwrap();
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].label, "A");
    assert_eq!(diffs[0].problem_id, "two-sum");
    assert_eq!(
        diffs[0].kinds,
        vec![
            DiffKind::StatementChanged,
            DiffKind::SamplesChanged,
            DiffKind::EditorialChanged,
            DiffKind::AssetsChanged,
            DiffKind::PackageChanged,
            DiffKind::MetaChanged,
        ]
    );
    assert!(diffs[0].changed_files.contains(&"statement.md".to_owned()));
    assert!(
        diffs[0]
            .changed_files
            .contains(&"samples/01.ans".to_owned())
    );
    assert!(diffs[0].changed_files.contains(&"editorial.md".to_owned()));
    assert!(
        diffs[0]
            .changed_files
            .contains(&"assets/fig.png".to_owned())
    );
    assert!(diffs[0].changed_files.contains(&"problem.toml".to_owned()));

    // Deleting the library problem (allowed because only frozen contest references it) -> ProblemDeleted.
    ws.delete_problem("two-sum").unwrap();
    let del_diffs = ws.unfreeze_diff("live").unwrap();
    assert_eq!(del_diffs.len(), 1);
    assert_eq!(del_diffs[0].kinds, vec![DiffKind::ProblemDeleted]);

    // Read-only workspace refuses unfreeze.
    let ro = Workspace::open(ws.root(), true).unwrap();
    assert_eq!(ro.unfreeze_contest("live").unwrap_err().code(), "read_only");

    // Unfreezing sets frozen = false (preserving comments/unknown keys) and deletes snapshot/.
    let unfrozen = ws.unfreeze_contest("live").unwrap();
    assert!(!unfrozen.meta.frozen);
    assert!(!snap.exists());
    let raw = ws.read_text("contests/live/contest.toml").unwrap();
    assert!(raw.contains("# Live contest comment"), "{raw}");
    assert!(raw.contains("custom_flag = true"), "{raw}");
}

#[test]
fn workspace_index_search_stats_refresh_and_fuzzy_frecency() {
    let (_dir, ws) = workspace();
    ws.update_problem_meta(
        "two-sum",
        &ProblemMetaPatch {
            difficulty: Patch::Set(Difficulty::VeryEasy),
            tags: Some(vec!["greedy".into(), "math".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    ws.write("problems/two-sum/editorial.md", b"Use a hash map.\n")
        .unwrap();
    ws.write("problems/two-sum/solutions/std.cpp", b"int main(){}\n")
        .unwrap();

    ws.create_problem("seg-tree", "线段树合并").unwrap();
    ws.update_problem_meta(
        "seg-tree",
        &ProblemMetaPatch {
            difficulty: Patch::Set(Difficulty::Hard),
            tags: Some(vec!["data structures".into(), "trees".into()]),
            sources: Some(vec![Source {
                platform: "atcoder".into(),
                id: "ABC300G".into(),
                url: None,
                difficulty: None,
            }]),
            ..Default::default()
        },
    )
    .unwrap();
    ws.write(
        "problems/seg-tree/statement.md",
        "维护一棵带权有根树。\n\n## 输入格式\n\n## 输出格式\n".as_bytes(),
    )
    .unwrap();

    ws.create_problem("unrated-dp", "Mystery DP").unwrap();
    ws.update_problem_meta(
        "unrated-dp",
        &ProblemMetaPatch {
            tags: Some(vec!["dp".into(), "math".into()]),
            ..Default::default()
        },
    )
    .unwrap();

    ws.compose_contest(
        "icpc-sh",
        &["two-sum".into(), "seg-tree".into(), "unrated-dp".into()],
        Some(&ContestMetaPatch {
            name: Some("ICPC Shanghai".into()),
            ..Default::default()
        }),
    )
    .unwrap();

    let mut idx = WorkspaceIndex::scan(&ws).unwrap();
    assert_eq!(idx.problems().len(), 3);
    assert!(idx.problem("two-sum").unwrap().has_editorial);
    assert!(idx.problem("two-sum").unwrap().has_solutions);
    assert!(!idx.problem("seg-tree").unwrap().has_editorial);
    assert!(!idx.problem("seg-tree").unwrap().has_solutions);

    // Search by normalized text (matches statement body & editorial).
    let hits = idx.search_problems(&SearchQuery {
        text: Some("hash   MAP".into()),
        ..Default::default()
    });
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "two-sum");

    let zh_hits = idx.search_problems(&SearchQuery {
        text: Some("有根树".into()),
        ..Default::default()
    });
    assert_eq!(zh_hits.len(), 1);
    assert_eq!(zh_hits[0].id, "seg-tree");

    // Structured filters: difficulty range excludes unrated.
    let rated = idx.search_problems(&SearchQuery {
        difficulty_min: Some(Difficulty::Easy),
        difficulty_max: Some(Difficulty::Hard),
        ..Default::default()
    });
    assert_eq!(rated.len(), 1);
    assert_eq!(rated[0].id, "seg-tree");

    // Platform + tag filters (case-insensitive).
    let plat = idx.search_problems(&SearchQuery {
        platform: Some("Codeforces".into()),
        tags: vec!["MATH".into(), "greedy".into()],
        ..Default::default()
    });
    assert_eq!(plat.len(), 1);
    assert_eq!(plat[0].id, "two-sum");

    // Contest stats: difficulty levels + unrated + sorted tag counts.
    let stats = idx.contest_stats_by_id("icpc-sh").unwrap();
    assert_eq!(stats.problem_count, 3);
    assert_eq!(stats.difficulty_distribution.levels, [1, 0, 0, 1, 0]);
    assert_eq!(stats.difficulty_distribution.unrated, 1);
    assert_eq!(stats.tag_counts[0], ("math".to_owned(), 2));

    // Incremental refresh on edit and deletion.
    ws.create_problem("fresh-one", "Fresh Graph").unwrap();
    idx.refresh_path(&ws, "problems/fresh-one/problem.toml")
        .unwrap();
    assert!(idx.problem("fresh-one").is_some());
    ws.delete_problem("fresh-one").unwrap();
    idx.refresh_path(&ws, "problems/fresh-one/problem.toml")
        .unwrap();
    assert!(idx.problem("fresh-one").is_none());

    // Fuzzy search + Frecency boost.
    ws.create_problem("two-sat", "Two Sat").unwrap();
    idx.refresh_problem(&ws, "two-sat").unwrap();
    let t0 = 1_700_000_000;
    let before = idx.fuzzy_search_at("two", 5, t0);
    assert!(before.iter().any(|h| h.id == "two-sat"));
    assert!(before.iter().any(|h| h.id == "two-sum"));
    // Visit `two-sat` multiple times -> ranks first for `"two"` and for empty Cmd+K query.
    idx.record_visit_at(FuzzyMatchKind::Problem, "two-sat", t0);
    idx.record_visit_at(FuzzyMatchKind::Problem, "two-sat", t0 + 10);
    let after = idx.fuzzy_search_at("two", 5, t0 + 20);
    assert_eq!(after[0].id, "two-sat");
    assert_eq!(after[0].kind, FuzzyMatchKind::Problem);

    let empty_q = idx.fuzzy_search_at("", 2, t0 + 20);
    assert_eq!(empty_q[0].id, "two-sat");

    // Contest fuzzy matching works too.
    let contest_hits = idx.fuzzy_search_at("shanghai", 5, t0 + 20);
    assert_eq!(contest_hits[0].kind, FuzzyMatchKind::Contest);
    assert_eq!(contest_hits[0].id, "icpc-sh");
}

#[test]
fn watcher_ignores_internal_paths_and_filters_self_writes() {
    use watcher::{SelfWriteTracker, WorkspaceWatcher, should_ignore};

    // Unit-level ignore checks.
    for ignored in [
        "",
        "build/out.pdf",
        ".xcpc/cache/thumbs/abc.png",
        ".xcpc/thumbs/legacy.png",
        ".git/HEAD",
        ".jj/working_copy/checkout",
        "problems/two-sum/.statement.md.tmp-123-0",
        "problems/two-sum/.tmp-foo",
        "contests/c/.snapshot.tmp-1-0/A/problem.toml",
    ] {
        assert!(should_ignore(ignored), "should ignore {ignored:?}");
    }
    for kept in [
        "workspace.toml",
        "problems/two-sum/statement.md",
        "contests/live/contest.toml",
        "training/vp/vp-20261205-abc.json",
        ".xcpc/profile.toml",
        ".xcpc/info.toml",
        ".xcpc/theme.toml",
    ] {
        assert!(!should_ignore(kept), "should not ignore {kept:?}");
    }

    // Unit-level SelfWriteTracker checks.
    let tracker = SelfWriteTracker::new();
    let h1 = content_hash(b"v1");
    let h2 = content_hash(b"v2");
    tracker.record("problems/a/statement.md", &h1);
    assert!(tracker.is_self_write("problems/a/statement.md", &h1));
    // A different hash means external write and evicts the entry.
    assert!(!tracker.is_self_write("problems/a/statement.md", &h2));
    assert!(!tracker.is_self_write("problems/a/statement.md", &h1));

    // End-to-end notify watcher test with short debounce.
    let (_dir, ws) = workspace();
    let live_tracker = SelfWriteTracker::new();
    let (_watcher, rx) =
        WorkspaceWatcher::start_with(ws.root(), Duration::from_millis(30), live_tracker.clone())
            .unwrap();
    let tracked_ws = ws.with_write_tracker(live_tracker);

    // Drain initial FSEvents creation events on macOS before testing self-write suppression.
    if cfg!(target_os = "macos") {
        while rx.recv_timeout(Duration::from_millis(600)).is_ok() {}
    }

    // 1. Self-write via tracked Workspace must NOT emit any WatchEvent.
    tracked_ws
        .write("problems/two-sum/statement.md", b"self save\n")
        .unwrap();
    // 2. Ignored paths written directly must NOT emit any WatchEvent.
    fs::create_dir_all(ws.root().join("build")).unwrap();
    fs::write(ws.root().join("build/out.pdf"), b"%PDF").unwrap();
    fs::create_dir_all(ws.root().join(".xcpc/cache")).unwrap();
    fs::write(ws.root().join(".xcpc/cache/cache.db"), b"x").unwrap();
    fs::write(
        ws.root().join("problems/two-sum/.statement.md.tmp-99-0"),
        b"tmp",
    )
    .unwrap();

    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "self-writes and ignored paths must not trigger external watch events"
    );

    // 3. External edit bypassing Workspace MUST emit WatchEvent::Changed.
    fs::write(
        ws.root().join("problems/two-sum/statement.md"),
        b"external agent edit\n",
    )
    .unwrap();
    let ev = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("expected WatchEvent for external edit");
    match ev {
        WatchEvent::Changed(paths) => {
            assert!(
                paths.contains(&"problems/two-sum/statement.md".to_owned()),
                "unexpected paths: {paths:?}"
            );
        }
        WatchEvent::Rescan => panic!("unexpected Rescan"),
    }

    // 4. External deletion MUST also emit WatchEvent::Changed.
    fs::remove_file(ws.root().join("problems/two-sum/statement.en.md")).unwrap();
    let ev_del = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("expected WatchEvent for external delete");
    match ev_del {
        WatchEvent::Changed(paths) => {
            assert!(
                paths.contains(&"problems/two-sum/statement.en.md".to_owned()),
                "unexpected paths: {paths:?}"
            );
        }
        WatchEvent::Rescan => panic!("unexpected Rescan"),
    }
}

#[test]
fn error_human_messages_are_actionable_chinese_while_codes_stay_stable() {
    let cases = [
        (Error::NotFound("problems/x".into()), "not_found"),
        (Error::PathEscape("../etc/passwd".into()), "path_escape"),
        (Error::Frozen("spring".into()), "contest_frozen"),
        (Error::ReadOnly, "read_only"),
        (
            Error::Invalid {
                path: "problem.toml".into(),
                message: "bad".into(),
            },
            "invalid_file",
        ),
        (
            Error::Conflict {
                path: "statement.md".into(),
                expected: "a".into(),
                actual: "b".into(),
            },
            "conflict",
        ),
        (Error::TooManyProblems(27), "too_many_problems"),
        (
            Error::Referenced {
                id: "p1".into(),
                contests: vec!["c1".into()],
            },
            "problem_referenced",
        ),
        (Error::AlreadyFrozen("c1".into()), "already_frozen"),
        (Error::NotFrozen("c1".into()), "not_frozen"),
        (Error::DisallowedPath("foo".into()), "disallowed_path"),
    ];
    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
        let msg = err.human_message();
        assert!(msg.contains("请"), "missing next-step guidance in: {msg}");
    }
}

#[test]
fn init_example_workspace_seeds_files_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_example_workspace(dir.path()).unwrap();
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
        ws.workspace_groups(),
        vec!["出版精选", "本地出题包", "省赛候选", "待整理"]
    );
    assert_eq!(
        ws.list_contests().unwrap(),
        vec!["oi-mock", "welcome-round"]
    );

    // User edits must not be overwritten on a second init_example_workspace call.
    let custom = "自定义题面\n";
    ws.write("problems/crc-check/statement.md", custom.as_bytes())
        .unwrap();
    let ws2 = init_example_workspace(dir.path()).unwrap();
    assert_eq!(
        ws2.read_text("problems/crc-check/statement.md").unwrap(),
        custom
    );
}

#[test]
fn asset_name_validation_rejects_windows_illegal_and_reserved_names() {
    assert!(is_safe_asset_name("fig-1_ok.png"));
    assert!(is_safe_asset_name("中文图.svg"));
    assert!(!is_safe_asset_name(""));
    assert!(!is_safe_asset_name(".hidden.png"));
    assert!(!is_safe_asset_name("trailing."));
    assert!(!is_safe_asset_name("trailing "));
    assert!(!is_safe_asset_name("a/b.png"));
    assert!(!is_safe_asset_name("a\\b.png"));
    assert!(!is_safe_asset_name("a:b.png"));
    assert!(!is_safe_asset_name("a*b.png"));
    assert!(!is_safe_asset_name("a?b.png"));
    assert!(!is_safe_asset_name("a\"b.png"));
    assert!(!is_safe_asset_name("a<b.png"));
    assert!(!is_safe_asset_name("a>b.png"));
    assert!(!is_safe_asset_name("a|b.png"));
    assert!(!is_safe_asset_name("CON"));
    assert!(!is_safe_asset_name("con.png"));
    assert!(!is_safe_asset_name("NUL.svg"));
    assert!(!is_safe_asset_name("com1.jpg"));
    assert!(!is_safe_asset_name("LPT9.webp"));
    assert!(!is_safe_asset_name(&"a".repeat(201)));
}

#[test]
fn read_image_dimensions_parses_png_svg_and_webp() {
    let dir = tempfile::tempdir().unwrap();

    // Minimal valid PNG header with 320x240 IHDR.
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&320u32.to_be_bytes());
    png.extend_from_slice(&240u32.to_be_bytes());
    let png_path = dir.path().join("a.png");
    std::fs::write(&png_path, &png).unwrap();
    assert_eq!(read_image_dimensions(&png_path), Some((320, 240)));

    // SVG with viewBox.
    let svg_path = dir.path().join("b.svg");
    std::fs::write(
        &svg_path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 480"></svg>"#,
    )
    .unwrap();
    assert_eq!(read_image_dimensions(&svg_path), Some((640, 480)));

    // Minimal VP8X WebP header with 800x600.
    let mut webp = vec![0u8; 30];
    webp[0..4].copy_from_slice(b"RIFF");
    webp[8..12].copy_from_slice(b"WEBP");
    webp[12..16].copy_from_slice(b"VP8X");
    let w_minus_1 = 799u32.to_le_bytes();
    let h_minus_1 = 599u32.to_le_bytes();
    webp[24..27].copy_from_slice(&w_minus_1[0..3]);
    webp[27..30].copy_from_slice(&h_minus_1[0..3]);
    let webp_path = dir.path().join("c.webp");
    std::fs::write(&webp_path, &webp).unwrap();
    assert_eq!(read_image_dimensions(&webp_path), Some((800, 600)));
}

#[test]
fn list_assets_generates_cached_thumbnails_for_png_and_svg_and_falls_back_safely() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    ws.write("problems/p1/problem.toml", b"title = \"Thumbs\"\n")
        .unwrap();
    let assets_dir = dir.path().join("problems/p1/assets");
    std::fs::create_dir_all(&assets_dir).unwrap();

    // Create a valid 600x400 PNG.
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 600, 400);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&vec![128u8; 600 * 400 * 4]).unwrap();
    }
    std::fs::write(assets_dir.join("big.png"), &png_bytes).unwrap();

    // Create a valid SVG.
    std::fs::write(
        assets_dir.join("vec.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="400"><rect width="800" height="400" fill="red"/></svg>"#,
    )
    .unwrap();

    // Create a corrupt PNG and an unsupported PDF.
    std::fs::write(assets_dir.join("broken.png"), b"not a png").unwrap();
    std::fs::write(assets_dir.join("doc.pdf"), b"%PDF-1.4").unwrap();

    let entries = ws.list_assets_with("problems/p1", |_| Vec::new()).unwrap();
    let by_name = |n: &str| entries.iter().find(|e| e.name == n).unwrap();

    let big = by_name("big.png");
    assert_eq!((big.width, big.height), (Some(600), Some(400)));
    let big_thumb = big.thumb_path.as_ref().expect("expected PNG thumbnail");
    assert!(big_thumb.is_file());
    assert!(big_thumb.starts_with(ws.root().join(".xcpc/cache/thumbs")));
    let (tw, th) = read_image_dimensions(big_thumb).unwrap();
    assert!(tw <= 336 && th <= 336, "thumb too big: {tw}x{th}");

    let svg = by_name("vec.svg");
    let svg_thumb = svg.thumb_path.as_ref().expect("expected SVG thumbnail");
    assert!(svg_thumb.is_file());
    let (stw, sth) = read_image_dimensions(svg_thumb).unwrap();
    assert_eq!((stw, sth), (336, 168));

    assert!(by_name("broken.png").thumb_path.is_none());
    assert!(by_name("doc.pdf").thumb_path.is_none());

    // Read-only workspace reuses existing cached thumbs and never writes new ones.
    std::fs::write(assets_dir.join("fresh.png"), &png_bytes).unwrap();
    let ro = Workspace::open(dir.path(), true).unwrap();
    let ro_entries = ro.list_assets_with("problems/p1", |_| Vec::new()).unwrap();
    assert!(
        ro_entries
            .iter()
            .find(|e| e.name == "big.png")
            .unwrap()
            .thumb_path
            .is_some()
    );
    assert!(
        ro_entries
            .iter()
            .find(|e| e.name == "fresh.png")
            .unwrap()
            .thumb_path
            .is_none()
    );
}

#[test]
fn human_messages_use_reedit_terminology_and_typed_not_found() {
    assert!(
        Error::NotFound("problem \"nope\"".into())
            .human_message()
            .contains("找不到题目「nope」")
    );
    assert!(
        Error::NotFound("contest \"spring\"".into())
            .human_message()
            .contains("找不到比赛「spring」")
    );
    assert!(
        Error::NotFound("label \"A\" in contest \"spring\"".into())
            .human_message()
            .contains("比赛「spring」中找不到题号「A」")
    );
    for err in [
        Error::Frozen("c1".into()),
        Error::AlreadyFrozen("c1".into()),
        Error::NotFrozen("c1".into()),
    ] {
        let msg = err.human_message();
        assert!(!msg.contains("解稿"), "unexpected legacy term in: {msg}");
        assert!(msg.contains("重新编辑"), "expected 重新编辑 in: {msg}");
    }
    let id_msg = Error::InvalidId(xcpc_domain::InvalidId("Bad".into())).human_message();
    assert!(id_msg.contains("64"));
}

#[test]
fn template_seeds_disk_only_listing_detach_remove_and_image_import() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace_with_template(dir.path(), Some("cnoi-classic")).unwrap();

    // Chosen statement preset + TRD presets are materialized into templates/.
    assert_eq!(
        ws.list_templates(),
        vec![
            "cnoi-classic".to_owned(),
            "trd-book".to_owned(),
            "trd-compact".to_owned(),
        ]
    );
    assert!(dir.path().join("templates/cnoi-classic.typ").is_file());
    assert!(dir.path().join("templates/trd-compact.typ").is_file());
    assert!(dir.path().join("templates/trd-book.typ").is_file());
    assert!(!dir.path().join("templates/olymp-classic.typ").exists());

    // install_preset_template installs to default or custom name and refuses overwrite.
    let installed = ws
        .install_preset_template("minimal", Some("my-min"))
        .unwrap();
    assert_eq!(installed, "templates/my-min.typ");
    assert_eq!(
        ws.list_templates(),
        vec![
            "cnoi-classic".to_owned(),
            "my-min".to_owned(),
            "trd-book".to_owned(),
            "trd-compact".to_owned(),
        ]
    );
    let conflict = ws
        .install_preset_template("minimal", Some("my-min"))
        .unwrap_err();
    assert_eq!(conflict.code(), "conflict");
    let unknown = ws
        .install_preset_template("no-such-preset", None)
        .unwrap_err();
    assert_eq!(unknown.code(), "not_found");

    // Deleting files in templates/ updates list immediately (no built-in fallback).
    fs::remove_file(dir.path().join("templates/my-min.typ")).unwrap();
    assert_eq!(
        ws.list_templates(),
        vec![
            "cnoi-classic".to_owned(),
            "trd-book".to_owned(),
            "trd-compact".to_owned(),
        ]
    );

    // Contest-local template detach & remove.
    ws.create_problem("p1", "P1").unwrap();
    ws.compose_contest("r1", &["p1".into()], None).unwrap();
    assert!(!ws.has_contest_template("r1"));
    let detached = ws.detach_contest_template("r1").unwrap();
    assert_eq!(detached, "contests/r1/template.typ");
    assert!(ws.has_contest_template("r1"));
    assert!(ws.contest_template_path("r1").unwrap().is_some());
    assert_eq!(
        ws.detach_contest_template("r1").unwrap_err().code(),
        "conflict"
    );
    ws.remove_contest_template("r1").unwrap();
    assert!(!ws.has_contest_template("r1"));
    assert_eq!(
        ws.remove_contest_template("r1").unwrap_err().code(),
        "not_found"
    );

    // Template image import with collision avoidance.
    let src_dir = tempfile::tempdir().unwrap();
    let logo_src = src_dir.path().join("school logo.png");
    fs::write(&logo_src, b"fake-png-1").unwrap();
    let rel1 = ws.import_template_image(Some("r1"), &logo_src).unwrap();
    assert_eq!(rel1, "contests/r1/assets/school-logo.png");
    let rel2 = ws.import_template_image(Some("r1"), &logo_src).unwrap();
    assert_eq!(rel2, "contests/r1/assets/school-logo-2.png");
    let ws_rel = ws.import_template_image(None, &logo_src).unwrap();
    assert_eq!(ws_rel, "assets/school-logo.png");

    // Read-only workspace blocks all template mutations.
    let ro = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(
        ro.install_preset_template("olymp-classic", None)
            .unwrap_err()
            .code(),
        "read_only"
    );
    assert_eq!(
        ro.detach_contest_template("r1").unwrap_err().code(),
        "read_only"
    );
    assert_eq!(
        ro.import_template_image(None, &logo_src)
            .unwrap_err()
            .code(),
        "read_only"
    );
}

#[test]
fn duplicate_problem_copies_tree_preserves_toml_and_enforces_guards() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    // Create a rich source problem with comments, unknown fields, [[source]], [template-options],
    // samples/, assets/, solutions/.
    let src_toml = "\
# leading comment
title = \"原题标题\"
difficulty = 3
tags = [\"dp\", \"math\"]
custom_extra = \"keep-me\"

[limits]
time = \"2s\"
memory = \"512MB\"

[[source]]
platform = \"codeforces\"
id = \"1999A\"

[template-options.olymp-classic]
sample-layout = \"wide\"
";
    ws.write("problems/src-prob/problem.toml", src_toml.as_bytes())
        .unwrap();
    ws.write("problems/src-prob/statement.md", b"Original statement.\n")
        .unwrap();
    ws.write("problems/src-prob/editorial.md", b"Original editorial.\n")
        .unwrap();
    ws.write("problems/src-prob/samples/01.in", b"1 2\n")
        .unwrap();
    ws.write("problems/src-prob/samples/01.ans", b"3\n")
        .unwrap();
    ws.write("problems/src-prob/assets/fig.svg", b"<svg/>")
        .unwrap();
    ws.write("problems/src-prob/solutions/ac.cpp", b"int main(){}\n")
        .unwrap();

    // 1. Full copy with new_title preserves comments, unknown fields, sources, options, nested files.
    let dup = ws
        .duplicate_problem("src-prob", "src-prob-copy", Some("新题标题"))
        .unwrap();
    assert_eq!(dup.id, "src-prob-copy");
    assert_eq!(dup.meta.title, "新题标题");
    assert_eq!(dup.meta.difficulty, Some(Difficulty::Medium));
    assert_eq!(dup.meta.sources.len(), 1);
    assert_eq!(dup.samples.len(), 1);
    assert!(dup.editorial.is_some());
    assert_eq!(
        ws.read_text("problems/src-prob-copy/assets/fig.svg")
            .unwrap(),
        "<svg/>"
    );
    assert_eq!(
        ws.read_text("problems/src-prob-copy/solutions/ac.cpp")
            .unwrap(),
        "int main(){}\n"
    );
    let copied_toml = ws.read_text("problems/src-prob-copy/problem.toml").unwrap();
    assert!(copied_toml.contains("# leading comment"));
    assert!(copied_toml.contains("custom_extra = \"keep-me\""));
    assert!(copied_toml.contains("sample-layout = \"wide\""));

    // 2. Omitting or blank new_title keeps source title.
    let dup2 = ws
        .duplicate_problem("src-prob", "src-prob-copy-2", Some("   "))
        .unwrap();
    assert_eq!(dup2.meta.title, "原题标题");

    // 3. Conflict, invalid ID, not found, read-only guards.
    assert_eq!(
        ws.duplicate_problem("src-prob", "src-prob-copy", None)
            .unwrap_err()
            .code(),
        "conflict"
    );
    assert_eq!(
        ws.duplicate_problem("src-prob", "Bad ID", None)
            .unwrap_err()
            .code(),
        "invalid_id"
    );
    assert_eq!(
        ws.duplicate_problem("missing-src", "ok-id", None)
            .unwrap_err()
            .code(),
        "not_found"
    );
    let ro = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(
        ro.duplicate_problem("src-prob", "ro-copy", None)
            .unwrap_err()
            .code(),
        "read_only"
    );

    // 4. Symlink inside source problem is rejected with PathEscape and leaves no temp/target dir.
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, b"top-secret").unwrap();
        std::os::unix::fs::symlink(
            &secret,
            dir.path().join("problems/src-prob/assets/leak.txt"),
        )
        .unwrap();
        let err = ws
            .duplicate_problem("src-prob", "symlink-copy", None)
            .unwrap_err();
        assert_eq!(err.code(), "path_escape");
        assert!(!dir.path().join("problems/symlink-copy").exists());
        let leftover_tmp: Vec<_> = fs::read_dir(dir.path().join("problems"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".dup.tmp-"))
            .collect();
        assert!(
            leftover_tmp.is_empty(),
            "leftover temp dir: {leftover_tmp:?}"
        );
    }
}

#[test]
fn set_contest_archived_is_idempotent_orthogonal_to_frozen_and_blocks_writes() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    ws.create_problem("p1", "P1").unwrap();
    ws.compose_contest("c1", &["p1".into()], None).unwrap();

    // Add comment & unknown key to contest.toml to verify toml_edit preserves them.
    let raw = ws.read_text("contests/c1/contest.toml").unwrap();
    ws.write(
        "contests/c1/contest.toml",
        format!("# contest comment\ncustom_flag = 42\n{raw}").as_bytes(),
    )
    .unwrap();

    // 1. Archive & idempotent re-archive.
    let meta = ws.set_contest_archived("c1", true).unwrap();
    assert!(meta.archived);
    assert!(!meta.frozen);
    let meta_again = ws.set_contest_archived("c1", true).unwrap();
    assert!(meta_again.archived);
    let archived_msg = Error::Archived("c1".into()).human_message();
    assert_eq!(
        archived_msg,
        "比赛「c1」已归档，当前只读。如需修改，请先「取消归档」。"
    );

    // 2. Archived contest blocks all write operations with `contest_archived`.
    assert_eq!(
        ws.compose_contest("c1", &["p1".into()], None)
            .unwrap_err()
            .code(),
        "contest_archived"
    );
    assert_eq!(
        ws.update_contest_meta(
            "c1",
            &ContestMetaPatch {
                name: Some("Hack".into()),
                ..Default::default()
            }
        )
        .unwrap_err()
        .code(),
        "contest_archived"
    );
    assert_eq!(
        ws.set_override(
            "c1",
            "A",
            &OverridePatch {
                title: Patch::Set("Hack".into()),
                ..Default::default()
            }
        )
        .unwrap_err()
        .code(),
        "contest_archived"
    );
    assert_eq!(
        ws.freeze_commit("c1", b"%PDF", None).unwrap_err().code(),
        "contest_archived"
    );
    assert_eq!(
        ws.detach_contest_template("c1").unwrap_err().code(),
        "contest_archived"
    );
    assert_eq!(
        ws.write("contests/c1/extra.txt", b"x").unwrap_err().code(),
        "contest_archived"
    );

    // 3. Unfrozen archived contest still blocks delete_problem.
    assert_eq!(
        ws.delete_problem("p1").unwrap_err().code(),
        "problem_referenced"
    );

    // 4. Unarchive removes `archived` key cleanly, preserves comments & unknown keys, idempotent.
    let unarchived = ws.set_contest_archived("c1", false).unwrap();
    assert!(!unarchived.archived);
    let text = ws.read_text("contests/c1/contest.toml").unwrap();
    assert!(!text.contains("archived"));
    assert!(text.contains("# contest comment"));
    assert!(text.contains("custom_flag = 42"));
    assert!(!ws.set_contest_archived("c1", false).unwrap().archived);

    // 5. Orthogonal to `frozen`: freeze -> archive -> unfreeze blocked -> unarchive -> still frozen.
    ws.freeze_commit("c1", b"%PDF", None).unwrap();
    let frozen_archived = ws.set_contest_archived("c1", true).unwrap();
    assert!(frozen_archived.frozen && frozen_archived.archived);
    assert_eq!(
        ws.unfreeze_contest("c1").unwrap_err().code(),
        "contest_archived"
    );
    let restored = ws.set_contest_archived("c1", false).unwrap();
    assert!(restored.frozen && !restored.archived);

    // 6. Read-only & not_found guards.
    let ro = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(
        ro.set_contest_archived("c1", true).unwrap_err().code(),
        "read_only"
    );
    assert_eq!(
        ws.set_contest_archived("no-such", true).unwrap_err().code(),
        "not_found"
    );
}

#[test]
fn detach_contest_template_copies_options_to_local_and_not_found_messages_guide_presets() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    ws.create_problem("p1", "P1").unwrap();
    ws.compose_contest("r1", &["p1".into()], None).unwrap();

    // Workspace default option + contest override + per-problem option on `olymp-classic`.
    let mut ws_patch = BTreeMap::new();
    ws_patch.insert(
        "margin-x".to_owned(),
        Patch::Set(TemplateOptionValue::String("20mm".into())),
    );
    ws.update_workspace_template(
        &Patch::Keep,
        &BTreeMap::from([("olymp-classic".to_owned(), ws_patch)]),
    )
    .unwrap();

    let mut book_patch = BTreeMap::new();
    book_patch.insert(
        "logo".to_owned(),
        Patch::Set(TemplateOptionValue::String("assets/logo.png".into())),
    );
    ws.update_contest_meta(
        "r1",
        &ContestMetaPatch {
            template_options: BTreeMap::from([("olymp-classic".to_owned(), book_patch)]),
            ..Default::default()
        },
    )
    .unwrap();

    let mut prob_patch = BTreeMap::new();
    prob_patch.insert(
        "sample-layout".to_owned(),
        Patch::Set(TemplateOptionValue::String("wide".into())),
    );
    ws.set_override(
        "r1",
        "A",
        &OverridePatch {
            options: BTreeMap::from([("olymp-classic".to_owned(), prob_patch)]),
            ..Default::default()
        },
    )
    .unwrap();

    // Detaching copies both merged book options and per-problem options into `local`.
    ws.detach_contest_template("r1").unwrap();
    let c = ws.load_contest("r1").unwrap();
    let local_book = c.meta.template_options.get("local").unwrap();
    assert_eq!(
        local_book.get("margin-x"),
        Some(&TemplateOptionValue::String("20mm".into()))
    );
    assert_eq!(
        local_book.get("logo"),
        Some(&TemplateOptionValue::String("assets/logo.png".into()))
    );
    let local_prob = c.meta.problems[0].options.get("local").unwrap();
    assert_eq!(
        local_prob.get("sample-layout"),
        Some(&TemplateOptionValue::String("wide".into()))
    );

    // Typed Chinese messages for missing preset and missing template.
    let preset_msg = Error::NotFound("preset \"foo\"".into()).human_message();
    assert!(preset_msg.contains("找不到预设模板「foo」"));
    assert!(preset_msg.contains("olymp-classic"));
    assert!(preset_msg.contains("minimal"));
    let tpl_msg = Error::NotFound("template \"bar\"".into()).human_message();
    assert!(tpl_msg.contains("找不到模板「bar」"));
    assert!(tpl_msg.contains("xcpc template list"));
}

#[test]
fn preamble_lives_in_templates_and_is_reserved() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    // Initially absent.
    assert!(ws.load_preamble().is_none());

    // ensure_preamble creates `templates/preamble.typ`.
    let preamble_path = ws.ensure_preamble().unwrap();
    assert!(preamble_path.ends_with("templates/preamble.typ"));
    assert!(preamble_path.is_file());
    assert!(ws.load_preamble().is_some());

    // Legacy `.xcpc/preamble.typ` is never created or read.
    assert!(!dir.path().join(".xcpc/preamble.typ").exists());

    // `preamble` is excluded from `list_templates`, `has_custom_template`, and `template_file_path`.
    assert!(!ws.list_templates().iter().any(|name| name == "preamble"));
    assert!(!ws.has_custom_template("preamble"));
    assert!(ws.template_file_path("preamble").unwrap().is_none());

    // `fork_template` and `install_preset_template` reject `"preamble"`.
    let err_fork = ws.fork_template("preamble", b"// nope").unwrap_err();
    assert_eq!(err_fork.code(), "invalid_file");
    let err_install = ws
        .install_preset_template("minimal", Some("preamble"))
        .unwrap_err();
    assert_eq!(err_install.code(), "invalid_file");

    // Watcher ignores `.xcpc/cache/*` and watches portable `.xcpc/*.toml` and `templates/preamble.typ`.
    assert!(watcher::should_ignore(".xcpc/cache/thumbs/abc.png"));
    assert!(!watcher::should_ignore(".xcpc/theme.toml"));
    assert!(!watcher::should_ignore("templates/preamble.typ"));
}

#[test]
fn workspace_guide_explains_optional_skills_without_installing_them() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    // Upgraded AGENTS.md documents Phase 3A workflow, anti-cheating discipline, Phase 11D training review, and MCP tools.
    let agents = fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert!(agents.contains("xcpc-problem-creator"));
    assert!(agents.contains("xcpc-training-review"));
    assert!(agents.contains("xcpc://guides/training-and-vp"));
    assert!(agents.contains("inspect_package"));
    assert!(agents.contains("inspect_test_case"));
    assert!(agents.contains("init_package"));
    assert!(agents.contains("build_package"));
    assert!(agents.contains("stress_package"));
    assert!(agents.contains("info_get_vp_detail"));
    assert!(agents.contains("Never relax `[limits]`"));
    assert!(agents.contains("xcpc package build"));

    assert!(agents.contains("npx skills add lihaoze123/xcpc-workstation"));
    let skills = ws.root().join(".agents/skills");
    assert!(!skills.exists());
    let custom = skills.join("xcpc-training-review");
    fs::create_dir_all(&custom).unwrap();
    fs::write(custom.join("SKILL.md"), "local edits").unwrap();
    fs::write(ws.root().join("skills-lock.json"), "{}").unwrap();
    init_workspace(dir.path()).unwrap();
    assert_eq!(
        fs::read_to_string(custom.join("SKILL.md")).unwrap(),
        "local edits"
    );
    assert_eq!(
        fs::read_to_string(ws.root().join("skills-lock.json")).unwrap(),
        "{}"
    );
}

#[test]
fn watcher_and_problem_whitelist_cover_phase3a_package_paths() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    ws.create_problem("pkg", "Package Problem").unwrap();

    // Package paths must not be ignored by the watcher.
    for rel in [
        "problems/pkg/validator.cpp",
        "problems/pkg/checker.cpp",
        "problems/pkg/generators/gen_random.cpp",
        "problems/pkg/solutions/std.cpp",
        "problems/pkg/tests/hand-01.in",
        "problems/pkg/tests/validator/valid/01.in",
        "problems/pkg/tests/validator/invalid/01.in",
        "problems/pkg/tests/checker/ok-01/in",
    ] {
        assert!(!watcher::should_ignore(rel), "should watch {rel}");
    }

    // write_problem_files accepts nested tests/ self-tests and versioned validator/checker files.
    let mut files = BTreeMap::new();
    files.insert("validator.20.cpp".into(), "int main(){}\n".into());
    files.insert("tests/validator/valid/01.in".into(), "1 2\n".into());
    files.insert("tests/checker/ok-01/in".into(), "1 2\n".into());
    let hashes = ws.write_problem_files("pkg", &files, None).unwrap();
    assert_eq!(hashes.len(), 3);

    // Still rejects path traversal and hidden files inside tests/.
    let mut bad = BTreeMap::new();
    bad.insert("tests/../escape.in".into(), "x".into());
    assert_eq!(
        ws.write_problem_files("pkg", &bad, None)
            .unwrap_err()
            .code(),
        "disallowed_path"
    );

    // Live watcher emits Changed events for external edits inside package directories.
    fs::create_dir_all(dir.path().join("problems/pkg/solutions")).unwrap();
    let (_tracked, _watcher, rx) = ws.watch().unwrap();
    fs::write(
        dir.path().join("problems/pkg/solutions/std.cpp"),
        "int main() { return 0; }\n",
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut saw_solution = false;
    while std::time::Instant::now() < deadline {
        if let Ok(WatchEvent::Changed(paths)) =
            rx.recv_timeout(std::time::Duration::from_millis(200))
            && paths.iter().any(|p| p == "problems/pkg/solutions/std.cpp")
        {
            saw_solution = true;
            break;
        }
    }
    assert!(
        saw_solution,
        "expected watcher event for problems/pkg/solutions/std.cpp"
    );
}

#[test]
fn groups_crud_preserves_toml_comments_and_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    // Seed workspace.toml with comments, unknown field, and template-options.
    let initial_ws_toml = "\
# workspace header comment
template = \"olymp-classic\"
custom_note = \"keep-me\"

[template-options.olymp-classic]
margin-x = \"18mm\"
";
    ws.write(WORKSPACE_FILE, initial_ws_toml.as_bytes())
        .unwrap();

    ws.create_problem("p1", "Problem 1").unwrap();
    ws.create_problem("p2", "Problem 2").unwrap();
    ws.create_problem("p3", "Problem 3").unwrap();

    // Add comment & unknown key to p1/problem.toml.
    let p1_raw = "\
# keep problem comment
title = \"Problem 1\"
extra_key = 42

[limits]
time = \"1s\"
memory = \"256MB\"
";
    ws.write("problems/p1/problem.toml", p1_raw.as_bytes())
        .unwrap();

    // Create declared groups (trimming whitespace).
    assert_eq!(ws.create_group("  省赛候选  ").unwrap(), "省赛候选");
    assert_eq!(ws.create_group("校赛备选").unwrap(), "校赛备选");
    // Duplicate rejected with GroupAlreadyExists.
    let dup = ws.create_group("省赛候选").unwrap_err();
    assert_eq!(dup.code(), "group_already_exists");
    assert!(dup.human_message().contains("省赛候选"));

    // Invalid group name rejected.
    let bad = ws.create_group("bad\nname").unwrap_err();
    assert_eq!(bad.code(), "invalid_group_name");
    assert!(bad.human_message().contains("无效"));

    // ensure_group_registered is idempotent.
    assert_eq!(ws.ensure_group_registered("省赛候选").unwrap(), "省赛候选");
    assert_eq!(ws.workspace_groups(), vec!["省赛候选", "校赛备选"]);

    // Assign p1 via set_problem_group, and give p2 an undeclared group directly in problem.toml.
    ws.set_problem_group("p1", Some("省赛候选")).unwrap();
    ws.update_problem_meta(
        "p2",
        &ProblemMetaPatch {
            group: Patch::Set("未声明组".into()),
            ..Default::default()
        },
    )
    .unwrap();

    let (groups, ungrouped) = ws.list_groups().unwrap();
    assert_eq!(ungrouped, 1); // p3
    assert_eq!(
        groups,
        vec![
            xcpc_domain::GroupSummary {
                name: "省赛候选".into(),
                count: 1,
                declared: true,
            },
            xcpc_domain::GroupSummary {
                name: "校赛备选".into(),
                count: 0,
                declared: true,
            },
            xcpc_domain::GroupSummary {
                name: "未声明组".into(),
                count: 1,
                declared: false,
            },
        ]
    );

    // Rename group preserves workspace.toml order and updates member problem.toml.
    let rename_rep = ws.rename_group("省赛候选", "区域赛候选").unwrap();
    assert_eq!(rename_rep.updated_problems, 1);
    assert_eq!(ws.workspace_groups(), vec!["区域赛候选", "校赛备选"]);
    assert_eq!(
        ws.load_problem("p1").unwrap().meta.group.as_deref(),
        Some("区域赛候选")
    );
    // Rename missing group -> NotFound with Chinese message.
    let nf = ws.rename_group("不存在", "新名字").unwrap_err();
    assert_eq!(nf.code(), "not_found");
    assert!(nf.human_message().contains("找不到分组「不存在」"));
    // Rename to existing undeclared group -> GroupAlreadyExists.
    let conflict = ws.rename_group("校赛备选", "未声明组").unwrap_err();
    assert_eq!(conflict.code(), "group_already_exists");

    // Reorder groups: strict permutation check.
    assert!(
        ws.reorder_groups(&["区域赛候选".into()])
            .unwrap_err()
            .code()
            == "invalid_file"
    );
    let reordered = ws
        .reorder_groups(&["校赛备选".into(), "区域赛候选".into()])
        .unwrap();
    assert_eq!(reordered, vec!["校赛备选", "区域赛候选"]);
    assert_eq!(ws.workspace_groups(), vec!["校赛备选", "区域赛候选"]);

    // Delete group clears member problems' group without deleting the problems.
    let del_rep = ws.delete_group("区域赛候选").unwrap();
    assert_eq!(del_rep.ungrouped_problems, 1);
    assert_eq!(ws.workspace_groups(), vec!["校赛备选"]);
    assert_eq!(ws.load_problem("p1").unwrap().meta.group, None);
    assert!(ws.load_problem("p1").is_ok());

    // Comments and unknown fields survived in both workspace.toml and p1/problem.toml.
    let ws_after = ws.read_text(WORKSPACE_FILE).unwrap();
    assert!(ws_after.contains("# workspace header comment"));
    assert!(ws_after.contains("custom_note = \"keep-me\""));
    assert!(ws_after.contains("margin-x = \"18mm\""));
    let p1_after = ws.read_text("problems/p1/problem.toml").unwrap();
    assert!(p1_after.contains("# keep problem comment"));
    assert!(p1_after.contains("extra_key = 42"));

    // write_problem_files validates meta.group.
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "problem.toml".into(),
        "title = \"Bad\"\ngroup = \"   \"\n".into(),
    );
    assert_eq!(
        ws.write_problem_files("p1", &bad_files, None)
            .unwrap_err()
            .code(),
        "invalid_group_name"
    );
}

#[test]
fn index_groups_search_and_workspace_toml_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    ws.create_group("ungrouped").unwrap(); // Literal group named "ungrouped" must not collide.
    ws.create_group("空分组").unwrap();
    ws.create_problem("p1", "Alpha").unwrap();
    ws.create_problem("p2", "Beta").unwrap();
    ws.set_problem_group("p1", Some("ungrouped")).unwrap();

    ws.compose_contest("c-active", &["p1".into()], None)
        .unwrap();
    ws.compose_contest("c-archived", &["p1".into()], None)
        .unwrap();
    ws.set_contest_archived("c-archived", true).unwrap();

    let mut idx = WorkspaceIndex::scan(&ws).unwrap();
    let (counts, ungrouped) = idx.group_counts();
    assert_eq!(ungrouped, 1);
    assert_eq!(counts.len(), 2);
    assert_eq!(counts[0].name, "ungrouped");
    assert_eq!(counts[0].count, 1);
    assert!(counts[0].declared);
    assert_eq!(counts[1].name, "空分组");
    assert_eq!(counts[1].count, 0);

    // GroupFilter::Named("ungrouped") vs GroupFilter::Ungrouped.
    let named_hits = idx.search_problems(&SearchQuery {
        group: Some(xcpc_domain::GroupFilter::Named("ungrouped".into())),
        ..Default::default()
    });
    assert_eq!(named_hits.len(), 1);
    assert_eq!(named_hits[0].id, "p1");

    let ungrouped_hits = idx.search_problems(&SearchQuery {
        group: Some(xcpc_domain::GroupFilter::Ungrouped),
        ..Default::default()
    });
    assert_eq!(ungrouped_hits.len(), 1);
    assert_eq!(ungrouped_hits[0].id, "p2");

    // Non-archived contest mapping helper.
    assert_eq!(idx.problem_contest_ids("p1"), vec!["c-active"]);
    assert!(idx.problem_contest_ids("p2").is_empty());
    let map = idx.problem_contest_map();
    assert_eq!(map.get("p1").unwrap(), &vec!["c-active".to_owned()]);
    assert!(!map.contains_key("p2"));

    // External edit to workspace.toml refreshed via refresh_path("workspace.toml").
    fs::write(
        dir.path().join("workspace.toml"),
        "groups = [\"空分组\", \"外部新增\"]\n",
    )
    .unwrap();
    idx.refresh_path(&ws, "workspace.toml").unwrap();
    let (counts2, _) = idx.group_counts();
    assert_eq!(counts2[0].name, "空分组");
    assert!(counts2[0].declared);
    assert_eq!(counts2[1].name, "外部新增");
    assert!(counts2[1].declared);
    assert_eq!(counts2[2].name, "ungrouped");
    assert!(!counts2[2].declared);
}

#[test]
fn batch_metadata_operations_and_read_only_guard() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    ws.create_problem("p1", "P1").unwrap();
    ws.create_problem("p2", "P2").unwrap();

    // batch_set_group: dedups IDs, skips unchanged, fails missing/invalid, registers group once.
    let rep = ws
        .batch_set_group(
            &[
                "p1".into(),
                "p1".into(),
                "missing".into(),
                "BAD_ID".into(),
                "p2".into(),
            ],
            Some("省赛"),
        )
        .unwrap();
    assert!(!rep.ok);
    assert_eq!(rep.total, 4);
    assert_eq!(rep.succeeded, 2);
    assert_eq!(rep.skipped, 0);
    assert_eq!(rep.failed, 2);
    assert_eq!(ws.workspace_groups(), vec!["省赛"]);

    // Second call skips unchanged without writing.
    let rep2 = ws
        .batch_set_group(&["p1".into(), "p2".into()], Some("省赛"))
        .unwrap();
    assert!(rep2.ok);
    assert_eq!(rep2.succeeded, 0);
    assert_eq!(rep2.skipped, 2);

    // batch_edit_tags: add + case-insensitive remove.
    let tag_rep = ws
        .batch_edit_tags(
            &["p1".into(), "p2".into()],
            &["DP".into(), "dp".into(), " graph ".into()],
            &[],
        )
        .unwrap();
    assert!(tag_rep.ok);
    assert_eq!(tag_rep.succeeded, 2);
    assert_eq!(
        ws.load_problem("p1").unwrap().meta.tags,
        vec!["DP", "graph"]
    );

    let tag_rep2 = ws
        .batch_edit_tags(
            &["p1".into()],
            &["greedy".into()],
            &["dp".into(), "nonexistent".into()],
        )
        .unwrap();
    assert!(tag_rep2.ok);
    assert_eq!(tag_rep2.succeeded, 1);
    assert_eq!(
        ws.load_problem("p1").unwrap().meta.tags,
        vec!["graph", "greedy"]
    );

    // batch_set_difficulty + batch_update_problems.
    let rat_rep = ws
        .batch_set_difficulty(&["p1".into(), "p2".into()], Some(Difficulty::Medium))
        .unwrap();
    assert!(rat_rep.ok);
    assert_eq!(rat_rep.succeeded, 2);
    let rat_skip = ws
        .batch_set_difficulty(&["p1".into()], Some(Difficulty::Medium))
        .unwrap();
    assert_eq!(rat_skip.skipped, 1);

    let upd_rep = ws
        .batch_update_problems(
            &["p1".into(), "p2".into()],
            &Patch::Clear,
            &["math".into()],
            &["graph".into()],
            &Patch::Set(Difficulty::Medium),
        )
        .unwrap();
    assert!(upd_rep.ok);
    assert_eq!(upd_rep.succeeded, 2);
    let p1 = ws.load_problem("p1").unwrap().meta;
    assert_eq!(p1.group, None);
    assert_eq!(p1.difficulty, Some(Difficulty::Medium));
    assert_eq!(p1.tags, vec!["greedy", "math"]);

    // Read-only guard rejects all group & batch mutations.
    let ro = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(ro.create_group("x").unwrap_err().code(), "read_only");
    assert_eq!(
        ro.batch_set_group(&["p1".into()], Some("x"))
            .unwrap_err()
            .code(),
        "read_only"
    );
    assert_eq!(
        ro.batch_edit_tags(&["p1".into()], &["a".into()], &[])
            .unwrap_err()
            .code(),
        "read_only"
    );
    assert_eq!(
        ro.batch_set_difficulty(&["p1".into()], Some(Difficulty::Easy))
            .unwrap_err()
            .code(),
        "read_only"
    );
    assert_eq!(
        ro.batch_delete_problems(&["p1".into()]).unwrap_err().code(),
        "read_only"
    );
}

#[test]
fn batch_add_to_contest_guards_and_26_cap() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    let mut all_ids = Vec::new();
    for i in 1..=27 {
        let id = format!("p{i:02}");
        ws.create_problem(&id, &format!("Problem {i}")).unwrap();
        all_ids.push(id);
    }

    ws.compose_contest("c1", &all_ids[0..2], None).unwrap();

    // Add p02 (duplicate -> Skipped), p03 (Ok), missing (Failed).
    let res = ws
        .batch_add_to_contest("c1", &["p02".into(), "p03".into(), "missing".into()])
        .unwrap();
    assert_eq!(res.added_ids, vec!["p03"]);
    assert_eq!(res.problem_count, 3);
    assert_eq!(res.report.succeeded, 1);
    assert_eq!(res.report.skipped, 1);
    assert_eq!(res.report.failed, 1);
    assert_eq!(
        res.report.items[0].code.as_deref(),
        Some("already_in_contest")
    );

    // Atomic 26-problem cap: adding p04..=p27 (24 problems) to 3 existing = 27 > 26 -> refused!
    let cap_err = ws.batch_add_to_contest("c1", &all_ids[3..27]).unwrap_err();
    assert_eq!(cap_err.code(), "too_many_problems");
    // Contest remains untouched at 3 problems.
    assert_eq!(ws.load_contest("c1").unwrap().meta.problems.len(), 3);

    // Archived contest refuses batch_add_to_contest.
    ws.set_contest_archived("c1", true).unwrap();
    assert_eq!(
        ws.batch_add_to_contest("c1", &["p04".into()])
            .unwrap_err()
            .code(),
        "contest_archived"
    );
    ws.set_contest_archived("c1", false).unwrap();

    // Frozen contest refuses batch_add_to_contest.
    ws.freeze_commit("c1", b"%PDF-1.4\n", None).unwrap();
    assert_eq!(
        ws.batch_add_to_contest("c1", &["p04".into()])
            .unwrap_err()
            .code(),
        "contest_frozen"
    );
}

#[test]
fn batch_delete_problems_reference_and_symlink_guards() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();
    ws.create_problem("p-free", "Free").unwrap();
    ws.create_problem("p-active", "Active").unwrap();
    ws.create_problem("p-archived-unfrozen", "Archived Unfrozen")
        .unwrap();
    ws.create_problem("p-frozen", "Frozen").unwrap();

    ws.compose_contest("c-active", &["p-active".into()], None)
        .unwrap();
    ws.compose_contest("c-arch", &["p-archived-unfrozen".into()], None)
        .unwrap();
    ws.set_contest_archived("c-arch", true).unwrap();
    ws.compose_contest("c-frozen", &["p-frozen".into()], None)
        .unwrap();
    ws.freeze_commit("c-frozen", b"%PDF-1.4\n", None).unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            dir.path().join("problems/p-active"),
            dir.path().join("problems/p-link"),
        )
        .unwrap();
    }

    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut targets = vec![
        "p-free".into(),
        "p-active".into(),
        "p-archived-unfrozen".into(),
        "p-frozen".into(),
        "missing".into(),
    ];
    #[cfg(unix)]
    targets.push("p-link".into());

    let rep = ws.batch_delete_problems(&targets).unwrap();
    // p-free and p-frozen deleted; p-active and p-archived-unfrozen skipped; missing (+ p-link) failed.
    assert_eq!(rep.succeeded, 2);
    assert_eq!(rep.skipped, 2);
    #[cfg(unix)]
    assert_eq!(rep.failed, 2);
    #[cfg(not(unix))]
    assert_eq!(rep.failed, 1);

    assert!(ws.load_problem("p-free").is_err());
    assert!(ws.load_problem("p-frozen").is_err());
    assert!(ws.load_problem("p-active").is_ok());
    assert!(ws.load_problem("p-archived-unfrozen").is_ok());

    let active_item = rep.items.iter().find(|i| i.id == "p-active").unwrap();
    assert_eq!(active_item.status, xcpc_domain::BatchItemStatus::Skipped);
    assert_eq!(active_item.code.as_deref(), Some("problem_referenced"));
    assert_eq!(active_item.referencing_contests, vec!["c-active"]);

    let arch_item = rep
        .items
        .iter()
        .find(|i| i.id == "p-archived-unfrozen")
        .unwrap();
    assert_eq!(arch_item.status, xcpc_domain::BatchItemStatus::Skipped);
    assert_eq!(arch_item.referencing_contests, vec!["c-arch"]);

    #[cfg(unix)]
    {
        let link_item = rep.items.iter().find(|i| i.id == "p-link").unwrap();
        assert_eq!(link_item.status, xcpc_domain::BatchItemStatus::Failed);
        assert_eq!(link_item.code.as_deref(), Some("path_escape"));
    }
}

#[test]
fn training_logs_atomic_append_read_clear_and_derivation() {
    use xcpc_domain::{
        ProblemSource, SyncedProblemStatus, TrainingLogEntry, TrainingLogStatus, TrainingStatus,
    };

    let (dir, ws) = workspace();
    // Missing logs.jsonl returns empty vec.
    assert!(ws.read_training_logs().unwrap().is_empty());

    let src = ProblemSource {
        platform: "codeforces".into(),
        id: "1999A".into(),
        url: None,
        difficulty: None,
    };

    // Append creates training/ dir and writes atomically.
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-11-24T10:00:00Z",
        Some("two-sum".into()),
        Some(src.clone()),
        TrainingLogStatus::Todo,
    ))
    .unwrap();

    // External attempted overrides manual todo -> Attempted.
    assert_eq!(
        ws.derive_problem_training_status(
            "two-sum",
            std::slice::from_ref(&src),
            SyncedProblemStatus {
                ac: false,
                attempted: true,
            },
        )
        .unwrap(),
        TrainingStatus::Attempted
    );

    // Manual ac + external AC -> Ac.
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-11-24T11:00:00Z",
        None,
        Some(ProblemSource {
            platform: "CODEFORCES".into(),
            id: "1999a".into(),
            url: None,
            difficulty: None,
        }),
        TrainingLogStatus::Ac,
    ))
    .unwrap();
    assert_eq!(
        ws.derive_problem_training_status(
            "two-sum",
            std::slice::from_ref(&src),
            SyncedProblemStatus {
                ac: true,
                attempted: true,
            },
        )
        .unwrap(),
        TrainingStatus::Ac
    );

    // Clear resets manual override -> external AC yields Ac, no sync yields None.
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-11-24T12:00:00Z",
        Some("two-sum".into()),
        None,
        TrainingLogStatus::Clear,
    ))
    .unwrap();

    let logs = ws.read_training_logs().unwrap();
    assert_eq!(logs.len(), 3);
    assert_eq!(
        Workspace::derive_problem_training_status_from_logs(
            &logs,
            "two-sum",
            std::slice::from_ref(&src),
            SyncedProblemStatus {
                ac: true,
                attempted: true,
            },
        ),
        TrainingStatus::Ac
    );
    assert_eq!(
        Workspace::derive_problem_training_status_from_logs(
            &logs,
            "two-sum",
            std::slice::from_ref(&src),
            SyncedProblemStatus::default(),
        ),
        TrainingStatus::None
    );

    // Batch helper with pre-loaded logs.
    let batch = Workspace::derive_problem_training_statuses(
        &logs,
        [
            (
                "two-sum",
                std::slice::from_ref(&src),
                SyncedProblemStatus {
                    ac: true,
                    attempted: true,
                },
            ),
            ("other", &[][..], SyncedProblemStatus::default()),
        ],
    );
    assert_eq!(batch.get("two-sum"), Some(&TrainingStatus::Ac));
    assert_eq!(batch.get("other"), Some(&TrainingStatus::None));

    // Read-only workspace rejects append_training_log.
    let ro = Workspace::open(dir.path(), true).unwrap();
    let err = ro
        .append_training_log(&TrainingLogEntry::for_problem(
            "2026-11-24T13:00:00Z",
            Some("two-sum".into()),
            None,
            TrainingLogStatus::Ac,
        ))
        .unwrap_err();
    assert_eq!(err.code(), "read_only");

    // Blank lines are skipped; malformed JSON returns Error::Invalid.
    let log_path = dir.path().join(TRAINING_LOGS_REL_PATH);
    let existing = fs::read_to_string(&log_path).unwrap();
    fs::write(&log_path, format!("\n{existing}\n   \n")).unwrap();
    assert_eq!(ws.read_training_logs().unwrap().len(), 3);

    fs::write(&log_path, format!("{existing}{{not valid json\n")).unwrap();
    let invalid = ws.read_training_logs().unwrap_err();
    assert_eq!(invalid.code(), "invalid_file");
}

#[cfg(unix)]
#[test]
fn training_logs_rejects_symlink_escape() {
    use xcpc_domain::{TrainingLogEntry, TrainingLogStatus};

    let (dir, ws) = workspace();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("training")).unwrap();

    let err = ws.read_training_logs().unwrap_err();
    assert_eq!(err.code(), "path_escape");

    let err = ws
        .append_training_log(&TrainingLogEntry::for_problem(
            "2026-11-24T10:00:00Z",
            Some("two-sum".into()),
            None,
            TrainingLogStatus::Todo,
        ))
        .unwrap_err();
    assert_eq!(err.code(), "path_escape");
}

#[test]
fn find_problem_by_source_and_create_problem_with_options() {
    use xcpc_domain::ProblemSource;

    let (dir, ws) = workspace();

    // Existing problem "two-sum" has source (codeforces, 1999A).
    assert_eq!(
        ws.find_problem_by_source("CodeForces", "1999a").unwrap(),
        Some("two-sum".into())
    );
    assert_eq!(
        ws.find_problem_by_source("atcoder", "abc300_a").unwrap(),
        None
    );
    assert_eq!(ws.find_problem_by_source("", "1999A").unwrap(), None);

    // Create problem with a self-rated difficulty, sources, and tags.
    let created = ws
        .create_problem_with_options(
            "abc300-a",
            "N-choice question",
            &CreateProblemOptions {
                sources: vec![ProblemSource {
                    platform: "atcoder".into(),
                    id: "abc300_a".into(),
                    url: Some("https://atcoder.jp/contests/abc300/tasks/abc300_a".into()),
                    difficulty: None,
                }],
                tags: vec!["implementation".into(), "math".into(), "math".into()],
                difficulty: Some(Difficulty::VeryEasy),
            },
        )
        .unwrap();
    assert_eq!(created.id, "abc300-a");
    assert_eq!(created.meta.title, "N-choice question");
    assert_eq!(created.meta.difficulty, Some(Difficulty::VeryEasy));
    assert_eq!(created.meta.tags, vec!["implementation", "math"]);
    assert_eq!(created.meta.sources.len(), 1);
    assert_eq!(created.meta.sources[0].platform, "atcoder");
    assert_eq!(created.meta.sources[0].id, "abc300_a");
    assert_eq!(
        ws.find_problem_by_source("ATCODER", "ABC300_A").unwrap(),
        Some("abc300-a".into())
    );

    // No difficulty given: none written.
    let labeled = ws
        .create_problem_with_options(
            "luogu-p1001",
            "A+B Problem",
            &CreateProblemOptions {
                sources: vec![ProblemSource {
                    platform: "luogu".into(),
                    id: "P1001".into(),
                    url: None,
                    difficulty: None,
                }],
                tags: vec![],
                difficulty: None,
            },
        )
        .unwrap();
    assert_eq!(labeled.meta.difficulty, None);
    let raw_toml =
        fs::read_to_string(dir.path().join("problems/luogu-p1001/problem.toml")).unwrap();
    assert!(!raw_toml.contains("difficulty"));

    // Duplicate ID returns Conflict.
    let dup = ws
        .create_problem_with_options("abc300-a", "Dup", &CreateProblemOptions::default())
        .unwrap_err();
    assert_eq!(dup.code(), "conflict");

    // Read-only rejects creation.
    let ro = Workspace::open(dir.path(), true).unwrap();
    let err = ro
        .create_problem_with_options("ro-prob", "RO", &CreateProblemOptions::default())
        .unwrap_err();
    assert_eq!(err.code(), "read_only");
}

#[test]
fn append_training_log_supports_standalone_manual_and_validates() {
    use xcpc_domain::{TrainingLogEntry, TrainingLogStatus};

    let (_dir, ws) = workspace();

    // Standalone manual entry without problem_id or source succeeds and round-trips.
    let manual = TrainingLogEntry {
        at: "2026-11-25T09:00:00Z".into(),
        problem_id: None,
        source: None,
        status: TrainingLogStatus::Ac,
        title: Some("QOJ 1234 Tree DP".into()),
        url: Some("https://qoj.ac/problem/1234".into()),
        platform: Some("qoj".into()),
        difficulty: Some(Difficulty::Hard),
        tags: vec!["dp".into(), "trees".into()],
        note: Some("rerooting".into()),
    };
    ws.append_training_log(&manual).unwrap();
    let logs = ws.read_training_logs().unwrap();
    assert_eq!(logs, vec![manual]);

    // Invalid problem_id is rejected by check_id.
    let bad_id = TrainingLogEntry::for_problem(
        "2026-11-25T09:01:00Z",
        Some("../escape".into()),
        None,
        TrainingLogStatus::Ac,
    );
    assert_eq!(
        ws.append_training_log(&bad_id).unwrap_err().code(),
        "invalid_id"
    );

    // Missing problem_id, source, and title is rejected.
    let empty = TrainingLogEntry {
        at: "2026-11-25T09:02:00Z".into(),
        problem_id: None,
        source: None,
        status: TrainingLogStatus::Todo,
        title: Some("   ".into()),
        url: None,
        platform: None,
        difficulty: None,
        tags: Vec::new(),
        note: None,
    };
    assert_eq!(
        ws.append_training_log(&empty).unwrap_err().code(),
        "invalid_file"
    );
}

#[test]
fn list_editorials_filters_empty_extracts_excerpt_and_sorts() {
    use std::time::{Duration, UNIX_EPOCH};
    use xcpc_domain::ProblemSource;

    let (dir, ws) = workspace();

    // `two-sum` already exists in the fixture workspace; remove its editorial if any.
    let _ = fs::remove_file(dir.path().join("problems/two-sum/editorial.md"));

    // Problem with no editorial.md -> excluded.
    ws.create_problem_with_options("p-none", "No Editorial", &CreateProblemOptions::default())
        .unwrap();

    // Problem with whitespace-only editorial.md -> excluded.
    ws.create_problem_with_options(
        "p-blank",
        "Blank Editorial",
        &CreateProblemOptions::default(),
    )
    .unwrap();
    ws.write("problems/p-blank/editorial.md", b"   \n\t\n  ")
        .unwrap();

    // Problem A: older mtime, rich markdown heading + emphasis.
    ws.create_problem_with_options(
        "p-alpha",
        "Alpha Problem",
        &CreateProblemOptions {
            sources: vec![ProblemSource {
                platform: "codeforces".into(),
                id: "2000A".into(),
                url: None,
                difficulty: None,
            }],
            tags: vec!["dp".into()],
            difficulty: Some(Difficulty::Medium),
        },
    )
    .unwrap();
    ws.write(
        "problems/p-alpha/editorial.md",
        "## 思路\n\n使用 **单调栈** 维护 *前缀最小值* 即可在 $O(n)$ 内完成。\n第三行不应进入摘要。\n"
            .as_bytes(),
    )
    .unwrap();

    // Problem B: newer mtime, long line to test 140-char cap.
    ws.create_problem_with_options(
        "p-beta",
        "Beta Problem",
        &CreateProblemOptions {
            sources: vec![],
            tags: vec!["graphs".into()],
            difficulty: Some(Difficulty::Hard),
        },
    )
    .unwrap();
    let long_body = format!("# 结论\n{}", "一二三四五六七八九十".repeat(20));
    ws.write("problems/p-beta/editorial.md", long_body.as_bytes())
        .unwrap();

    // Problem C: same mtime as p-beta to verify tie-break by problem_id ascending (`p-beta` < `p-gamma`).
    ws.create_problem_with_options("p-gamma", "Gamma Problem", &CreateProblemOptions::default())
        .unwrap();
    ws.write(
        "problems/p-gamma/editorial.md",
        b"> Key observation\n- Use `DFS` order.\n",
    )
    .unwrap();

    // Set deterministic mtimes: p-alpha older, p-beta and p-gamma newer & tied.
    let older = UNIX_EPOCH + Duration::from_secs(1_732_000_000);
    let newer = UNIX_EPOCH + Duration::from_secs(1_732_500_000);
    fs::File::options()
        .write(true)
        .open(dir.path().join("problems/p-alpha/editorial.md"))
        .unwrap()
        .set_modified(older)
        .unwrap();
    fs::File::options()
        .write(true)
        .open(dir.path().join("problems/p-beta/editorial.md"))
        .unwrap()
        .set_modified(newer)
        .unwrap();
    fs::File::options()
        .write(true)
        .open(dir.path().join("problems/p-gamma/editorial.md"))
        .unwrap()
        .set_modified(newer)
        .unwrap();

    let list = ws.list_editorials().unwrap();
    let ids: Vec<&str> = list.iter().map(|e| e.problem_id.as_str()).collect();
    assert_eq!(ids, vec!["p-beta", "p-gamma", "p-alpha"]);

    // Verify p-beta (capped at 140 chars, ends with ellipsis).
    let beta = &list[0];
    assert_eq!(beta.title, "Beta Problem");
    assert_eq!(beta.difficulty, Some(Difficulty::Hard));
    assert_eq!(beta.tags, vec!["graphs"]);
    assert!(beta.excerpt.chars().count() <= 140);
    assert!(beta.excerpt.ends_with('…'));
    assert!(beta.excerpt.starts_with("结论 "));
    assert!(beta.updated_at.ends_with('Z'));

    // Verify p-gamma (blockquote & list & inline code stripped).
    let gamma = &list[1];
    assert_eq!(gamma.excerpt, "Key observation Use DFS order.");
    assert_eq!(gamma.updated_at, beta.updated_at);

    // Verify p-alpha (heading `#`, `**`, `*` stripped, third line omitted).
    let alpha = &list[2];
    assert_eq!(alpha.title, "Alpha Problem");
    assert_eq!(alpha.difficulty, Some(Difficulty::Medium));
    assert_eq!(alpha.sources.len(), 1);
    assert_eq!(
        alpha.excerpt,
        "思路 使用 单调栈 维护 前缀最小值 即可在 $O(n)$ 内完成。"
    );
    assert!(alpha.updated_at < beta.updated_at);
}

#[test]
fn training_bindings_round_trip_and_read_only() {
    use xcpc_domain::{BoundProblem, ContestBinding, TrainingBindings};

    let (dir, ws) = workspace();
    assert_eq!(
        ws.read_training_bindings().unwrap(),
        TrainingBindings::default()
    );

    let mut bindings = TrainingBindings::default();
    let mut binding = ContestBinding {
        url: "https://codeforces.com/gym/104090".into(),
        ..Default::default()
    };
    binding.problems.insert(
        "A".into(),
        BoundProblem {
            url: "https://codeforces.com/gym/104090/problem/A".into(),
            platform: Some("codeforces".into()),
            id: Some("104090A".into()),
            manual: false,
        },
    );
    bindings.contests.insert("board::c1".into(), binding);
    ws.write_training_bindings(&bindings).unwrap();
    assert_eq!(ws.read_training_bindings().unwrap(), bindings);
    assert!(dir.path().join("training/bindings.json").is_file());

    let ro = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(ro.read_training_bindings().unwrap(), bindings);
    assert_eq!(
        ro.write_training_bindings(&TrainingBindings::default())
            .unwrap_err()
            .code(),
        "read_only"
    );
}

#[test]
fn init_training_workspace_lazily_creates_authoring_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("competitor-ws");
    let ws = init_training_workspace(&target, None).unwrap();

    // Base workspace files exist, but empty problems/, contests/, and templates/ are NOT created upfront.
    assert!(target.join("workspace.toml").is_file());
    assert!(target.join(".gitignore").is_file());
    assert!(target.join("AGENTS.md").is_file());
    assert!(!target.join("templates").exists());
    assert!(!target.join("problems").exists());
    assert!(!target.join("contests").exists());

    // Listing and indexing work seamlessly when problems/, contests/, and templates/ are absent.
    assert!(ws.list_problems().unwrap().is_empty());
    assert!(ws.list_contests().unwrap().is_empty());
    let index = WorkspaceIndex::scan(&ws).unwrap();
    assert!(index.problems().is_empty());
    assert!(index.contests().is_empty());

    // Creating a problem lazily creates problems/<id>/... and seeds the default statement template.
    let prob = ws.create_problem("a-plus-b", "A + B").unwrap();
    assert_eq!(prob.id, "a-plus-b");
    assert!(target.join("problems/a-plus-b/problem.toml").is_file());
    assert!(target.join("templates/olymp-classic.typ").is_file());
    assert!(!target.join("templates/trd-compact.typ").exists());
    assert!(!target.join("contests").exists());

    // Composing a contest lazily creates contests/<id>/contest.toml
    let contest = ws
        .compose_contest("round-1", &["a-plus-b".into()], None)
        .unwrap();
    assert_eq!(contest.id, "round-1");
    assert!(target.join("contests/round-1/contest.toml").is_file());
}

#[test]
fn training_difficulty_round_trips_preserving_comments() {
    let (dir, ws) = workspace();
    assert!(ws.read_training_difficulties().unwrap().is_empty());

    ws.set_training_difficulty(
        &["Codeforces:1999A".into(), "board:icpc/b".into()],
        Some(Difficulty::Hard),
    )
    .unwrap();
    let raw = fs::read_to_string(dir.path().join("training/difficulty.toml")).unwrap();
    let with_comment = format!("# my ratings\n{raw}");
    fs::write(dir.path().join("training/difficulty.toml"), with_comment).unwrap();

    ws.set_training_difficulty(&["board:icpc/b".into()], None)
        .unwrap();
    ws.set_training_difficulty(&["atcoder:abc350_g".into()], Some(Difficulty::VeryHard))
        .unwrap();
    let map = ws.read_training_difficulties().unwrap();
    assert_eq!(map.get("codeforces:1999a"), Some(&Difficulty::Hard));
    assert_eq!(map.get("atcoder:abc350_g"), Some(&Difficulty::VeryHard));
    assert!(!map.contains_key("board:icpc/b"));
    let raw = fs::read_to_string(dir.path().join("training/difficulty.toml")).unwrap();
    assert!(raw.starts_with("# my ratings"), "{raw}");

    fs::write(
        dir.path().join("training/difficulty.toml"),
        "[problems]\n\"x:y\" = 9\n",
    )
    .unwrap();
    assert_eq!(
        ws.read_training_difficulties().unwrap_err().code(),
        "invalid_file"
    );

    let ro = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(
        ro.set_training_difficulty(&["x:y".into()], Some(Difficulty::Easy))
            .unwrap_err()
            .code(),
        "read_only"
    );
}

#[test]
fn vp_session_crud_id_validation_sorting_and_unknown_fields() {
    let (dir, ws) = workspace();

    for bad in [
        "",
        "../escape",
        "a/b",
        "a\\b",
        "vp:colon",
        "-leading",
        ".hidden",
    ] {
        assert!(
            check_vp_session_id(bad).is_err(),
            "should reject invalid VP session id {bad:?}"
        );
    }
    assert!(check_vp_session_id("vp-20261205-143012-a1b2c3").is_ok());
    assert_eq!(sanitize_vp_session_id("vp:a1b2c3"), "vp-a1b2c3");

    let mut extra = BTreeMap::new();
    extra.insert("future_note".to_owned(), serde_json::json!("kept"));
    let session = WorkspaceVpSessionFile {
        schema_version: 1,
        id: "vp-20261205-143012-a1b2c3".to_owned(),
        contest_id: "srk:icpc-2025-shanghai".to_owned(),
        contest_title: "ICPC Shanghai 2025".to_owned(),
        team_name: "MyTeam".to_owned(),
        started_at: 1_764_916_212,
        ended_at: Some(1_764_934_212),
        elapsed_seconds: 18_000,
        apply_freeze: true,
        rule_set: "original".to_owned(),
        final_rank: Some(42),
        final_medal: Some("gold".to_owned()),
        solved_count: 2,
        penalty_minutes: 120,
        runs: vec![
            WorkspaceVpRun {
                id: "run-02".to_owned(),
                problem_index: 1,
                timestamp_seconds: 900,
                status: "AC".to_owned(),
                source: "manual".to_owned(),
                external_run_id: None,
                extra: BTreeMap::new(),
            },
            WorkspaceVpRun {
                id: "run-01".to_owned(),
                problem_index: 0,
                timestamp_seconds: 420,
                status: "WA".to_owned(),
                source: "manual".to_owned(),
                external_run_id: None,
                extra: BTreeMap::from([("x_custom".to_owned(), serde_json::json!(7))]),
            },
            WorkspaceVpRun {
                id: "run-00".to_owned(),
                problem_index: 0,
                timestamp_seconds: 420,
                status: "AC".to_owned(),
                source: "manual".to_owned(),
                external_run_id: None,
                extra: BTreeMap::new(),
            },
        ],
        extra,
    };

    ws.write_vp_session(&session).unwrap();
    let loaded = ws
        .read_vp_session("vp-20261205-143012-a1b2c3")
        .unwrap()
        .expect("session should exist");
    assert_eq!(
        loaded.extra.get("future_note"),
        Some(&serde_json::json!("kept"))
    );
    let run_ids: Vec<&str> = loaded.runs.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(run_ids, vec!["run-00", "run-01", "run-02"]);
    assert_eq!(
        loaded.runs[1].extra.get("x_custom"),
        Some(&serde_json::json!(7))
    );

    let all = ws.list_vp_sessions().unwrap();
    assert_eq!(all.len(), 1);
    assert!(ws.has_vp_session_files());

    let ro = Workspace::open(dir.path(), true).unwrap();
    assert_eq!(
        ro.write_vp_session(&session).unwrap_err().code(),
        "read_only"
    );
    assert_eq!(
        ro.delete_vp_session(&session.id).unwrap_err().code(),
        "read_only"
    );

    assert!(ws.delete_vp_session(&session.id).unwrap());
    assert!(!ws.delete_vp_session(&session.id).unwrap());
    assert!(ws.list_vp_sessions().unwrap().is_empty());
}

#[test]
fn workspace_profile_and_info_toml_preserve_comments_and_exclude_machine_local() {
    let dir = tempfile::tempdir().unwrap();
    let training_ws = init_training_workspace(dir.path().join("training"), None).unwrap();
    assert!(training_ws.root().join(".xcpc/profile.toml").is_file());
    assert!(!training_ws.gitignore_ignores_whole_xcpc());

    let authoring_ws = init_workspace(dir.path().join("authoring")).unwrap();
    assert!(!authoring_ws.root().join(".xcpc/profile.toml").exists());

    // `.gitignore` detector handles whole `.xcpc/` vs `.xcpc/cache/` and negation.
    assert!(gitignore_text_ignores_whole_xcpc("build/\n.xcpc/\n"));
    assert!(gitignore_text_ignores_whole_xcpc("/.xcpc\n"));
    assert!(!gitignore_text_ignores_whole_xcpc("build/\n.xcpc/cache/\n"));
    assert!(!gitignore_text_ignores_whole_xcpc(".xcpc/\n!.xcpc/\n"));

    // Preserve comments & unknown fields on `profile.toml` write-back, and strip machine-local keys.
    let initial = "\
# user top comment
schema_version = 1
custom_flag = \"keep-me\"

[practice]
# practice comment
root_dir = \"/secret/local/path\"
editor_command = \"/usr/bin/my-editor {file}\"
";
    let profile = WorkspaceProfile {
        schema_version: Some(1),
        practice: Some(WorkspacePracticeProfile {
            path_template_contest: Some("{platform}/{contest}/{index}".to_owned()),
            editor_preset: Some("nvim".to_owned()),
            ..Default::default()
        }),
        appearance: Some(WorkspaceAppearanceProfile {
            theme_preset: Some("indigo-dusk".to_owned()),
            language: Some("zh-CN".to_owned()),
            ..Default::default()
        }),
        accounts: BTreeMap::from([("codeforces".to_owned(), "tourist".to_owned())]),
        extensions: Some(WorkspaceExtensionsProfile {
            repos: vec![WorkspaceExtensionRepo {
                name: "Official".to_owned(),
                url: "https://example.com/index.json".to_owned(),
            }],
            plugins: vec![WorkspaceExtensionPlugin {
                id: "luogu".to_owned(),
                enabled: true,
            }],
        }),
    };
    let rendered = write_workspace_profile_toml(Some(initial), &profile).unwrap();
    assert!(rendered.contains("# user top comment"), "{rendered}");
    assert!(rendered.contains("custom_flag = \"keep-me\""), "{rendered}");
    assert!(!rendered.contains("root_dir"), "{rendered}");
    assert!(!rendered.contains("editor_command"), "{rendered}");
    let reparsed = parse_workspace_profile(&rendered).unwrap();
    assert_eq!(
        reparsed.accounts.get("codeforces").map(String::as_str),
        Some("tourist")
    );
    assert_eq!(
        reparsed
            .appearance
            .as_ref()
            .and_then(|a| a.theme_preset.as_deref()),
        Some("indigo-dusk")
    );

    // `info.toml` skips `local_board` and preserves comments + unknown keys.
    let info_cfg = WorkspaceInfoConfig {
        schema_version: Some(1),
        sources: vec![
            WorkspaceInfoSource {
                id: "local:1".to_owned(),
                kind: "local_board".to_owned(),
                name: "Local".to_owned(),
                url: "/tmp/a.srk.json".to_owned(),
                enabled: true,
                ttl_seconds: None,
                filter: None,
                config_json: None,
            },
            WorkspaceInfoSource {
                id: "feed:blog".to_owned(),
                kind: "feed_url".to_owned(),
                name: "Blog".to_owned(),
                url: "https://example.com/rss.xml".to_owned(),
                enabled: true,
                ttl_seconds: Some(1800),
                filter: Some(WorkspaceInfoSourceFilter {
                    exclude_keywords: vec!["ad".to_owned()],
                    include_keywords: Vec::new(),
                }),
                config_json: None,
            },
        ],
        custom_nav: vec![WorkspaceCustomNavEntry {
            id: "nav-1".to_owned(),
            category: "Tools".to_owned(),
            title: "QOJ".to_owned(),
            url: "https://qoj.ac".to_owned(),
            description: "Archive".to_owned(),
            tags: vec!["oj".to_owned()],
        }],
    };
    let rendered_info =
        write_workspace_info_toml(Some("# info comment\nkeep = 42\n"), &info_cfg).unwrap();
    assert!(rendered_info.contains("# info comment"), "{rendered_info}");
    assert!(rendered_info.contains("keep = 42"), "{rendered_info}");
    assert!(!rendered_info.contains("local_board"), "{rendered_info}");
    let parsed_info = parse_workspace_info_config(&rendered_info).unwrap();
    assert_eq!(parsed_info.sources.len(), 1);
    assert_eq!(parsed_info.sources[0].id, "feed:blog");
    assert_eq!(parsed_info.custom_nav.len(), 1);
    assert_eq!(parsed_info.custom_nav[0].title, "QOJ");
}

#[test]
fn resolve_practice_template_three_tier_priority() {
    let tmp = tempfile::tempdir().unwrap();
    let practice_root = tmp.path().join("ws/practice");
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&practice_root).unwrap();
    fs::create_dir_all(data_dir.join("practice")).unwrap();

    // Tier 3: builtin
    let r3 = resolve_practice_template(Some(&practice_root), Some(&data_dir));
    assert_eq!(r3.source, PracticeTemplateSource::Builtin);
    assert_eq!(r3.content, DEFAULT_PRACTICE_SKELETON);

    // Tier 2: global
    let global_path = global_practice_template_path(&data_dir);
    fs::write(&global_path, "// global template\n").unwrap();
    let r2 = resolve_practice_template(Some(&practice_root), Some(&data_dir));
    assert_eq!(
        r2.source,
        PracticeTemplateSource::Global(global_path.clone())
    );
    assert_eq!(r2.content, "// global template\n");

    // Tier 1: workspace overrides global
    let ws_path = workspace_practice_template_path(&practice_root);
    fs::write(&ws_path, "// workspace template\n").unwrap();
    let r1 = resolve_practice_template(Some(&practice_root), Some(&data_dir));
    assert_eq!(
        r1.source,
        PracticeTemplateSource::Workspace(ws_path.clone())
    );
    assert_eq!(r1.content, "// workspace template\n");

    // Empty workspace template falls back to global
    fs::write(&ws_path, "   \n").unwrap();
    let r_fallback = resolve_practice_template(Some(&practice_root), Some(&data_dir));
    assert_eq!(
        r_fallback.source,
        PracticeTemplateSource::Global(global_path)
    );
}

#[test]
fn workspace_agents_md_reflects_shared_tool_core_and_portable_layout() {
    assert!(WORKSPACE_AGENTS_MD.contains("run_practice"));
    assert!(WORKSPACE_AGENTS_MD.contains("stress_practice"));
    assert!(WORKSPACE_AGENTS_MD.contains("training/vp/"));
    assert!(WORKSPACE_AGENTS_MD.contains("practice/"));
    assert!(WORKSPACE_AGENTS_MD.contains("template.cpp"));
    assert!(WORKSPACE_AGENTS_MD.contains(".xcpc/"));
    assert!(WORKSPACE_AGENTS_MD.contains("cache/"));
}

#[test]
fn write_atomic_overwrites_existing_file_and_cleans_up_temp() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("state.toml");

    write_atomic(&target, b"version = 1\n").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"version = 1\n");

    write_atomic(&target, b"version = 2\n").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"version = 2\n");

    let entries: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries, ["state.toml"]);
}

#[cfg(unix)]
#[test]
fn resolve_rejects_dangling_relative_symlink_escapes() {
    use std::os::unix::fs::symlink;

    let (dir, ws) = workspace();
    symlink("../../outside/evil.zip", dir.path().join("dangling-out")).unwrap();
    assert_eq!(
        ws.resolve("dangling-out").unwrap_err().code(),
        "path_escape"
    );

    // Dangling relative symlink staying inside workspace resolves to its normalized destination.
    symlink("build/future.zip", dir.path().join("dangling-in")).unwrap();
    let resolved = ws.resolve("dangling-in").unwrap();
    assert_eq!(resolved, ws.root().join("build/future.zip"));
}

#[test]
fn check_writable_rejects_directory_level_frozen_and_archived_entities() {
    let (dir, ws) = workspace();
    freeze(&ws);

    // Archived contest
    fs::create_dir_all(dir.path().join("contests/arch-c")).unwrap();
    fs::write(
        dir.path().join("contests/arch-c/contest.toml"),
        "name = \"Archived\"\narchived = true\n",
    )
    .unwrap();

    // Frozen & archived TRDs
    fs::create_dir_all(dir.path().join("trds/frozen-t")).unwrap();
    fs::write(
        dir.path().join("trds/frozen-t/trd.toml"),
        "name = \"Frozen TRD\"\nfrozen = true\n",
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("trds/arch-t")).unwrap();
    fs::write(
        dir.path().join("trds/arch-t/trd.toml"),
        "name = \"Archived TRD\"\narchived = true\n",
    )
    .unwrap();

    assert_eq!(
        ws.check_writable("contests/old").unwrap_err().code(),
        "contest_frozen"
    );
    assert_eq!(
        ws.check_writable("contests/arch-c").unwrap_err().code(),
        "contest_archived"
    );
    assert_eq!(
        ws.check_writable("trds/frozen-t").unwrap_err().code(),
        "trd_frozen"
    );
    assert_eq!(
        ws.check_writable("trds/arch-t").unwrap_err().code(),
        "trd_archived"
    );
    // Mutable contest directory stays writable.
    assert!(ws.check_writable("contests/live").is_ok());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        symlink(
            dir.path().join("contests/old"),
            dir.path().join("link-frozen-c"),
        )
        .unwrap();
        symlink(
            dir.path().join("contests/arch-c"),
            dir.path().join("link-arch-c"),
        )
        .unwrap();
        symlink(
            dir.path().join("trds/frozen-t"),
            dir.path().join("link-frozen-t"),
        )
        .unwrap();
        symlink(
            dir.path().join("trds/arch-t"),
            dir.path().join("link-arch-t"),
        )
        .unwrap();

        assert_eq!(
            ws.check_writable("link-frozen-c").unwrap_err().code(),
            "contest_frozen"
        );
        assert_eq!(
            ws.check_writable("link-frozen-c/new.zip")
                .unwrap_err()
                .code(),
            "contest_frozen"
        );
        assert_eq!(
            ws.check_writable("link-arch-c/new.zip").unwrap_err().code(),
            "contest_archived"
        );
        assert_eq!(
            ws.check_writable("link-frozen-t").unwrap_err().code(),
            "trd_frozen"
        );
        assert_eq!(
            ws.check_writable("link-frozen-t/new.typ")
                .unwrap_err()
                .code(),
            "trd_frozen"
        );
        assert_eq!(
            ws.check_writable("link-arch-t/new.typ").unwrap_err().code(),
            "trd_archived"
        );
    }
}

#[test]
fn concurrent_freeze_commit_yields_one_ok_and_one_already_frozen_with_intact_snapshot() {
    let (dir, ws) = workspace();

    let barrier = std::sync::Barrier::new(2);
    let results: Vec<Result<Contest>> = std::thread::scope(|s| {
        let h1 = s.spawn(|| {
            let ws1 = Workspace::open(dir.path(), false).unwrap();
            barrier.wait();
            ws1.freeze_commit_with_templates("live", b"%PDF-1.4\n", None, None, None)
        });
        let h2 = s.spawn(|| {
            let ws2 = Workspace::open(dir.path(), false).unwrap();
            barrier.wait();
            ws2.freeze_commit_with_templates("live", b"%PDF-1.4\n", None, None, None)
        });
        vec![h1.join().unwrap(), h2.join().unwrap()]
    });

    let ok_count = results.iter().filter(|r| r.is_ok()).count();
    let already_frozen_count = results
        .iter()
        .filter(|r| matches!(r, Err(Error::AlreadyFrozen(id)) if id == "live"))
        .count();
    assert_eq!(ok_count, 1, "expected exactly 1 Ok, got {results:?}");
    assert_eq!(
        already_frozen_count, 1,
        "expected exactly 1 AlreadyFrozen, got {results:?}"
    );

    let contest = ws.load_contest("live").unwrap();
    assert!(contest.meta.frozen);
    assert!(dir.path().join("contests/live/snapshot/live.pdf").is_file());
    assert!(
        dir.path()
            .join("contests/live/snapshot/A/problem.toml")
            .is_file()
    );
    assert!(dir.path().join(WORKSPACE_LOCKS_DIR).is_dir());
}

#[test]
fn concurrent_append_training_log_retains_all_entries() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    let threads = 4usize;
    let per_thread = 15usize;
    let barrier = std::sync::Barrier::new(threads);

    std::thread::scope(|s| {
        for t in 0..threads {
            let b = &barrier;
            let root = dir.path();
            s.spawn(move || {
                let ws_t = Workspace::open(root, false).unwrap();
                b.wait();
                for i in 0..per_thread {
                    let entry = TrainingLogEntry::for_problem(
                        "2026-12-23T00:00:00Z",
                        Some(format!("p-{t}-{i}")),
                        None,
                        xcpc_domain::TrainingLogStatus::Ac,
                    );
                    ws_t.append_training_log(&entry).unwrap();
                }
            });
        }
    });

    let logs = ws.read_training_logs().unwrap();
    assert_eq!(logs.len(), threads * per_thread);
    let ids: HashSet<String> = logs.into_iter().filter_map(|e| e.problem_id).collect();
    for t in 0..threads {
        for i in 0..per_thread {
            assert!(ids.contains(&format!("p-{t}-{i}")));
        }
    }
}

#[cfg(unix)]
#[test]
fn freeze_commit_rejects_symlinks_inside_problem_tree() {
    use std::os::unix::fs::symlink;

    let tmp = tempfile::tempdir().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    ws.create_problem("sym-prob", "Symlink Problem").unwrap();
    ws.write(
        "problems/sym-prob/statement.md",
        b"Body.\n\n## Input\n\nx\n\n## Output\n\ny\n",
    )
    .unwrap();
    ws.write(
        "contests/c-sym/contest.toml",
        br#"name = "Symlink Contest"
language = "english"

[[problem]]
id = "sym-prob"
label = "A"
"#,
    )
    .unwrap();

    let outside = tmp.path().join("outside-secret.txt");
    fs::write(&outside, b"secret").unwrap();
    fs::create_dir_all(ws.root().join("problems/sym-prob/solutions")).unwrap();
    symlink(
        &outside,
        ws.root().join("problems/sym-prob/solutions/leak.cpp"),
    )
    .unwrap();

    let err = ws.freeze_commit("c-sym", b"%PDF-1.7", None).unwrap_err();
    assert_eq!(err.code(), "path_escape", "unexpected error: {err:?}");
}

#[test]
fn freeze_commit_copies_headers_resources_and_custom_attachments_and_diffs_classify() {
    let (_dir, ws) = workspace();

    // Problem-root C/C++ headers across all supported extensions.
    ws.write("problems/two-sum/common.h", b"#pragma once\n// h\n")
        .unwrap();
    ws.write("problems/two-sum/common.hpp", b"#pragma once\n// hpp\n")
        .unwrap();
    ws.write("problems/two-sum/defs.hh", b"#pragma once\n// hh\n")
        .unwrap();
    ws.write("problems/two-sum/util.hxx", b"#pragma once\n// hxx\n")
        .unwrap();

    // Nested `resources/` files.
    ws.write("problems/two-sum/resources/dict.txt", b"alpha\nbeta\n")
        .unwrap();
    ws.write("problems/two-sum/resources/sub/data.bin", b"\x00\x01\x02")
        .unwrap();

    // Custom-path `[[attachment]]` files outside `attachments/`.
    ws.write("problems/two-sum/tools/helper.py", b"print('v1')\n")
        .unwrap();
    ws.write("problems/two-sum/handout.txt", b"hint v1\n")
        .unwrap();
    let orig_meta = ws.read_text("problems/two-sum/problem.toml").unwrap();
    let updated_meta = format!(
        "{orig_meta}\n[[attachment]]\nfile = \"tools/helper.py\"\n\n[[attachment]]\nfile = \"handout.txt\"\n"
    );
    ws.write("problems/two-sum/problem.toml", updated_meta.as_bytes())
        .unwrap();

    // Stray scratch files and binaries must NOT be copied into snapshots.
    ws.write("problems/two-sum/scratch.tmp", b"ignore me\n")
        .unwrap();
    ws.write("problems/two-sum/a.out", b"\x7fELF").unwrap();
    ws.write("problems/two-sum/stray/junk.txt", b"ignore dir\n")
        .unwrap();

    ws.freeze_commit("live", b"%PDF-1.7\n", None).unwrap();

    let snap_a = ws.root().join("contests/live/snapshot/A");
    for (rel, expected) in [
        ("common.h", b"#pragma once\n// h\n".as_slice()),
        ("common.hpp", b"#pragma once\n// hpp\n".as_slice()),
        ("defs.hh", b"#pragma once\n// hh\n".as_slice()),
        ("util.hxx", b"#pragma once\n// hxx\n".as_slice()),
        ("resources/dict.txt", b"alpha\nbeta\n".as_slice()),
        ("resources/sub/data.bin", b"\x00\x01\x02".as_slice()),
        ("tools/helper.py", b"print('v1')\n".as_slice()),
        ("handout.txt", b"hint v1\n".as_slice()),
    ] {
        assert_eq!(
            fs::read(snap_a.join(rel)).unwrap(),
            expected,
            "snapshot must copy {rel}"
        );
    }
    for excluded in ["scratch.tmp", "a.out", "stray"] {
        assert!(
            !snap_a.join(excluded).exists(),
            "snapshot must exclude stray file/dir {excluded}"
        );
    }

    // Immediately after freeze, unfreeze_diff reports no differences.
    assert!(ws.unfreeze_diff("live").unwrap().is_empty());

    // 1. Modifying a problem-root header -> PackageChanged.
    ws.write("problems/two-sum/common.hpp", b"#pragma once\n// hpp v2\n")
        .unwrap();
    let diffs = ws.unfreeze_diff("live").unwrap();
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].kinds, vec![DiffKind::PackageChanged]);
    assert_eq!(diffs[0].changed_files, vec!["common.hpp".to_owned()]);
    ws.write("problems/two-sum/common.hpp", b"#pragma once\n// hpp\n")
        .unwrap();

    // 2. Modifying a `resources/` file -> PackageChanged.
    ws.write("problems/two-sum/resources/sub/data.bin", b"\x09\x08")
        .unwrap();
    let diffs = ws.unfreeze_diff("live").unwrap();
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].kinds, vec![DiffKind::PackageChanged]);
    assert_eq!(
        diffs[0].changed_files,
        vec!["resources/sub/data.bin".to_owned()]
    );
    ws.write("problems/two-sum/resources/sub/data.bin", b"\x00\x01\x02")
        .unwrap();

    // 3. Modifying custom-path `[[attachment]]` files -> AttachmentsChanged.
    ws.write("problems/two-sum/tools/helper.py", b"print('v2')\n")
        .unwrap();
    ws.write("problems/two-sum/handout.txt", b"hint v2\n")
        .unwrap();
    let diffs = ws.unfreeze_diff("live").unwrap();
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].kinds, vec![DiffKind::AttachmentsChanged]);
    assert_eq!(
        diffs[0].changed_files,
        vec!["handout.txt".to_owned(), "tools/helper.py".to_owned()]
    );
}

#[test]
fn freeze_commit_rejects_escaping_custom_attachment_paths() {
    for bad_path in ["../outside.txt", "/etc/passwd"] {
        let (_dir, ws) = workspace();
        let orig_meta = ws.read_text("problems/two-sum/problem.toml").unwrap();
        let updated_meta = format!("{orig_meta}\n[[attachment]]\nfile = {bad_path:?}\n");
        ws.write("problems/two-sum/problem.toml", updated_meta.as_bytes())
            .unwrap();

        let err = ws.freeze_commit("live", b"%PDF-1.7\n", None).unwrap_err();
        assert_eq!(
            err.code(),
            "path_escape",
            "expected path_escape for {bad_path:?}, got {err:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn freeze_commit_rejects_symlinked_custom_attachment_paths() {
    use std::os::unix::fs::symlink;

    // 1. Leaf symlink custom attachment.
    {
        let tmp = tempfile::tempdir().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        ws.create_problem("att-sym", "Symlink Attachment").unwrap();
        ws.write(
            "contests/c-att/contest.toml",
            b"name = \"Att\"\n\n[[problem]]\nid = \"att-sym\"\nlabel = \"A\"\n",
        )
        .unwrap();
        let orig = ws.read_text("problems/att-sym/problem.toml").unwrap();
        ws.write(
            "problems/att-sym/problem.toml",
            format!("{orig}\n[[attachment]]\nfile = \"tools/link.txt\"\n").as_bytes(),
        )
        .unwrap();

        let outside = tmp.path().join("secret.txt");
        fs::write(&outside, b"secret").unwrap();
        fs::create_dir_all(ws.root().join("problems/att-sym/tools")).unwrap();
        symlink(&outside, ws.root().join("problems/att-sym/tools/link.txt")).unwrap();

        let err = ws.freeze_commit("c-att", b"%PDF-1.7\n", None).unwrap_err();
        assert_eq!(err.code(), "path_escape", "unexpected error: {err:?}");
    }

    // 2. Intermediate directory symlink custom attachment.
    {
        let tmp = tempfile::tempdir().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        ws.create_problem("att-dir-sym", "Symlink Dir Attachment")
            .unwrap();
        ws.write(
            "contests/c-att-dir/contest.toml",
            b"name = \"AttDir\"\n\n[[problem]]\nid = \"att-dir-sym\"\nlabel = \"A\"\n",
        )
        .unwrap();
        let orig = ws.read_text("problems/att-dir-sym/problem.toml").unwrap();
        ws.write(
            "problems/att-dir-sym/problem.toml",
            format!("{orig}\n[[attachment]]\nfile = \"linked_dir/helper.txt\"\n").as_bytes(),
        )
        .unwrap();

        let outside_dir = tmp.path().join("outside_dir");
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(outside_dir.join("helper.txt"), b"secret").unwrap();
        symlink(
            &outside_dir,
            ws.root().join("problems/att-dir-sym/linked_dir"),
        )
        .unwrap();

        let err = ws
            .freeze_commit("c-att-dir", b"%PDF-1.7\n", None)
            .unwrap_err();
        assert_eq!(err.code(), "path_escape", "unexpected error: {err:?}");
    }
}

#[test]
fn unfreeze_contest_and_set_contest_archived_respect_contest_freeze_lock() {
    use std::sync::mpsc;
    use std::time::Duration;

    let (dir, ws) = workspace();
    ws.freeze_commit("live", b"%PDF-1.4\n", None).unwrap();

    // 1. `set_contest_archived` blocks while `contest-freeze-live` lock is held.
    let guard = ws.lock_scope("contest-freeze-live").unwrap();
    let (tx_start, rx_start) = mpsc::channel();
    let (tx_done, rx_done) = mpsc::channel();
    let root = dir.path().to_path_buf();
    let handle = std::thread::spawn(move || {
        let ws2 = Workspace::open(&root, false).unwrap();
        tx_start.send(()).unwrap();
        let res = ws2.set_contest_archived("live", true);
        tx_done.send(res).unwrap();
    });
    rx_start.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        rx_done.recv_timeout(Duration::from_millis(80)).is_err(),
        "set_contest_archived must wait for contest-freeze-live advisory lock"
    );
    drop(guard);
    let archived = rx_done
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    handle.join().unwrap();
    assert!(archived.archived);

    ws.set_contest_archived("live", false).unwrap();

    // 2. `unfreeze_contest` blocks while `contest-freeze-live` lock is held.
    let guard = ws.lock_scope("contest-freeze-live").unwrap();
    let (tx_start, rx_start) = mpsc::channel();
    let (tx_done, rx_done) = mpsc::channel();
    let root = dir.path().to_path_buf();
    let handle = std::thread::spawn(move || {
        let ws2 = Workspace::open(&root, false).unwrap();
        tx_start.send(()).unwrap();
        let res = ws2.unfreeze_contest("live");
        tx_done.send(res).unwrap();
    });
    rx_start.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        rx_done.recv_timeout(Duration::from_millis(80)).is_err(),
        "unfreeze_contest must wait for contest-freeze-live advisory lock"
    );
    drop(guard);
    let unfrozen = rx_done
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    handle.join().unwrap();
    assert!(!unfrozen.meta.frozen);
}

#[test]
fn eject_template_bundle_rolls_back_on_write_failure_and_allows_retry() {
    let (dir, ws) = workspace();

    // 1. Mid-stage failure: path collision ("sub" as file + "sub/child.typ" under it)
    // fails while writing companion files into the staging directory.
    let mut bad_bundle = BTreeMap::new();
    bad_bundle.insert("sub".to_owned(), b"file-not-dir".to_vec());
    bad_bundle.insert("sub/child.typ".to_owned(), b"// unreachable".to_vec());
    assert!(
        ws.eject_template_bundle(
            "custom-pack",
            b"#import \"custom-pack/entry.typ\": *\n",
            &bad_bundle
        )
        .is_err()
    );
    assert!(
        !dir.path().join("templates/custom-pack").exists(),
        "failed ejection must not leave companion directory behind"
    );
    assert!(
        !dir.path().join("templates/custom-pack.typ").exists(),
        "failed ejection must not leave entry file behind"
    );
    let leftover_stages: Vec<_> = fs::read_dir(dir.path().join("templates"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tpl-stage-"))
        .collect();
    assert!(
        leftover_stages.is_empty(),
        "failed ejection must clean up staging directories: {leftover_stages:?}"
    );

    // 2. Entry-file write failure after companion directory commit rolls back `templates/<target>/`.
    let mut valid_bundle = BTreeMap::new();
    valid_bundle.insert("entry.typ".to_owned(), b"#let badge = \"V1\"\n".to_vec());
    valid_bundle.insert("sub/part.typ".to_owned(), b"#let p = 1\n".to_vec());
    let injected_err = ws.write_template_bundle_with_entry_writer(
        "templates",
        "custom-pack",
        &valid_bundle,
        |entry_rel| {
            Err(io(
                entry_rel,
                std::io::Error::other("injected entry write failure"),
            ))
        },
    );
    assert!(injected_err.is_err());
    assert!(
        !dir.path().join("templates/custom-pack").exists(),
        "entry write failure must roll back committed companion directory"
    );
    assert!(!dir.path().join("templates/custom-pack.typ").exists());

    // 3. Path traversal in bundle keys is rejected before touching disk.
    let mut traversal_bundle = BTreeMap::new();
    traversal_bundle.insert("../escape.typ".to_owned(), b"bad".to_vec());
    assert_eq!(
        ws.eject_template_bundle("custom-pack", b"// entry", &traversal_bundle)
            .unwrap_err()
            .code(),
        "path_escape"
    );
    assert!(!dir.path().join("templates/custom-pack").exists());

    // 4. Subsequent retry with a valid bundle succeeds cleanly.
    let rel = ws
        .eject_template_bundle(
            "custom-pack",
            b"#import \"custom-pack/entry.typ\": *\n",
            &valid_bundle,
        )
        .unwrap();
    assert_eq!(rel, "templates/custom-pack.typ");
    assert!(dir.path().join("templates/custom-pack/entry.typ").is_file());
    assert!(
        dir.path()
            .join("templates/custom-pack/sub/part.typ")
            .is_file()
    );
}

#[test]
fn multi_file_template_bundle_fork_detach_remove_and_security() {
    let (dir, ws) = workspace();

    let mut bundle_files = BTreeMap::new();
    bundle_files.insert(
        "entry.typ".to_owned(),
        b"#import \"sub/helper.typ\": tag\n".to_vec(),
    );
    bundle_files.insert("sub/helper.typ".to_owned(), b"#let tag = \"OK\"\n".to_vec());
    let entry_src = concat!(
        "// #import \"my-pack/entry.typ\": *\n",
        "/* nested /* #import \"my-pack/entry.typ\": * */ */\n",
        "#let raw_example = `\"my-pack/entry.typ\"`\n",
        "#import \"my-pack/entry.typ\": *\n",
        "#import \"./my-pack/sub/helper.typ\": tag\n",
        "#let unrelated = \"other-my-pack/entry.typ\"\n",
    );
    ws.eject_template_bundle("my-pack", entry_src.as_bytes(), &bundle_files)
        .unwrap();

    // Fork copies companion directory and rewrites only string-literal prefixes.
    let forked_rel = ws.fork_template_bundle("my-pack", "my-fork").unwrap();
    assert_eq!(forked_rel, "templates/my-fork.typ");
    let forked_entry = ws.read_text("templates/my-fork.typ").unwrap();
    assert!(forked_entry.contains("// #import \"my-pack/entry.typ\": *"));
    assert!(forked_entry.contains("`\"my-pack/entry.typ\"`"));
    assert!(forked_entry.contains("#import \"my-fork/entry.typ\": *"));
    assert!(forked_entry.contains("#import \"./my-fork/sub/helper.typ\": tag"));
    assert!(forked_entry.contains("#let unrelated = \"other-my-pack/entry.typ\""));
    assert!(dir.path().join("templates/my-fork/entry.typ").is_file());
    assert!(
        dir.path()
            .join("templates/my-fork/sub/helper.typ")
            .is_file()
    );

    // Detach copies companion directory into `contests/<id>/template/` and rewrites to `template/`.
    ws.write(
        "contests/multi-c/contest.toml",
        b"name = \"Multi\"\ntemplate = \"my-pack\"\n",
    )
    .unwrap();
    let detached_rel = ws.detach_contest_template("multi-c").unwrap();
    assert_eq!(detached_rel, "contests/multi-c/template.typ");
    let detached_entry = ws.read_text("contests/multi-c/template.typ").unwrap();
    assert!(detached_entry.contains("#import \"template/entry.typ\": *"));
    assert!(detached_entry.contains("#import \"./template/sub/helper.typ\": tag"));
    assert!(
        dir.path()
            .join("contests/multi-c/template/entry.typ")
            .is_file()
    );
    assert!(
        dir.path()
            .join("contests/multi-c/template/sub/helper.typ")
            .is_file()
    );

    // Removing detached template cleans up both `template.typ` and `template/`.
    ws.remove_contest_template("multi-c").unwrap();
    assert!(!dir.path().join("contests/multi-c/template.typ").exists());
    assert!(!dir.path().join("contests/multi-c/template").exists());

    // Symlink inside companion directory is rejected on read and fork.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(
            dir.path().join("templates/my-pack.typ"),
            dir.path().join("templates/my-pack/link.typ"),
        )
        .unwrap();
        assert_eq!(
            ws.read_workspace_template_bundle("my-pack")
                .unwrap_err()
                .code(),
            "path_escape"
        );
        assert_eq!(
            ws.fork_template_bundle("my-pack", "blocked-fork")
                .unwrap_err()
                .code(),
            "path_escape"
        );
    }
}

#[test]
fn workspace_index_scan_skips_markdown_bodies_and_frozen_samples() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    ws.create_problem("p1", "Metadata Only Problem").unwrap();
    ws.write("problems/p1/statement.en.md", b"en body").unwrap();
    ws.write("problems/p1/editorial.md", b"editorial body")
        .unwrap();
    ws.write("problems/p1/samples/01.in", b"1\n").unwrap();
    ws.write("problems/p1/samples/01.ans", b"2\n").unwrap();

    // Build a frozen contest snapshot with problem.toml, statement.en.md, editorial.md, and samples.
    ws.write(
        "contests/c-frozen/snapshot/A/problem.toml",
        b"title = \"Snapshot Title\"\n",
    )
    .unwrap();
    ws.write("contests/c-frozen/snapshot/A/statement.en.md", b"snap en")
        .unwrap();
    ws.write("contests/c-frozen/snapshot/A/editorial.md", b"snap ed")
        .unwrap();
    ws.write("contests/c-frozen/snapshot/A/samples/01.in", b"1\n")
        .unwrap();
    ws.write("contests/c-frozen/snapshot/A/samples/01.ans", b"2\n")
        .unwrap();
    ws.write(
        "contests/c-frozen/contest.toml",
        b"name = \"Frozen Contest\"\nlanguage = \"english\"\nfrozen = true\n\n[[problem]]\nlabel = \"A\"\nid = \"p1\"\ntitle = \"Overridden Title\"\n",
    )
    .unwrap();

    // Overwrite Markdown bodies and frozen samples with invalid UTF-8 bytes.
    // Any eager `fs::read_to_string` on startup would fail with InvalidData.
    let invalid_utf8: &[u8] = &[0xff, 0xfe, 0xfd];
    fs::write(dir.path().join("problems/p1/statement.md"), invalid_utf8).unwrap();
    fs::write(dir.path().join("problems/p1/statement.en.md"), invalid_utf8).unwrap();
    fs::write(dir.path().join("problems/p1/editorial.md"), invalid_utf8).unwrap();
    fs::write(
        dir.path()
            .join("contests/c-frozen/snapshot/A/statement.en.md"),
        invalid_utf8,
    )
    .unwrap();
    fs::write(
        dir.path().join("contests/c-frozen/snapshot/A/editorial.md"),
        invalid_utf8,
    )
    .unwrap();
    fs::write(
        dir.path()
            .join("contests/c-frozen/snapshot/A/samples/01.in"),
        invalid_utf8,
    )
    .unwrap();
    fs::write(
        dir.path()
            .join("contests/c-frozen/snapshot/A/samples/01.ans"),
        invalid_utf8,
    )
    .unwrap();

    let idx = WorkspaceIndex::scan(&ws).unwrap();
    let p1 = idx
        .problem("p1")
        .expect("p1 must be indexed without reading Markdown bodies");
    assert_eq!(p1.title, "Metadata Only Problem");
    assert!(p1.has_editorial);
    assert_eq!(
        p1.statement_path.as_deref(),
        Some("problems/p1/statement.md")
    );
    assert_eq!(
        idx.statement_path_for("p1", Language::English),
        "problems/p1/statement.en.md"
    );

    let frozen = idx
        .contest_frozen_items("c-frozen")
        .expect("frozen contest must be indexed");
    assert_eq!(frozen.len(), 1);
    assert_eq!(frozen[0].id, "p1");
    assert_eq!(frozen[0].label, "A");
    assert_eq!(frozen[0].title, "Overridden Title");
    assert_eq!(
        frozen[0].statement,
        "contests/c-frozen/snapshot/A/statement.en.md"
    );
    assert_eq!(
        frozen[0].editorial,
        "contests/c-frozen/snapshot/A/editorial.md"
    );

    // Metadata-only text search hits normalized metadata without reading invalid UTF-8 bodies.
    let hits = idx.search_problems(&SearchQuery {
        text: Some("metadata only".into()),
        ..Default::default()
    });
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "p1");
}

#[test]
fn workspace_index_lazy_body_hydration_search_equivalence_and_invalidation() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    // Bucket 0: all tokens match ID.
    ws.create_problem("alpha-beta", "Unrelated Title").unwrap();
    ws.write("problems/alpha-beta/statement.md", b"plain statement")
        .unwrap();

    // Bucket 1: all tokens match title (not ID).
    ws.create_problem("p-title", "Alpha Beta Tree").unwrap();
    ws.write("problems/p-title/statement.md", b"plain statement")
        .unwrap();

    // Bucket 2 (metadata only): tokens split across tags and author.
    ws.create_problem("p-meta", "Graph Task").unwrap();
    let mut p_meta = ws.load_problem_meta("p-meta").unwrap();
    p_meta.author = Some("Beta Author".into());
    p_meta.tags = vec!["alpha".into()];
    ws.save_problem_meta("p-meta", &p_meta).unwrap();
    ws.write("problems/p-meta/statement.md", b"plain statement")
        .unwrap();

    // Bucket 2 (cross-field): token 1 in title, token 2 in statement body.
    ws.create_problem("p-cross", "Alpha Query").unwrap();
    ws.write(
        "problems/p-cross/statement.md",
        b"Uses BETA decomposition on trees.",
    )
    .unwrap();

    // Bucket 2 (editorial only): tokens only in editorial.md.
    ws.create_problem("p-ed", "Editorial Case").unwrap();
    ws.write("problems/p-ed/statement.md", b"plain statement")
        .unwrap();
    ws.write(
        "problems/p-ed/editorial.md",
        b"Combine alpha and beta trick.",
    )
    .unwrap();

    let mut idx = WorkspaceIndex::scan(&ws).unwrap();

    // Multi-token query preserves exact bucket ordering:
    // bucket 0 (alpha-beta), bucket 1 (p-title), bucket 2 sorted by ID (p-cross, p-ed, p-meta).
    let hits: Vec<String> = idx
        .search_problems(&SearchQuery {
            text: Some("alpha   BETA".into()),
            ..Default::default()
        })
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(
        hits,
        vec!["alpha-beta", "p-title", "p-cross", "p-ed", "p-meta"]
    );

    // Body-only and editorial-only queries hydrate and match.
    let body_hits: Vec<String> = idx
        .search_problems(&SearchQuery {
            text: Some("decomposition".into()),
            ..Default::default()
        })
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(body_hits, vec!["p-cross"]);

    let ed_hits: Vec<String> = idx
        .search_problems(&SearchQuery {
            text: Some("trick".into()),
            ..Default::default()
        })
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ed_hits, vec!["p-ed"]);

    // External file edits followed by refresh_path / refresh_problem clear cached body text.
    fs::write(
        dir.path().join("problems/p-cross/statement.md"),
        "Uses gamma centroid technique.",
    )
    .unwrap();
    fs::write(
        dir.path().join("problems/p-ed/editorial.md"),
        "Updated editorial without old keyword.",
    )
    .unwrap();

    idx.refresh_path(&ws, "problems/p-cross/statement.md")
        .unwrap();
    idx.refresh_problem(&ws, "p-ed").unwrap();

    assert!(
        idx.search_problems(&SearchQuery {
            text: Some("decomposition".into()),
            ..Default::default()
        })
        .is_empty()
    );
    assert!(
        idx.search_problems(&SearchQuery {
            text: Some("trick".into()),
            ..Default::default()
        })
        .is_empty()
    );

    let updated: Vec<String> = idx
        .search_problems(&SearchQuery {
            text: Some("alpha centroid".into()),
            ..Default::default()
        })
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(updated, vec!["p-cross"]);
}

#[test]
fn workspace_index_parallel_contests_and_reverse_contest_map_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    ws.create_problem("p1", "Problem 1").unwrap();
    ws.create_problem("p2", "Problem 2").unwrap();
    ws.create_problem("p3", "Problem 3").unwrap();

    // Create 36 contests (>= 32 threshold) to exercise parallel contest scanning.
    for i in 1..=36 {
        let cid = format!("c{i:02}");
        let problems = if i % 2 == 0 {
            vec!["p1".to_owned(), "p2".to_owned()]
        } else {
            vec!["p1".to_owned()]
        };
        ws.compose_contest(&cid, &problems, None).unwrap();
    }
    ws.set_contest_archived("c36", true).unwrap();

    let mut idx = WorkspaceIndex::scan(&ws).unwrap();
    let expected_p1: Vec<String> = (1..=35).map(|i| format!("c{i:02}")).collect();
    let expected_p2: Vec<String> = (1..=34)
        .filter(|i| i % 2 == 0)
        .map(|i| format!("c{i:02}"))
        .collect();
    assert_eq!(idx.problem_contest_ids("p1"), expected_p1);
    assert_eq!(idx.problem_contest_ids("p2"), expected_p2);
    assert!(idx.problem_contest_ids("p3").is_empty());

    let map = idx.problem_contest_map();
    assert_eq!(map.get("p1").unwrap(), &expected_p1);
    assert_eq!(map.get("p2").unwrap(), &expected_p2);
    assert!(!map.contains_key("p3"));

    // Edit contest c05: replace p1 with p3.
    let mut c05 = ws.load_contest("c05").unwrap().meta;
    c05.problems[0].id = "p3".into();
    ws.save_contest_meta("c05", &c05).unwrap();
    idx.refresh_contest(&ws, "c05").unwrap();
    assert!(!idx.problem_contest_ids("p1").contains(&"c05".to_owned()));
    assert_eq!(idx.problem_contest_ids("p3"), vec!["c05"]);

    // Archive c02 via refresh_path -> disappears from reverse map.
    ws.set_contest_archived("c02", true).unwrap();
    idx.refresh_path(&ws, "contests/c02/contest.toml").unwrap();
    assert!(!idx.problem_contest_ids("p1").contains(&"c02".to_owned()));
    assert!(!idx.problem_contest_ids("p2").contains(&"c02".to_owned()));

    // Unarchive c02 -> reappears in sorted order.
    ws.set_contest_archived("c02", false).unwrap();
    idx.refresh_contest(&ws, "c02").unwrap();
    let p2_after = idx.problem_contest_ids("p2");
    assert_eq!(p2_after[0], "c02");
    assert!(p2_after.windows(2).all(|w| w[0] < w[1]));

    // Delete c01 -> removed from reverse map.
    fs::remove_dir_all(dir.path().join("contests/c01")).unwrap();
    idx.refresh_contest(&ws, "c01").unwrap();
    assert!(!idx.problem_contest_ids("p1").contains(&"c01".to_owned()));
    assert!(!idx.problem_contest_map()["p1"].contains(&"c01".to_owned()));
}

#[cfg(unix)]
#[test]
fn workspace_index_symlink_confinement_on_scan_and_lazy_hydration() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let ws = init_workspace(dir.path()).unwrap();

    let outside_secret = outside.path().join("secret.md");
    fs::write(&outside_secret, "topsecret_outside_token").unwrap();

    // 1. Escaping statement symlink during metadata scan is rejected/skipped.
    ws.create_problem("p-escape-stmt", "Escape Stmt").unwrap();
    fs::remove_file(dir.path().join("problems/p-escape-stmt/statement.md")).unwrap();
    symlink(
        &outside_secret,
        dir.path().join("problems/p-escape-stmt/statement.md"),
    )
    .unwrap();

    // 2. Normal problem whose statement.md is swapped to an escaping symlink after scan.
    ws.create_problem("p-swap", "Swap Problem").unwrap();
    ws.write("problems/p-swap/statement.md", b"safe_initial_token")
        .unwrap();

    let mut idx = WorkspaceIndex::scan(&ws).unwrap();
    assert!(idx.problem("p-escape-stmt").is_none());
    assert_eq!(
        idx.refresh_problem(&ws, "p-escape-stmt")
            .unwrap_err()
            .code(),
        "path_escape"
    );
    assert!(idx.problem("p-swap").is_some());

    // Replace p-swap/statement.md with a symlink escaping the workspace before hydration.
    fs::remove_file(dir.path().join("problems/p-swap/statement.md")).unwrap();
    symlink(
        &outside_secret,
        dir.path().join("problems/p-swap/statement.md"),
    )
    .unwrap();

    // Lazy body hydration must refuse to read outside the workspace root.
    let hits = idx.search_problems(&SearchQuery {
        text: Some("topsecret_outside_token".into()),
        ..Default::default()
    });
    assert!(hits.is_empty());
}

#[test]
fn workspace_index_scan_warms_problem_meta_cache_and_refresh_updates_or_evicts() {
    // 1. Serial path (< 32 problems) warms cache and refresh_problem updates/evicts.
    let (dir, ws) = workspace();
    ws.create_problem("p-alpha", "Alpha Title").unwrap();
    ws.create_problem("p-beta", "Beta Title").unwrap();
    ws.clear_caches();
    assert!(ws.problem_meta_cache.lock().unwrap().is_empty());

    let mut idx = WorkspaceIndex::scan(&ws).unwrap();
    assert_eq!(
        ws.problem_meta_cache.lock().unwrap().len(),
        idx.problems().len()
    );
    assert!(
        ws.problem_meta_cache
            .lock()
            .unwrap()
            .contains_key("p-alpha")
    );
    assert!(ws.problem_meta_cache.lock().unwrap().contains_key("p-beta"));
    assert_eq!(
        ws.load_problem_meta("p-alpha").unwrap().title,
        "Alpha Title"
    );

    // Modifying problem.toml on disk invalidates the cached FileStamp.
    let toml_path = dir.path().join("problems/p-alpha/problem.toml");
    let updated = fs::read_to_string(&toml_path)
        .unwrap()
        .replace("Alpha Title", "Alpha Updated Longer");
    fs::write(&toml_path, updated).unwrap();
    assert_eq!(
        ws.load_problem_meta("p-alpha").unwrap().title,
        "Alpha Updated Longer"
    );

    // refresh_problem updates cache entry and evicts when problem directory is deleted.
    let updated2 = fs::read_to_string(&toml_path)
        .unwrap()
        .replace("Alpha Updated Longer", "Alpha Refreshed Via Index");
    fs::write(&toml_path, updated2).unwrap();
    idx.refresh_problem(&ws, "p-alpha").unwrap();
    assert_eq!(
        ws.problem_meta_cache
            .lock()
            .unwrap()
            .get("p-alpha")
            .unwrap()
            .1
            .title,
        "Alpha Refreshed Via Index"
    );

    fs::remove_dir_all(dir.path().join("problems/p-beta")).unwrap();
    idx.refresh_problem(&ws, "p-beta").unwrap();
    assert!(!ws.problem_meta_cache.lock().unwrap().contains_key("p-beta"));

    ws.clear_caches();
    assert!(ws.problem_meta_cache.lock().unwrap().is_empty());

    // 2. Parallel path (>= 32 problems) bulk-populates all problem_meta_cache entries.
    let (_pdir, pws) = workspace();
    for i in 0..36 {
        pws.create_problem(&format!("p-{i:02}"), &format!("Prob {i}"))
            .unwrap();
    }
    pws.clear_caches();
    assert!(pws.problem_meta_cache.lock().unwrap().is_empty());
    let pidx = WorkspaceIndex::scan(&pws).unwrap();
    assert!(pidx.problems().len() >= 36);
    assert_eq!(
        pws.problem_meta_cache.lock().unwrap().len(),
        pidx.problems().len()
    );
    assert_eq!(pws.load_problem_meta("p-35").unwrap().title, "Prob 35");
}

#[test]
fn append_training_log_writes_through_cache_handles_missing_newline_and_suppresses_self_watch() {
    use std::time::Duration;
    use xcpc_domain::{ProblemSource, TrainingLogEntry, TrainingLogStatus};

    let (dir, ws) = workspace();
    let logs_path = dir.path().join("training/logs.jsonl");
    fs::create_dir_all(logs_path.parent().unwrap()).unwrap();

    // Seed file WITHOUT a trailing newline.
    let first = TrainingLogEntry::for_problem(
        "2026-06-01T10:00:00Z",
        None,
        Some(ProblemSource {
            platform: "codeforces".into(),
            id: "1000A".into(),
            url: None,
            difficulty: None,
        }),
        TrainingLogStatus::Todo,
    );
    fs::write(&logs_path, first.to_json_line().unwrap()).unwrap();

    // Warm the cache via read_training_logs_arc.
    let cached_before = ws.read_training_logs_arc().unwrap();
    assert_eq!(cached_before.len(), 1);
    drop(cached_before);

    // Append with watcher wired: should insert missing newline, update cache in place,
    // and suppress the self-append event via FileStamp.
    let (tracked_ws, _watcher, rx) = ws.watch().unwrap();
    let second = TrainingLogEntry::for_problem(
        "2026-06-01T11:00:00Z",
        None,
        Some(ProblemSource {
            platform: "codeforces".into(),
            id: "1000A".into(),
            url: None,
            difficulty: None,
        }),
        TrainingLogStatus::Ac,
    );
    tracked_ws.append_training_log(&second).unwrap();

    // Verify file on disk has 2 valid JSONL lines separated by '\n'.
    let raw = fs::read_to_string(&logs_path).unwrap();
    assert_eq!(raw.lines().count(), 2);
    assert!(raw.ends_with('\n'));

    // Verify cache was updated write-through and matches disk.
    let cached_after = tracked_ws.read_training_logs_arc().unwrap();
    assert_eq!(cached_after.len(), 2);
    assert_eq!(cached_after[1].status, TrainingLogStatus::Ac);

    // Self-append should not surface a WatchEvent for training/logs.jsonl.
    let mut saw_self_event = false;
    let deadline = std::time::Instant::now() + Duration::from_millis(350);
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(WatchEvent::Changed(paths)) if paths.iter().any(|p| p == "training/logs.jsonl") => {
                saw_self_event = true;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(
        !saw_self_event,
        "self-append to training/logs.jsonl should be suppressed by FileStamp"
    );

    // An external append to training/logs.jsonl MUST still surface a WatchEvent.
    let third = TrainingLogEntry::for_problem(
        "2026-06-01T12:00:00Z",
        None,
        Some(ProblemSource {
            platform: "codeforces".into(),
            id: "1000B".into(),
            url: None,
            difficulty: None,
        }),
        TrainingLogStatus::Attempted,
    );
    let mut ext_file = fs::OpenOptions::new()
        .append(true)
        .open(&logs_path)
        .unwrap();
    use std::io::Write as _;
    writeln!(ext_file, "{}", third.to_json_line().unwrap()).unwrap();
    drop(ext_file);

    let mut saw_external = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(WatchEvent::Changed(paths)) if paths.iter().any(|p| p == "training/logs.jsonl") => {
                saw_external = true;
                break;
            }
            Ok(WatchEvent::Rescan) => {
                saw_external = true;
                break;
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    assert!(
        saw_external,
        "external edit to training/logs.jsonl must surface WatchEvent"
    );
    assert_eq!(tracked_ws.read_training_logs_arc().unwrap().len(), 3);
}

#[test]
fn deferred_selective_watcher_skips_ignored_dirs_tracks_new_subdirs_and_cancels_on_drop() {
    use std::time::Duration;

    let (dir, ws) = workspace();
    // Create ignored subtrees with files inside them before starting deferred watcher.
    for ignored in [
        "build/nested",
        ".git/objects",
        ".jj/repo",
        ".xcpc/cache",
        ".xcpc/thumbs",
    ] {
        fs::create_dir_all(dir.path().join(ignored)).unwrap();
        fs::write(dir.path().join(ignored).join("dummy.txt"), b"x").unwrap();
    }

    let (_tracked, watcher, rx) = ws.watch_deferred().unwrap();
    // Give deferred background registration a moment to settle.
    std::thread::sleep(Duration::from_millis(150));

    // Edits inside ignored directories must not emit events.
    fs::write(dir.path().join("build/nested/out.pdf"), b"pdf").unwrap();
    fs::write(dir.path().join(".xcpc/cache/item.bin"), b"bin").unwrap();
    std::thread::sleep(Duration::from_millis(250));
    while let Ok(ev) = rx.try_recv() {
        if let WatchEvent::Changed(paths) = ev {
            for p in paths {
                assert!(
                    !p.starts_with("build/") && !p.starts_with(".xcpc/cache/"),
                    "ignored path surfaced from selective watcher: {p}"
                );
            }
        }
    }

    // Creating a brand-new problem directory + file after watcher startup must be observed.
    let new_dir = dir.path().join("problems/dyn-prob");
    fs::create_dir_all(&new_dir).unwrap();
    std::thread::sleep(Duration::from_millis(80));
    fs::write(new_dir.join("statement.md"), b"hello dynamic watch").unwrap();

    let mut saw_new_file = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(WatchEvent::Changed(paths))
                if paths
                    .iter()
                    .any(|p| p == "problems/dyn-prob/statement.md" || p == "problems/dyn-prob") =>
            {
                saw_new_file = true;
                break;
            }
            Ok(WatchEvent::Rescan) => {
                saw_new_file = true;
                break;
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    assert!(
        saw_new_file,
        "newly created problem subdir file should be observed by deferred watcher"
    );

    // Dropping the watcher must cancel promptly and disconnect the receiver.
    let drop_start = std::time::Instant::now();
    drop(watcher);
    assert!(
        drop_start.elapsed() < Duration::from_secs(1),
        "dropping deferred watcher took too long"
    );
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(_) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!("watcher receiver did not disconnect after drop");
            }
        }
    }
}
