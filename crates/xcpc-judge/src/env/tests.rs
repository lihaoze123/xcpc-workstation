use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

use crate::env::editor::strip_jsonc;
use crate::env::{
    EditorFileStatus, EditorSetupOptions, EditorTarget, EnvCheckStatus, EnvDoctorOptions,
    EnvFixAction, PchOptions, PchSpec, SNIPPETS_HEADER, build_pch, clean_pch, ensure_snippets_pch,
    pch_fingerprint, pch_status, resolve_pch_include_dir, run_env_doctor, setup_editor_configs,
    sync_snippets_header_checked,
};
use crate::toolchain::{CompilerKind, CppStd, DetectedCompiler, detect_toolchain};

fn fake_compiler(path: &str, version: &str) -> DetectedCompiler {
    DetectedCompiler {
        name: "g++".to_owned(),
        path: path.to_owned(),
        version: version.to_owned(),
        target: "x86_64-linux-gnu".to_owned(),
        kind: CompilerKind::Gpp,
    }
}

#[test]
fn pch_fingerprint_is_deterministic_and_flag_sensitive() {
    let c1 = fake_compiler("/usr/bin/g++", "g++ (GCC) 14.2.0");
    let c2 = fake_compiler("/usr/bin/g++", "g++ (GCC) 15.1.0");
    let spec_default = PchSpec::default();
    let spec_cpp23 = PchSpec {
        std: CppStd::Cpp23,
        ..PchSpec::default()
    };
    let spec_no_local = PchSpec {
        define_local: false,
        ..PchSpec::default()
    };
    let spec_san = PchSpec {
        sanitize: true,
        ..PchSpec::default()
    };

    let fp1 = pch_fingerprint(&c1, &spec_default);
    let fp1_again = pch_fingerprint(&c1, &spec_default);
    assert_eq!(fp1, fp1_again);
    assert_eq!(fp1.len(), 16);

    assert_ne!(fp1, pch_fingerprint(&c2, &spec_default));
    assert_ne!(fp1, pch_fingerprint(&c1, &spec_cpp23));
    assert_ne!(fp1, pch_fingerprint(&c1, &spec_no_local));
    assert_ne!(fp1, pch_fingerprint(&c1, &spec_san));
}

#[test]
fn pch_build_status_resolve_and_clean_lifecycle() {
    let tc = detect_toolchain(None);
    let Some(compiler) = tc.active.filter(|c| c.kind == CompilerKind::Gpp) else {
        // Host without GCC (skip build test gracefully).
        return;
    };

    let tmp_cache = tempfile::tempdir().unwrap();
    let opts = PchOptions {
        cxx_override: Some(PathBuf::from(&compiler.path)),
        cache_root: Some(tmp_cache.path().to_path_buf()),
        spec: PchSpec::default(),
        force: false,
    };

    let before = pch_status(&opts);
    assert!(!before.ready);
    assert!(before.entries.is_empty());
    assert!(resolve_pch_include_dir(&compiler, &opts.spec, Some(tmp_cache.path())).is_none());

    // First build compiles fresh .gch and writes meta.json
    let built = build_pch(&opts).expect("build_pch should succeed with g++");
    assert!(built.rebuilt);
    assert!(built.size_bytes > 0);
    assert!(PathBuf::from(&built.gch_path).is_file());
    assert!(
        PathBuf::from(&built.include_dir)
            .join("meta.json")
            .is_file()
    );

    // Second build hits cache
    let cached = build_pch(&opts).expect("cached build_pch should succeed");
    assert!(!cached.rebuilt);
    assert_eq!(cached.fingerprint, built.fingerprint);

    // Status & resolve_pch_include_dir now report ready
    let after = pch_status(&opts);
    assert!(after.ready);
    assert_eq!(after.entries.len(), 1);
    let resolved = resolve_pch_include_dir(&compiler, &opts.spec, Some(tmp_cache.path()))
        .expect("PCH include dir should resolve");
    assert_eq!(resolved, PathBuf::from(&built.include_dir));

    // Verify real compilation with -I <pch_include_dir> succeeds
    let tmp_src_dir = tempfile::tempdir().unwrap();
    let src = tmp_src_dir.path().join("main.cpp");
    let bin = tmp_src_dir.path().join("main");
    fs::write(
        &src,
        "#include <bits/stdc++.h>\nint main() { std::cout << 42 << '\\n'; return 0; }\n",
    )
    .unwrap();
    let compile = Command::new(&compiler.path)
        .args(["-O2", "-std=c++20", "-DLOCAL", "-I"])
        .arg(&resolved)
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "compile with PCH failed: {}",
        String::from_utf8_lossy(&compile.stderr)
    );

    // Clean single entry
    let cleaned = clean_pch(Some(tmp_cache.path()), Some(&built.fingerprint)).unwrap();
    assert_eq!(cleaned.removed_count, 1);
    assert!(cleaned.freed_bytes > 0);
    assert!(!pch_status(&opts).ready);

    // Clean all on empty cache is a safe no-op
    let cleaned_empty = clean_pch(Some(tmp_cache.path()), None).unwrap();
    assert_eq!(cleaned_empty.removed_count, 0);
}

#[test]
fn strip_jsonc_preserves_strings_and_removes_comments_and_trailing_commas() {
    let raw = r#"{
        // line comment
        "url": "https://example.com//not-a-comment",
        /* block
           comment */
        "arr": [1, 2, /* inline */],
        "keep": "/* also not a comment */",
    }"#;
    let cleaned = strip_jsonc(raw);
    let parsed: Value = serde_json::from_str(&cleaned).expect("cleaned JSONC must parse");
    assert_eq!(parsed["url"], "https://example.com//not-a-comment");
    assert_eq!(parsed["keep"], "/* also not a comment */");
    assert_eq!(parsed["arr"].as_array().unwrap().len(), 2);
}

#[test]
fn vscode_setup_merges_losslessly_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let vscode_dir = dir.path().join(".vscode");
    fs::create_dir_all(&vscode_dir).unwrap();

    // Seed existing user JSONC configs with custom entries and comments.
    fs::write(
        vscode_dir.join("settings.json"),
        r#"{
            // User custom setting
            "editor.fontSize": 15,
            "files.associations": {
                "*.tpp": "cpp",
            },
        }"#,
    )
    .unwrap();
    fs::write(
        vscode_dir.join("launch.json"),
        r#"{
            "version": "0.2.0",
            "configurations": [
                {
                    "name": "My Custom Rust Launch",
                    "type": "lldb",
                    "request": "launch"
                }
            ]
        }"#,
    )
    .unwrap();

    let snippets = dir.path().join("snippets");
    let mut opts = EditorSetupOptions::new(dir.path());
    opts.target = EditorTarget::VsCode;
    opts.snippets_dir = Some(snippets.clone());

    let first = setup_editor_configs(&opts).unwrap();
    assert_eq!(first.files.len(), 5);
    let extensions: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(vscode_dir.join("extensions.json")).unwrap())
            .unwrap();
    assert_eq!(extensions["recommendations"][0], "ms-vscode.cpptools");
    assert!(first.files.iter().any(
        |f| f.relative_path == ".vscode/settings.json" && f.status == EditorFileStatus::Updated
    ));
    assert!(
        first
            .files
            .iter()
            .any(|f| f.relative_path == ".vscode/tasks.json"
                && f.status == EditorFileStatus::Created)
    );

    // `Ctrl+Shift+B` runs the samples through the CLI; the gdb build stays out of the folder.
    let tasks: Value =
        serde_json::from_str(&fs::read_to_string(vscode_dir.join("tasks.json")).unwrap()).unwrap();
    let tasks = tasks["tasks"].as_array().unwrap();
    let default_build: Vec<_> = tasks
        .iter()
        .filter(|t| t["group"]["isDefault"] == Value::Bool(true))
        .collect();
    assert_eq!(default_build.len(), 1);
    assert_eq!(default_build[0]["label"], super::editor::TASK_RUN_SAMPLES);
    assert_eq!(default_build[0]["args"][0], "run");
    // The detected compiler is pinned, so VS Code judges with the same one as the desktop.
    if let Some(cxx) = first.compiler_path.as_deref() {
        let args = default_build[0]["args"].as_array().unwrap();
        assert_eq!(args[args.len() - 2], "--compiler");
        assert_eq!(args[args.len() - 1], cxx);
    }
    let gdb_build = tasks
        .iter()
        .find(|t| t["label"] == super::editor::TASK_BUILD_DEBUG)
        .unwrap();
    let out = gdb_build["args"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap();
    assert!(!out.contains("${fileDirname}"), "{out}");

    // Verify unrelated user settings & launch configs survived.
    let settings: Value =
        serde_json::from_str(&fs::read_to_string(vscode_dir.join("settings.json")).unwrap())
            .unwrap();
    assert_eq!(settings["editor.fontSize"], 15);
    assert_eq!(settings["files.associations"]["*.tpp"], "cpp");
    assert_eq!(settings["files.associations"]["*.cpp"], "cpp");
    assert_eq!(settings["C_Cpp.default.cppStandard"], "c++20");
    let cached_snippets = dir.path().join(xcpc_storage::SNIPPETS_HEADER_DIR_REL_PATH);
    assert!(
        settings["C_Cpp.default.includePath"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(snippets.to_string_lossy().as_ref()))
    );
    assert!(
        settings["C_Cpp.default.includePath"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(cached_snippets.to_string_lossy().as_ref()))
    );
    let c_cpp: Value = serde_json::from_str(
        &fs::read_to_string(vscode_dir.join("c_cpp_properties.json")).unwrap(),
    )
    .unwrap();
    let inc_paths = c_cpp["configurations"][0]["includePath"]
        .as_array()
        .unwrap();
    assert!(
        inc_paths
            .iter()
            .any(|v| v.as_str() == Some(cached_snippets.to_string_lossy().as_ref()))
    );
    assert!(
        inc_paths
            .iter()
            .any(|v| v.as_str() == Some(snippets.to_string_lossy().as_ref()))
    );

    let launch: Value =
        serde_json::from_str(&fs::read_to_string(vscode_dir.join("launch.json")).unwrap()).unwrap();
    let launch_cfgs = launch["configurations"].as_array().unwrap();
    assert_eq!(launch_cfgs.len(), 2);
    assert!(
        launch_cfgs
            .iter()
            .any(|c| c["name"] == "My Custom Rust Launch")
    );
    assert!(
        launch_cfgs
            .iter()
            .any(|c| c["name"] == "XCPC: Debug C++ (GDB)")
    );

    // Second run must be completely Unchanged.
    let second = setup_editor_configs(&opts).unwrap();
    assert!(
        second
            .files
            .iter()
            .all(|f| f.status == EditorFileStatus::Unchanged)
    );
}

#[test]
fn clangd_setup_preserves_unrelated_yaml_sections_and_user_flags() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join(".clangd"),
        "Diagnostics:\n  UnusedIncludes: None\n\nCompileFlags:\n  Add:\n    - -std=c++17\n    - -DMY_CUSTOM_FLAG\n\nInlayHints:\n  Enabled: false\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("compile_flags.txt"),
        "-std=c++17\n-DMY_CUSTOM_FLAG\n",
    )
    .unwrap();

    let snippets = dir.path().join("snippets");
    let mut opts = EditorSetupOptions::new(dir.path());
    opts.target = EditorTarget::Clangd;
    opts.std = CppStd::Cpp20;
    opts.snippets_dir = Some(snippets.clone());

    let report = setup_editor_configs(&opts).unwrap();
    assert_eq!(report.files.len(), 2);

    let dot_clangd = fs::read_to_string(dir.path().join(".clangd")).unwrap();
    assert!(dot_clangd.contains("Diagnostics:\n  UnusedIncludes: None"));
    assert!(dot_clangd.contains("InlayHints:\n  Enabled: false"));
    assert!(dot_clangd.contains("-DMY_CUSTOM_FLAG"));
    assert!(dot_clangd.contains("-std=c++20"));
    assert!(dot_clangd.contains("-DLOCAL"));
    let cached_snippets = dir.path().join(xcpc_storage::SNIPPETS_HEADER_DIR_REL_PATH);
    assert!(dot_clangd.contains(&format!("-I{}", cached_snippets.display())));
    assert!(dot_clangd.contains(&format!("-I{}", snippets.display())));

    let compile_flags = fs::read_to_string(dir.path().join("compile_flags.txt")).unwrap();
    assert!(compile_flags.contains("-DMY_CUSTOM_FLAG"));
    assert!(compile_flags.contains("-std=c++20"));
    assert!(!compile_flags.contains("-std=c++17"));
    assert!(compile_flags.contains("-DLOCAL"));

    // Second run is Unchanged.
    let again = setup_editor_configs(&opts).unwrap();
    assert!(
        again
            .files
            .iter()
            .all(|f| f.status == EditorFileStatus::Unchanged)
    );
}

#[test]
fn env_doctor_returns_all_10_checks_and_detects_busy_port_and_editor_sync() {
    let target = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();

    // Bind an ephemeral port on 127.0.0.1 to simulate an occupied Competitive Companion port.
    let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let busy_port = occupied.local_addr().unwrap().port();

    let opts = EnvDoctorOptions {
        cxx_override: None,
        cache_root: Some(cache.path().to_path_buf()),
        target_dir: Some(target.path().to_path_buf()),
        companion_port: busy_port,
        companion_listening: false,
        pch_spec: PchSpec::default(),
    };

    let report = run_env_doctor(&opts);
    assert_eq!(report.checks.len(), 10);
    assert_eq!(
        report.ok_count + report.warn_count + report.missing_count,
        report.checks.len()
    );

    let ids: Vec<&str> = report.checks.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "compiler",
            "cpp_std",
            "stdc_header",
            "pch_cache",
            "sanitizer",
            "stack_size",
            "gdb",
            "clangd",
            "editor_config",
            "companion_port",
        ]
    );

    let port_check = report
        .checks
        .iter()
        .find(|c| c.id == "companion_port")
        .unwrap();
    assert_eq!(port_check.status, EnvCheckStatus::Warn);

    // Our own receiver on that port is receiving, not an occupied port.
    let own = run_env_doctor(&EnvDoctorOptions {
        companion_listening: true,
        ..opts.clone()
    });
    let own_port = own
        .checks
        .iter()
        .find(|c| c.id == "companion_port")
        .unwrap();
    assert_eq!(own_port.status, EnvCheckStatus::Ok);
    assert!(own_port.summary.contains("接收中"), "{}", own_port.summary);

    let editor_before = report
        .checks
        .iter()
        .find(|c| c.id == "editor_config")
        .unwrap();
    assert_eq!(editor_before.status, EnvCheckStatus::Warn);
    assert_eq!(editor_before.fix_action, Some(EnvFixAction::SetupEditor));

    // Free port & generate all editor configs, then re-run doctor.
    drop(occupied);
    setup_editor_configs(&EditorSetupOptions::new(target.path())).unwrap();

    let after = run_env_doctor(&opts);
    let port_after = after
        .checks
        .iter()
        .find(|c| c.id == "companion_port")
        .unwrap();
    assert_eq!(port_after.status, EnvCheckStatus::Ok);

    let editor_after = after
        .checks
        .iter()
        .find(|c| c.id == "editor_config")
        .unwrap();
    assert_eq!(editor_after.status, EnvCheckStatus::Ok);
}

#[test]
fn editor_setup_mirrors_extra_flags_and_define_local_toggle_while_preserving_sections() {
    let dir = tempfile::tempdir().unwrap();
    // Seed an existing .clangd with an unrelated Diagnostics section and an existing -DLOCAL.
    fs::write(
        dir.path().join(".clangd"),
        "CompileFlags:\n  Add:\n    - -std=c++17\n    - -DLOCAL\n    - -DUSER_CUSTOM\n\nDiagnostics:\n  UnusedIncludes: None\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("compile_flags.txt"),
        "-std=c++17\n-DLOCAL\n-DUSER_CUSTOM\n",
    )
    .unwrap();

    let mut opts = EditorSetupOptions::new(dir.path());
    opts.target = EditorTarget::Clangd;
    opts.std = CppStd::Cpp23;
    opts.define_local = false;
    opts.extra_flags = vec!["-Wshadow".to_owned(), "-O0".to_owned()];

    setup_editor_configs(&opts).unwrap();

    let clangd = fs::read_to_string(dir.path().join(".clangd")).unwrap();
    assert!(clangd.contains("-std=c++23"), "{clangd}");
    assert!(
        !clangd.contains("-DLOCAL"),
        "should remove -DLOCAL: {clangd}"
    );
    assert!(clangd.contains("-Wshadow"), "{clangd}");
    assert!(clangd.contains("-O0"), "{clangd}");
    assert!(clangd.contains("-DUSER_CUSTOM"), "{clangd}");
    assert!(clangd.contains("Diagnostics:"), "{clangd}");
    assert!(clangd.contains("UnusedIncludes: None"), "{clangd}");

    let cflags = fs::read_to_string(dir.path().join("compile_flags.txt")).unwrap();
    assert!(cflags.contains("-std=c++23"), "{cflags}");
    assert!(
        !cflags.contains("-DLOCAL"),
        "should remove -DLOCAL: {cflags}"
    );
    assert!(cflags.contains("-Wshadow"), "{cflags}");
    assert!(cflags.contains("-O0"), "{cflags}");
    assert!(cflags.contains("-DUSER_CUSTOM"), "{cflags}");
}

#[test]
fn concurrent_ensure_snippets_pch_succeeds_without_failed_marker_or_orphan_temps() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let Ok(compiler) = crate::toolchain::resolve_active_compiler(None) else {
        return;
    };
    if compiler.kind != crate::toolchain::CompilerKind::Gpp {
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let header_dir = tmp.path().join(".xcpc/cache/snippets-header");
    let snippets_dir = tmp.path().join("snippets");
    let cache_dir = tmp.path().join("cache");
    fs::create_dir_all(&header_dir).unwrap();
    fs::create_dir_all(snippets_dir.join("dsu")).unwrap();
    fs::write(
        snippets_dir.join("dsu/code.hpp"),
        "#pragma once\nstruct DSU { int n; DSU(int n): n(n) {} };\n",
    )
    .unwrap();
    fs::write(
        header_dir.join(SNIPPETS_HEADER),
        xcpc_storage::snippets_header_text(&["dsu".to_owned()]),
    )
    .unwrap();

    let spec = PchSpec::default();
    let include_dirs = vec![header_dir.clone(), snippets_dir];
    let threads = 6;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for _ in 0..threads {
        let compiler = compiler.clone();
        let spec = spec.clone();
        let header_dir = header_dir.clone();
        let include_dirs = include_dirs.clone();
        let cache_dir = cache_dir.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            ensure_snippets_pch(
                &compiler,
                &spec,
                &header_dir,
                &include_dirs,
                Some(&cache_dir),
            )
        }));
    }

    let mut pch_dirs = Vec::new();
    for h in handles {
        let dir = h
            .join()
            .unwrap()
            .expect("concurrent ensure_snippets_pch must return Some");
        pch_dirs.push(dir);
    }

    let first = &pch_dirs[0];
    assert!(pch_dirs.iter().all(|d| d == first));
    assert!(first.join("snippets.h.gch").is_file());
    assert!(
        !first.join("failed").exists(),
        "failed marker must never be created"
    );
    for entry in fs::read_dir(first).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !name.ends_with(".tmp.gch"),
            "orphan temp file left behind: {name}"
        );
    }
}

#[test]
fn ensure_snippets_pch_transient_failure_does_not_poison_cache() {
    let Ok(compiler) = crate::toolchain::resolve_active_compiler(None) else {
        return;
    };
    if compiler.kind != crate::toolchain::CompilerKind::Gpp {
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let header_dir = tmp.path().join(".xcpc/cache/snippets-header");
    let snippets_dir = tmp.path().join("snippets");
    let cache_dir = tmp.path().join("cache");
    fs::create_dir_all(&header_dir).unwrap();
    fs::create_dir_all(snippets_dir.join("dsu")).unwrap();
    fs::write(
        snippets_dir.join("dsu/code.hpp"),
        "#pragma once\nstruct DSU { int n; DSU(int n): n(n) {} };\n",
    )
    .unwrap();
    fs::write(
        header_dir.join(SNIPPETS_HEADER),
        xcpc_storage::snippets_header_text(&["dsu".to_owned()]),
    )
    .unwrap();

    let spec = PchSpec::default();
    let include_dirs = vec![header_dir.clone(), snippets_dir.clone()];

    // Simulate a transient compiler failure (missing/invalid compiler path with identical fingerprint metadata).
    let mut broken_compiler = compiler.clone();
    broken_compiler.path = tmp
        .path()
        .join("nonexistent-g++")
        .to_string_lossy()
        .into_owned();
    assert!(
        ensure_snippets_pch(
            &broken_compiler,
            &spec,
            &header_dir,
            &include_dirs,
            Some(&cache_dir)
        )
        .is_none()
    );

    // Subsequent call with the working compiler must succeed without manual cleanup.
    let dir = ensure_snippets_pch(
        &compiler,
        &spec,
        &header_dir,
        &include_dirs,
        Some(&cache_dir),
    )
    .expect("subsequent ensure_snippets_pch must recover");
    assert!(dir.join("snippets.h.gch").is_file());
    assert!(!dir.join("failed").exists());
}

#[test]
fn snippet_crud_and_checked_sync_with_broken_snippet_keeps_git_status_clean() {
    use std::process::Command;

    let Ok(_) = crate::toolchain::resolve_active_compiler(None) else {
        return;
    };
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let ws_root = tmp.path().join("ws");
    let cache_dir = tmp.path().join("cache");
    let ws = xcpc_storage::init_workspace(&ws_root).unwrap();

    let run_git = |args: &[&str]| -> String {
        let out = Command::new("git")
            .current_dir(&ws_root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    run_git(&["init"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["add", "-A"]);
    run_git(&["commit", "-m", "init"]);

    let meta = |title: &str| xcpc_domain::SnippetMeta {
        title: title.to_owned(),
        ..Default::default()
    };
    ws.create_snippet(
        "dsu",
        &meta("DSU"),
        Some("#pragma once\nstruct DSU { int n; };\n"),
        None,
    )
    .unwrap();
    ws.create_snippet(
        "broken",
        &meta("Broken"),
        Some("this is not valid c++ at file scope;\n"),
        None,
    )
    .unwrap();
    let mut updated_files = std::collections::BTreeMap::new();
    updated_files.insert(
        "code.hpp".to_owned(),
        "#pragma once\nstruct DSU { int n; int sz; };\n".to_owned(),
    );
    ws.write_snippet_files("dsu", &updated_files).unwrap();

    // Commit user-authored snippet files; CRUD must NOT have created snippets/snippets.h.
    assert!(!ws_root.join("snippets/snippets.h").exists());
    run_git(&["add", "-A"]);
    run_git(&["commit", "-m", "add snippets"]);

    // Checked sync writes only to gitignored .xcpc/cache/snippets-header/snippets.h.
    let res = sync_snippets_header_checked(&ws, None, Some(&cache_dir)).unwrap();
    assert_eq!(res.included, vec!["dsu".to_owned()]);
    assert_eq!(res.skipped.len(), 1);
    assert!(
        ws_root
            .join(xcpc_storage::SNIPPETS_HEADER_REL_PATH)
            .is_file()
    );
    assert!(!ws_root.join("snippets/snippets.h").exists());

    let status = run_git(&["status", "--porcelain"]);
    assert!(
        status.trim().is_empty(),
        "expected clean git status after checked sync, got:\n{status}"
    );

    // Deleting the broken snippet and re-syncing still leaves no tracked snippets.h.
    ws.delete_snippet("broken").unwrap();
    run_git(&["add", "-A"]);
    run_git(&["commit", "-m", "delete broken"]);
    let _ = sync_snippets_header_checked(&ws, None, Some(&cache_dir)).unwrap();
    assert!(!ws_root.join("snippets/snippets.h").exists());
    let status_after_delete = run_git(&["status", "--porcelain"]);
    assert!(
        status_after_delete.trim().is_empty(),
        "expected clean git status after delete + sync, got:\n{status_after_delete}"
    );
}
