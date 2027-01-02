use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value as JsonValue;
use xcpc_domain::Patch;

use crate::AppController as Preview;
use crate::cache::{CancelToken, Job, LayerKind, PixelCache, RgbaPixels, render_chunk, tiles};
use crate::types::{
    AppPrefsJs, BatchExportRequestJs, ContestMetaPatchJs, OverridePatchJs, PreviewRequest,
    PreviewView, ProblemMetaPatchJs, ProblemSearchQuery, ProblemSourceJs, SamplePairJs,
};

fn rgba_src(w: u32, h: u32) -> (RgbaPixels, usize) {
    let bytes = (w as usize) * (h as usize) * 4;
    (RgbaPixels::new(w, h, vec![255u8; bytes]), bytes)
}

fn fixture_preview() -> Preview {
    let preview = Preview::new(None);
    let info = preview.open_workspace(Preview::fixture(), true);
    assert!(info.error.is_none(), "fixture error: {:?}", info.error);
    preview
}

fn contest_request(path: &str, text: &str) -> PreviewRequest {
    PreviewRequest {
        target: "contest".into(),
        id: "contest-zh".into(),
        book: "statements".into(),
        path: path.into(),
        text: text.into(),
    }
}

fn page_view(page: u32) -> PreviewView {
    PreviewView {
        page,
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    }
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("xcpc-desktop-{label}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn init_temp_preview(label: &str) -> (TempDir, Preview) {
    let dir = TempDir::new(label);
    let preview = Preview::new(None);
    let info = preview.init_workspace(dir.0.display().to_string(), None);
    assert!(info.error.is_none(), "init error: {:?}", info.error);
    (dir, preview)
}

// ---- Wave 1 regression tests (must remain 100% green) ----------------------------------

#[test]
fn pixel_cache_enforces_byte_budget_and_lru_order() {
    // Each 10x10 RGBA buffer is exactly 400 bytes; budget 1000 fits at most 2.
    let mut cache = PixelCache::with_budget(1000);
    let (s1, b1) = rgba_src(10, 10);
    let (s2, b2) = rgba_src(10, 10);
    let (s3, b3) = rgba_src(10, 10);
    assert_eq!(b1, 400);

    cache.insert("k1".into(), s1, b1, LayerKind::Tile, 1);
    cache.insert("k2".into(), s2, b2, LayerKind::Tile, 1);
    assert_eq!(cache.total_bytes, 800);

    // Touch k1 so k2 becomes the least recently used entry.
    assert!(cache.get("k1").is_some());

    cache.insert("k3".into(), s3, b3, LayerKind::Tile, 1);
    assert_eq!(cache.total_bytes, 1200);
    cache.evict(&HashSet::new());

    assert_eq!(cache.total_bytes, 800);
    assert!(cache.entries.contains_key("k1"));
    assert!(!cache.entries.contains_key("k2"));
    assert!(cache.entries.contains_key("k3"));

    // Overwriting an existing key adjusts total_bytes without double counting.
    let (s3_big, b3_big) = rgba_src(10, 15);
    assert_eq!(b3_big, 600);
    cache.insert("k3".into(), s3_big, b3_big, LayerKind::Tile, 1);
    assert_eq!(cache.total_bytes, 1000);
}

#[test]
fn pixel_cache_protects_active_and_evicts_tiles_before_base() {
    let mut cache = PixelCache::with_budget(1000);
    let (sb, bb) = rgba_src(10, 10);
    let (st1, bt1) = rgba_src(10, 10);
    let (st_act, bt_act) = rgba_src(10, 10);
    let (st2, bt2) = rgba_src(10, 10);

    // Insert base first (oldest tick), then 3 tiles (newer ticks).
    cache.insert("base-old".into(), sb, bb, LayerKind::Base, 1);
    cache.insert("tile-old".into(), st1, bt1, LayerKind::Tile, 1);
    cache.insert("tile-active".into(), st_act, bt_act, LayerKind::Tile, 1);
    cache.insert("tile-new".into(), st2, bt2, LayerKind::Tile, 1);
    assert_eq!(cache.total_bytes, 1600);

    let mut protected = HashSet::from(["tile-active".to_string()]);
    cache.evict(&protected);

    // Non-protected tiles are evicted first even though base-old has an older tick.
    assert_eq!(cache.total_bytes, 800);
    assert!(cache.entries.contains_key("base-old"));
    assert!(cache.entries.contains_key("tile-active"));
    assert!(!cache.entries.contains_key("tile-old"));
    assert!(!cache.entries.contains_key("tile-new"));

    // Adding another active layer forces eviction of base-old once no non-protected tiles remain.
    let (sb_act, bb_act) = rgba_src(10, 10);
    cache.insert("base-active".into(), sb_act, bb_act, LayerKind::Base, 1);
    protected.insert("base-active".into());
    cache.evict(&protected);

    assert_eq!(cache.total_bytes, 800);
    assert!(!cache.entries.contains_key("base-old"));
    assert!(cache.entries.contains_key("tile-active"));
    assert!(cache.entries.contains_key("base-active"));

    // If protected layers alone exceed the budget, eviction keeps them all and terminates.
    let (st_act2, bt_act2) = rgba_src(10, 10);
    cache.insert("tile-active-2".into(), st_act2, bt_act2, LayerKind::Tile, 1);
    protected.insert("tile-active-2".into());
    cache.evict(&protected);
    assert_eq!(cache.total_bytes, 1200);
    assert_eq!(cache.entries.len(), 3);
}

#[test]
fn compiled_cache_hits_and_invalidates_on_save_and_switch() {
    let dir = TempDir::new("cache-hit");
    xcpc_storage::init_workspace(&dir.0).unwrap();
    let pdir = dir.0.join("problems/p1");
    std::fs::create_dir_all(&pdir).unwrap();
    std::fs::write(
        pdir.join("problem.toml"),
        "title = \"Demo\"\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n",
    )
    .unwrap();
    let md = "## 题目描述\n\n给定正整数 $n$。\n\n## 输入格式\n\n一个整数。\n\n## 输出格式\n\n一个整数。\n";
    std::fs::write(pdir.join("statement.md"), md).unwrap();

    let preview = Preview::new(None);
    let info = preview.open_workspace(dir.0.display().to_string(), false);
    assert!(info.error.is_none());

    let req = PreviewRequest {
        target: "problem".into(),
        id: "p1".into(),
        book: "statements".into(),
        path: "problems/p1/statement.md".into(),
        text: md.into(),
    };
    let latest_gen = AtomicU64::new(1);
    let token = CancelToken {
        generation: 1,
        latest: &latest_gen,
    };

    // First run compiles from scratch.
    let first = preview.state.run(&req, 1.0, &[page_view(0)], token);
    assert!(first.error.is_none());
    assert_eq!(first.pages.len(), 1);
    assert!(first.compile_ms > 0.0);

    // Changing only scale/view hits the cached Compiled with compile_ms == 0.0.
    let second = preview.state.run(&req, 1.5, &[page_view(0)], token);
    assert!(second.error.is_none());
    assert_eq!(second.compile_ms, 0.0);
    assert_eq!(second.pages.len(), 1);

    // save() with the EXACT same Markdown already compiled preserves the cache (no redundant recompile).
    let rev_before_same_save = preview.state.revision();
    let saved_same = preview.save("problems/p1/statement.md".into(), md.into(), None);
    assert!(saved_same.ok, "save failed: {:?}", saved_same.error);
    assert_eq!(preview.state.revision(), rev_before_same_save);
    assert!(preview.state.render.snapshot.lock().unwrap().is_some());
    let after_same_save = preview.state.run(&req, 1.5, &[page_view(0)], token);
    assert!(after_same_save.error.is_none());
    assert_eq!(after_same_save.compile_ms, 0.0);

    // Even a disk-only request (`path: ""`) hits the promoted disk-clean cache!
    let disk_req = PreviewRequest {
        path: String::new(),
        text: String::new(),
        ..req.clone()
    };
    let after_same_save_disk = preview.state.run(&disk_req, 1.5, &[page_view(0)], token);
    assert!(after_same_save_disk.error.is_none());
    assert_eq!(after_same_save_disk.compile_ms, 0.0);

    // save() with DIFFERENT text increments revision and invalidates cached Compiled.
    let md2 = format!("{md}\n补充说明。\n");
    let rev_before_diff_save = preview.state.revision();
    let saved_diff = preview.save("problems/p1/statement.md".into(), md2.clone(), None);
    assert!(saved_diff.ok, "save failed: {:?}", saved_diff.error);
    assert_eq!(preview.state.revision(), rev_before_diff_save + 1);
    assert!(preview.state.render.snapshot.lock().unwrap().is_none());
    let req2 = PreviewRequest {
        text: md2,
        ..req.clone()
    };
    let after_diff_save = preview.state.run(&req2, 1.5, &[page_view(0)], token);
    assert!(after_diff_save.compile_ms > 0.0);

    // switch() increments revision and invalidates cached Compiled.
    let rev_before_switch = preview.state.revision();
    let switched = preview.open_workspace(dir.0.display().to_string(), false);
    assert!(switched.error.is_none());
    assert_eq!(preview.state.revision(), rev_before_switch + 1);
    assert!(preview.state.render.snapshot.lock().unwrap().is_none());
    let after_switch = preview.state.run(&req2, 1.5, &[page_view(0)], token);
    assert!(after_switch.compile_ms > 0.0);
}

#[test]
fn fingerprints_computed_lazily_only_for_in_view_pages() {
    let preview = fixture_preview();
    let req = contest_request("", "");
    let latest_gen = AtomicU64::new(1);
    let token = CancelToken {
        generation: 1,
        latest: &latest_gen,
    };

    // Request only page 0 in view out of 5 pages.
    let first = preview.state.run(&req, 0.9, &[page_view(0)], token);
    assert_eq!(first.pages.len(), 5);
    assert_eq!(first.rendered, 1);
    assert_eq!(first.pages[0].layers.len(), 1);
    for p in &first.pages[1..] {
        assert!(
            p.layers.is_empty(),
            "out-of-view page should not compute fingerprint"
        );
    }
    {
        let compiler = preview.state.render.compiler.lock().unwrap();
        let fps = &compiler.cached.as_ref().unwrap().fingerprints;
        assert_eq!(fps.len(), 5);
        assert!(fps[0].get().is_some());
        assert!(fps[1..].iter().all(|fp| fp.get().is_none()));
    }

    // Move view to page 2 at a different scale.
    let second = preview.state.run(&req, 1.2, &[page_view(2)], token);
    assert_eq!(second.compile_ms, 0.0);
    assert_eq!(second.rendered, 1);
    assert_eq!(second.pages[0].layers.len(), 1);
    assert_eq!(second.pages[0].layers[0].key, first.pages[0].layers[0].key);
    assert_eq!(second.pages[2].layers.len(), 1);
    assert!(second.pages[1].layers.is_empty());
    assert!(second.pages[3].layers.is_empty());
    assert!(second.pages[4].layers.is_empty());
    {
        let compiler = preview.state.render.compiler.lock().unwrap();
        let fps = &compiler.cached.as_ref().unwrap().fingerprints;
        assert!(fps[0].get().is_some());
        assert!(fps[1].get().is_none());
        assert!(fps[2].get().is_some());
        assert!(fps[3].get().is_none());
        assert!(fps[4].get().is_none());
    }
}

#[test]
fn generation_counter_cancels_stale_run_and_mid_chunk_tiles() {
    let preview = fixture_preview();
    let req = contest_request("", "");

    // 1. Pre-cancelled generation aborts before compiling or rasterizing.
    let latest = AtomicU64::new(5);
    let stale = preview.state.run(
        &req,
        1.0,
        &[page_view(0)],
        CancelToken {
            generation: 4,
            latest: &latest,
        },
    );
    assert!(stale.pages.is_empty());
    assert_eq!(stale.rendered, 0);
    assert_eq!(stale.compile_ms, 0.0);

    // 2. Mid-chunk cancellation aborts remaining tile jobs immediately once generation bumps.
    let live_token = CancelToken {
        generation: 5,
        latest: &latest,
    };
    let compiled_res = preview.state.run(&req, 1.0, &[page_view(0)], live_token);
    assert_eq!(compiled_res.pages.len(), 5);

    let compiler = preview.state.render.compiler.lock().unwrap();
    let compiled = &compiler.cached.as_ref().unwrap().compiled;
    let size = compiled.page_size(1).unwrap();
    let regions = tiles(
        &PreviewView {
            page: 1,
            x: 0.0,
            y: 0.0,
            width: size.0,
            height: size.1,
        },
        3.0,
        size,
    );
    assert!(
        regions.len() >= 4,
        "expected multiple tiles, got {}",
        regions.len()
    );
    let jobs: Vec<Job> = regions
        .into_iter()
        .enumerate()
        .map(|(idx, r)| Job {
            page: 1,
            scale: 3.0,
            region: Some(r),
            key: format!("cancel-test:{idx}"),
            kind: LayerKind::Tile,
        })
        .collect();

    let tile_gen = AtomicU64::new(10);
    let rendered = render_chunk(
        compiled,
        &jobs,
        CancelToken {
            generation: 10,
            latest: &tile_gen,
        },
        || {
            tile_gen.fetch_add(1, Ordering::AcqRel);
        },
    );
    assert_eq!(
        rendered.len(),
        1,
        "remaining tiles must abort once generation advances"
    );
}

// ---- Phase 2 tests: lint, locate_click, hash conflicts, watcher, CRUD, freeze, prefs ---

#[test]
fn compile_returns_lint_diagnostics_and_problem_page_ranges() {
    let preview = fixture_preview();
    let req = contest_request("", "");
    let latest = AtomicU64::new(1);
    let token = CancelToken {
        generation: 1,
        latest: &latest,
    };
    let res = preview.state.run(&req, 1.0, &[page_view(0)], token);
    assert!(res.error.is_none());
    assert_eq!(res.starts.len(), 3);
    assert_eq!(res.starts[0].label, "A");
    assert_eq!(res.starts[0].id, "contest-zh-a");
    assert_eq!(res.starts[0].page, 1);
    assert_eq!(res.starts[0].first, 2);
    assert!(res.starts[0].count >= 1);
    assert_eq!(res.starts[2].label, "C");
    assert_eq!(res.starts[2].id, "contest-zh-c");
    assert_eq!(res.starts[2].page, 3);
    assert_eq!(res.starts[2].first, 4);
    assert_eq!(res.starts[2].count, 2);

    // Verify xcpc-lint warnings and errors carry stable `code` fields via publish::check.
    let (_dir, ws_preview) = init_temp_preview("lint-codes");
    assert!(
        ws_preview
            .create_problem("p1".into(), "Lint Demo".into())
            .ok
    );
    let bad_md = "只有描述没有输入输出，且引用缺失配图 ![](assets/missing.png)\n";
    let req = PreviewRequest {
        target: "problem".into(),
        id: "p1".into(),
        book: "statements".into(),
        path: "problems/p1/statement.md".into(),
        text: bad_md.into(),
    };
    let lint_res = ws_preview.state.run(&req, 1.0, &[page_view(0)], token);
    assert!(lint_res.error.is_some());
    assert!(
        lint_res
            .diagnostics
            .iter()
            .any(|d| d.severity == "error" && d.code.as_deref() == Some("missing_image")),
        "expected missing_image error, got {:?}",
        lint_res.diagnostics
    );
    assert!(
        lint_res
            .diagnostics
            .iter()
            .any(|d| d.severity == "warning" && d.code.as_deref() == Some("missing_io_section")),
        "expected missing_io_section warning, got {:?}",
        lint_res.diagnostics
    );
}

#[test]
fn read_and_save_enforce_content_hash_conflict_detection() {
    let (dir, preview) = init_temp_preview("hash-conflict");
    assert!(preview.create_problem("p1".into(), "Hash Test".into()).ok);

    // Nonexistent file returns empty hash and no error.
    let missing = preview.read("problems/p1/editorial.md".into());
    assert!(missing.error.is_none());
    assert!(missing.text.is_empty());
    assert!(missing.hash.is_empty());
    assert!(!missing.read_only);

    // Existing file returns SHA-256 hex digest.
    let initial = preview.read("problems/p1/statement.md".into());
    assert!(initial.error.is_none());
    assert_eq!(initial.hash.len(), 64);

    // Saving with matching expected_hash succeeds and returns a new hash.
    let v1 = "第一版正文。\n\n## 输入格式\n\n$n$\n\n## 输出格式\n\n$n$\n";
    let saved = preview.save(
        "problems/p1/statement.md".into(),
        v1.into(),
        Some(initial.hash.clone()),
    );
    assert!(saved.ok);
    assert!(!saved.conflict);
    assert_eq!(saved.hash.len(), 64);
    assert_ne!(saved.hash, initial.hash);

    // Simulate an external edit changing disk contents.
    let external_text = "外部修改版本。\n";
    std::fs::write(dir.0.join("problems/p1/statement.md"), external_text).unwrap();

    // Saving with the stale hash refuses with conflict == true and preserves external file.
    let conflict = preview.save(
        "problems/p1/statement.md".into(),
        "我的未保存改动".into(),
        Some(saved.hash.clone()),
    );
    assert!(!conflict.ok);
    assert!(conflict.conflict);
    assert!(conflict.error.is_some());
    assert_eq!(
        std::fs::read_to_string(dir.0.join("problems/p1/statement.md")).unwrap(),
        external_text
    );

    // Explicitly saving without expected_hash ("keep my version") overwrites atomically.
    let forced = preview.save(
        "problems/p1/statement.md".into(),
        "保留我的版本".into(),
        None,
    );
    assert!(forced.ok);
    assert!(!forced.conflict);
    assert_eq!(
        std::fs::read_to_string(dir.0.join("problems/p1/statement.md")).unwrap(),
        "保留我的版本"
    );
}

#[test]
fn watcher_suppresses_self_writes_and_surfaces_external_edits() {
    let (dir, preview) = init_temp_preview("watcher-events");
    assert!(
        preview
            .create_problem("p1".into(), "Initial Title".into())
            .ok
    );

    // Drain any creation events from create_problem (directory creation / setup).
    let session = preview
        .state
        .watch_session()
        .expect("watcher should be active");
    // macOS FSEvents can batch initial directory-creation events past 180ms under parallel
    // test load; give it a wider drain window before testing self-write suppression.
    let drain_ms = if cfg!(target_os = "macos") { 600 } else { 180 };
    while session
        .rx
        .lock()
        .unwrap()
        .recv_timeout(Duration::from_millis(drain_ms))
        .is_ok()
    {}

    // Self-writes via Preview::save and Preview::save_samples must be suppressed by SelfWriteTracker.
    let f = preview.read("problems/p1/statement.md".into());
    let saved = preview.save(
        "problems/p1/statement.md".into(),
        "自写内容\n\n## 输入格式\n\n1\n\n## 输出格式\n\n1\n".into(),
        Some(f.hash),
    );
    assert!(saved.ok);
    let sample_res = preview.save_samples(
        "p1".into(),
        vec![SamplePairJs {
            name: String::new(),
            input: "1\n".into(),
            output: "1\n".into(),
        }],
    );
    assert!(sample_res.ok);
    assert!(
        session
            .rx
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_millis(260))
            .is_err(),
        "self-writes should be suppressed by SelfWriteTracker"
    );

    // External modification must surface and incrementally update WorkspaceIndex + revision.
    let rev_before = preview.state.revision();
    std::fs::write(
        dir.0.join("problems/p1/problem.toml"),
        "title = \"External Updated Title\"\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n",
    )
    .unwrap();

    let ev = session
        .rx
        .lock()
        .unwrap()
        .recv_timeout(Duration::from_secs(3))
        .expect("expected WatchEvent for external edit");
    let js_ev = preview.state.apply_watch_event(session.id, ev);
    assert_eq!(js_ev.kind, "changed");
    assert!(
        js_ev.paths.iter().any(|p| p == "problems/p1/problem.toml"),
        "expected problem.toml in watch paths, got {:?}",
        js_ev.paths
    );
    assert_eq!(preview.state.revision(), rev_before + 1);

    let hits = preview.search_problems(ProblemSearchQuery {
        text: Some("External Updated".into()),
        ..Default::default()
    });
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "External Updated Title");
}

#[test]
fn watcher_shuts_down_cleanly_on_switch_and_drop() {
    let (_d1, preview) = init_temp_preview("watch-stop-1");
    let d2 = TempDir::new("watch-stop-2");
    xcpc_storage::init_workspace(&d2.0).unwrap();

    let s1 = preview.state.watch_session().expect("session 1");
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let rx1 = s1.rx.clone();
    std::thread::spawn(move || {
        // Drain any initial OS watcher events (e.g. macOS FSEvents creation events)
        // until the channel disconnects on workspace switch.
        let guard = rx1.lock().unwrap();
        while guard.recv().is_ok() {}
        let _ = done_tx.send(true);
    });

    // Switching workspace drops old watcher and wakes the blocked receiver immediately.
    let info = preview.open_workspace(d2.0.display().to_string(), false);
    assert!(info.error.is_none());
    assert!(
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("watcher thread should wake on workspace switch"),
        "old receiver should disconnect on switch"
    );

    // Dropping Preview also wakes a blocked receiver immediately.
    let s2 = preview.state.watch_session().expect("session 2");
    let (drop_tx, drop_rx) = std::sync::mpsc::channel();
    let rx2 = s2.rx.clone();
    std::thread::spawn(move || {
        let guard = rx2.lock().unwrap();
        while guard.recv().is_ok() {}
        let _ = drop_tx.send(true);
    });

    drop(preview);
    assert!(
        drop_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("watcher thread should wake on Preview drop"),
        "receiver should disconnect when Preview is dropped"
    );
}

#[test]
fn workspace_init_recent_workspaces_and_mcp_snippet() {
    let data = TempDir::new("prefs-data");
    let ws1 = TempDir::new("ws-init-1");
    let ws2 = TempDir::new("ws-init-2");

    let preview = Preview::new(Some(data.0.display().to_string()));
    let info1 = preview.init_workspace(ws1.0.display().to_string(), None);
    assert!(info1.error.is_none());
    assert!(ws1.0.join("workspace.toml").is_file());
    assert!(ws1.0.join("AGENTS.md").is_file());
    assert!(ws1.0.join(".gitignore").is_file());

    // Re-initializing never overwrites an existing user AGENTS.md.
    std::fs::write(ws1.0.join("AGENTS.md"), "# Custom Guide\n").unwrap();
    let info1_again = preview.init_workspace(ws1.0.display().to_string(), None);
    assert!(info1_again.error.is_none());
    assert_eq!(
        std::fs::read_to_string(ws1.0.join("AGENTS.md")).unwrap(),
        "# Custom Guide\n"
    );

    // Opening a second workspace moves it to the front of recent_workspaces.
    let info2 = preview.init_workspace(ws2.0.display().to_string(), None);
    assert!(info2.error.is_none());
    let recent = preview.recent_workspaces();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0], info2.root);
    assert_eq!(recent[1], info1.root);

    // Verify MCP config snippet is valid JSON with the active workspace path.
    let dir = data.0.join("cli");
    std::fs::create_dir(&dir).unwrap();
    let binary = dir.join(if cfg!(windows) { "xcpc.exe" } else { "xcpc" });
    std::fs::write(&binary, b"test executable").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let snippet = preview.mcp_config_snippet();
    let parsed: JsonValue = snippet.parse().expect("valid JSON snippet");
    assert_eq!(
        parsed["mcpServers"]["xcpc"]["command"],
        binary.display().to_string()
    );
    let args = parsed["mcpServers"]["xcpc"]["args"].as_array().unwrap();
    assert_eq!(args.len(), 3);
    assert_eq!(args[0], "-w");
    assert_eq!(args[1], info2.root);
    assert_eq!(args[2], "mcp");
    let readonly = preview.open_workspace(info1.root, true);
    assert!(readonly.read_only);
    let parsed: JsonValue = preview.mcp_config_snippet().parse().unwrap();
    assert_eq!(parsed["mcpServers"]["xcpc"]["args"][3], "--read-only");
}

#[test]
fn problem_library_crud_search_facets_samples_and_solutions() {
    let (dir, preview) = init_temp_preview("problem-crud");

    assert!(
        preview
            .create_problem("two-sum".into(), "Two Sum".into())
            .ok
    );
    assert!(
        preview
            .create_problem("seg-tree".into(), "Segment Tree".into())
            .ok
    );

    // Inject a comment and an unknown Phase 3 key to verify toml_edit preserves them.
    let toml_path = dir.0.join("problems/two-sum/problem.toml");
    let raw = std::fs::read_to_string(&toml_path).unwrap();
    std::fs::write(
        &toml_path,
        format!("# keep this comment\n{raw}\ncustom_phase3_key = 42\n"),
    )
    .unwrap();

    let upd = preview.update_problem_meta(
        "two-sum".into(),
        ProblemMetaPatchJs {
            title: Some("Two Sum Revised".into()),
            difficulty: Patch::Set(2),
            tags: Some(vec!["dp".into(), "math".into()]),
            author: Patch::Set("Alice".into()),
            time: Patch::Set("2s".into()),
            memory: Patch::Keep,
            input: Patch::Keep,
            output: Patch::Keep,
            sources: Some(vec![ProblemSourceJs {
                platform: "codeforces".into(),
                id: "1999A".into(),
                url: Some("https://codeforces.com/problemset/problem/1999/A".into()),
                difficulty: None,
            }]),
            ..Default::default()
        },
    );
    assert!(upd.ok, "update_problem_meta failed: {:?}", upd.error);
    let updated_toml = std::fs::read_to_string(&toml_path).unwrap();
    assert!(updated_toml.contains("# keep this comment"));
    assert!(updated_toml.contains("custom_phase3_key = 42"));

    assert!(
        preview
            .update_problem_meta(
                "seg-tree".into(),
                ProblemMetaPatchJs {
                    difficulty: Patch::Set(4),
                    tags: Some(vec!["data-structures".into(), "math".into()]),
                    sources: Some(vec![ProblemSourceJs {
                        platform: "atcoder".into(),
                        id: "abc300_g".into(),
                        url: None,
                        difficulty: None,
                    }]),
                    ..Default::default()
                },
            )
            .ok
    );

    // Search with structured filters and normalized text.
    let by_tag = preview.search_problems(ProblemSearchQuery {
        tags: vec!["math".into()],
        difficulty_min: Some(3),
        ..Default::default()
    });
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].id, "seg-tree");

    let by_platform = preview.search_problems(ProblemSearchQuery {
        platform: Some("codeforces".into()),
        ..Default::default()
    });
    assert_eq!(by_platform.len(), 1);
    assert_eq!(by_platform[0].id, "two-sum");

    let facets = preview.workspace_facets();
    assert_eq!(facets.tags, vec!["data-structures", "dp", "math"]);
    assert_eq!(facets.platforms, vec!["atcoder", "codeforces"]);

    // Save samples with BOM & \r, then reorder & shrink.
    let save_s = preview.save_samples(
        "two-sum".into(),
        vec![
            SamplePairJs {
                name: String::new(),
                input: "\u{FEFF}1 2\r\n".into(),
                output: "3\r\n".into(),
            },
            SamplePairJs {
                name: String::new(),
                input: "4 5\n".into(),
                output: "9\n".into(),
            },
        ],
    );
    assert!(save_s.ok);

    // Add a solution file and test read_solution (read-only + path traversal blocked).
    std::fs::create_dir_all(dir.0.join("problems/two-sum/solutions")).unwrap();
    std::fs::write(
        dir.0.join("problems/two-sum/solutions/std.cpp"),
        "int main() { return 0; }\n",
    )
    .unwrap();

    let detail = preview.problem_detail("two-sum".into());
    assert!(detail.error.is_none());
    assert_eq!(detail.title, "Two Sum Revised");
    assert_eq!(detail.difficulty, Some(2));
    assert_eq!(detail.author.as_deref(), Some("Alice"));
    assert_eq!(detail.limits.time.as_deref(), Some("2s"));
    assert_eq!(detail.samples.len(), 2);
    assert_eq!(detail.samples[0].name, "01");
    assert_eq!(detail.samples[0].input, "1 2\n");
    assert_eq!(detail.samples[0].output, "3\n");
    assert_eq!(detail.solutions, vec!["std.cpp"]);
    assert_eq!(detail.statement.hash.len(), 64);

    let sol = preview.read_solution("two-sum".into(), "std.cpp".into());
    assert!(sol.error.is_none());
    assert!(sol.read_only);
    assert!(sol.text.contains("int main()"));

    let bad_sol = preview.read_solution("two-sum".into(), "../problem.toml".into());
    assert!(bad_sol.error.is_some());

    // Deleting a problem referenced by an unfrozen contest fails with referencing_contests.
    assert!(preview.create_contest("c1".into(), "Round 1".into()).ok);
    assert!(
        preview
            .compose_contest("c1".into(), vec!["two-sum".into()])
            .ok
    );

    let detail_ref = preview.problem_detail("two-sum".into());
    assert_eq!(detail_ref.referencing_contests, vec!["c1"]);

    let del_blocked = preview.delete_problem("two-sum".into());
    assert!(!del_blocked.ok);
    assert_eq!(del_blocked.code.as_deref(), Some("problem_referenced"));
    assert_eq!(del_blocked.referencing_contests, vec!["c1"]);

    // Removing from contest unblocks deletion.
    assert!(preview.compose_contest("c1".into(), vec![]).ok);
    let del_ok = preview.delete_problem("two-sum".into());
    assert!(del_ok.ok);
    assert!(
        preview
            .search_problems(ProblemSearchQuery::default())
            .iter()
            .all(|p| p.id != "two-sum")
    );
}

#[test]
fn contest_compose_override_stats_freeze_and_unfreeze() {
    let (dir, preview) = init_temp_preview("contest-flow");

    for (id, title, rating, tags) in [
        ("pa", "Alpha", Some(1), vec!["greedy"]),
        ("pb", "Beta", Some(3), vec!["dp", "greedy"]),
        ("pc", "Gamma", None, vec!["graphs"]),
    ] {
        assert!(preview.create_problem(id.into(), title.into()).ok);
        assert!(
            preview
                .update_problem_meta(
                    id.into(),
                    ProblemMetaPatchJs {
                        difficulty: match rating {
                            Some(r) => Patch::Set(r),
                            None => Patch::Clear,
                        },
                        tags: Some(tags.into_iter().map(str::to_owned).collect()),
                        ..Default::default()
                    },
                )
                .ok
        );
        let stmt = format!(
            "题目 {title} 正文。\n\n## 输入格式\n\n一个整数 $n$。\n\n## 输出格式\n\n输出答案。\n"
        );
        assert!(
            preview
                .save(format!("problems/{id}/statement.md"), stmt, None)
                .ok
        );
    }
    assert!(
        preview
            .save(
                "problems/pa/editorial.md".into(),
                "Alpha 题解。\n".into(),
                None
            )
            .ok
    );

    // Create contest & reject duplicate creation.
    assert!(
        preview
            .create_contest("r1".into(), "Spring Round".into())
            .ok
    );
    let dup = preview.create_contest("r1".into(), "Other".into());
    assert!(!dup.ok);
    assert_eq!(dup.code.as_deref(), Some("conflict"));

    // Compose A=pa, B=pb, C=pc.
    assert!(
        preview
            .compose_contest("r1".into(), vec!["pa".into(), "pb".into(), "pc".into()])
            .ok
    );

    // Update contest metadata.
    assert!(
        preview
            .update_contest_meta(
                "r1".into(),
                ContestMetaPatchJs {
                    location: Patch::Set("上海".into()),
                    date: Patch::Set("2026 年 11 月 20 日".into()),
                    blank_pages: Some(true),
                    ..Default::default()
                },
            )
            .ok
    );

    // Set overrides on B (pb): title, time, show_metadata.
    assert!(
        preview
            .set_override(
                "r1".into(),
                "B".into(),
                OverridePatchJs {
                    title: Patch::Set("Beta Custom".into()),
                    time: Patch::Set("3s".into()),
                    show_metadata: Patch::Set(false),
                    ..Default::default()
                },
            )
            .ok
    );

    let detail = preview.contest_detail("r1".into());
    assert!(detail.error.is_none());
    assert_eq!(detail.location.as_deref(), Some("上海"));
    assert!(detail.blank_pages);
    assert!(detail.has_cover);
    assert_eq!(detail.items.len(), 3);
    assert_eq!(detail.items[1].label, "B");
    assert_eq!(detail.items[1].title, "Beta Custom");
    assert_eq!(detail.items[1].original_title, "Beta");
    assert_eq!(detail.items[1].limits.time.as_deref(), Some("3s"));
    assert_eq!(detail.items[1].original_limits.time.as_deref(), Some("1s"));
    assert!(!detail.items[1].show_metadata);
    assert!(detail.items[1].default_show_metadata);
    assert!(detail.items[1].overridden_title);
    assert!(detail.items[1].overridden_time);
    assert!(!detail.items[1].overridden_memory);
    assert!(detail.items[1].overridden_show_metadata);

    // Reorder: move pb to A -> overrides stay attached to pb!
    assert!(
        preview
            .compose_contest("r1".into(), vec!["pb".into(), "pa".into(), "pc".into()])
            .ok
    );
    let reordered = preview.contest_detail("r1".into());
    assert_eq!(reordered.items[0].label, "A");
    assert_eq!(reordered.items[0].id, "pb");
    assert_eq!(reordered.items[0].title, "Beta Custom");
    assert!(reordered.items[0].overridden_title);
    assert!(reordered.items[0].overridden_time);

    // Restoring title to library value & clearing time removes both override flags.
    assert!(
        preview
            .set_override(
                "r1".into(),
                "A".into(),
                OverridePatchJs {
                    title: Patch::Set("Beta".into()),
                    time: Patch::Clear,
                    ..Default::default()
                },
            )
            .ok
    );
    let restored = preview.contest_detail("r1".into());
    assert!(!restored.items[0].overridden_title);
    assert!(!restored.items[0].overridden_time);
    assert!(restored.items[0].overridden_show_metadata);

    // Contest stats: difficulty levels + unrated + sorted tag counts.
    let stats = preview.contest_stats("r1".into());
    assert!(stats.error.is_none());
    assert_eq!(stats.problem_count, 3);
    assert_eq!(stats.difficulty_levels, vec![1, 0, 1, 0, 0]);
    assert_eq!(stats.unrated_count, 1);
    assert_eq!(stats.tag_counts[0].tag, "greedy");
    assert_eq!(stats.tag_counts[0].count, 2);

    // Break an image in pa -> freeze must refuse without writing snapshot/.
    assert!(
        preview
            .save(
                "problems/pa/statement.md".into(),
                "坏图 ![](assets/nope.png)\n\n## 输入格式\n\n1\n\n## 输出格式\n\n1\n".into(),
                None,
            )
            .ok
    );
    let fail_freeze = preview.state.freeze_contest("r1");
    assert!(!fail_freeze.ok);
    assert!(!fail_freeze.frozen);
    assert!(
        fail_freeze
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("missing_image"))
    );
    assert!(!dir.0.join("contests/r1/snapshot").exists());

    // Fix pa -> freeze succeeds, writes statements & editorial PDFs, enforces read-only.
    assert!(
        preview
            .save(
                "problems/pa/statement.md".into(),
                "正常题面。\n\n## 输入格式\n\n1\n\n## 输出格式\n\n1\n".into(),
                None,
            )
            .ok
    );
    let ok_freeze = preview.state.freeze_contest("r1");
    assert!(ok_freeze.ok, "freeze failed: {:?}", ok_freeze.error);
    assert!(ok_freeze.frozen);
    assert_eq!(ok_freeze.outputs.len(), 2);
    assert!(dir.0.join("contests/r1/snapshot/r1.pdf").is_file());
    assert!(
        dir.0
            .join("contests/r1/snapshot/r1-editorial.pdf")
            .is_file()
    );

    let frozen_detail = preview.contest_detail("r1".into());
    assert!(frozen_detail.frozen);
    assert!(!frozen_detail.items[0].overridden_show_metadata);

    let frozen_write = preview.compose_contest("r1".into(), vec!["pa".into()]);
    assert!(!frozen_write.ok);
    assert_eq!(frozen_write.code.as_deref(), Some("contest_frozen"));

    // Modify library problem pa -> unfreeze_diff detects statement_changed.
    assert!(
        preview
            .save(
                "problems/pa/statement.md".into(),
                "修改后的题面。\n\n## 输入格式\n\n1\n\n## 输出格式\n\n1\n".into(),
                None,
            )
            .ok
    );
    let diff = preview.unfreeze_diff("r1".into());
    assert!(diff.ok);
    assert_eq!(diff.diffs.len(), 1);
    assert_eq!(diff.diffs[0].problem_id, "pa");
    assert_eq!(diff.diffs[0].kinds, vec!["statement_changed"]);
    assert_eq!(diff.diffs[0].changed_files, vec!["statement.md"]);

    // Unfreeze deletes snapshot/ and restores mutability.
    let unfrozen = preview.unfreeze_contest("r1".into());
    assert!(unfrozen.ok);
    assert!(!dir.0.join("contests/r1/snapshot").exists());
    assert!(!preview.contest_detail("r1".into()).frozen);
    assert!(preview.compose_contest("r1".into(), vec!["pa".into()]).ok);
}

#[test]
fn remove_problem_from_contest_relabels_handles_missing_and_respects_frozen() {
    let (dir, preview) = init_temp_preview("contest-remove-problem");

    for (id, title) in [("pa", "Alpha"), ("pb", "Beta"), ("pc", "Gamma")] {
        assert!(preview.create_problem(id.into(), title.into()).ok);
        let stmt = format!(
            "题目 {title} 正文。\n\n## 输入格式\n\n一个整数 $n$。\n\n## 输出格式\n\n输出答案。\n"
        );
        assert!(
            preview
                .save(format!("problems/{id}/statement.md"), stmt, None)
                .ok
        );
    }

    assert!(
        preview
            .create_contest("r1".into(), "Spring Round".into())
            .ok
    );
    assert!(
        preview
            .compose_contest("r1".into(), vec!["pa".into(), "pb".into(), "pc".into()])
            .ok
    );
    assert!(
        preview
            .set_override(
                "r1".into(),
                "C".into(),
                OverridePatchJs {
                    title: Patch::Set("Gamma Override".into()),
                    ..Default::default()
                },
            )
            .ok
    );

    // 1. Normal removal: removing pb relabels pa->A, pc->B while preserving pc's override,
    //    and unblocks deleting pb from the library.
    assert!(
        preview
            .remove_problem_from_contest("r1".into(), "pb".into())
            .ok
    );
    let detail = preview.contest_detail("r1".into());
    let labels_and_ids: Vec<(String, String)> = detail
        .items
        .iter()
        .map(|i| (i.label.clone(), i.id.clone()))
        .collect();
    assert_eq!(
        labels_and_ids,
        vec![
            ("A".to_owned(), "pa".to_owned()),
            ("B".to_owned(), "pc".to_owned()),
        ]
    );
    assert!(detail.items[1].overridden_title);
    assert_eq!(detail.items[1].title, "Gamma Override");
    assert!(preview.delete_problem("pb".into()).ok);

    // 2. Missing problem removal: deleting problems/pc externally leaves a broken reference;
    //    remove_problem_from_contest still removes it cleanly.
    std::fs::remove_dir_all(dir.0.join("problems/pc")).unwrap();
    assert!(
        preview
            .remove_problem_from_contest("r1".into(), "pc".into())
            .ok
    );
    let after_missing = preview.contest_detail("r1".into());
    assert_eq!(after_missing.items.len(), 1);
    assert_eq!(after_missing.items[0].id, "pa");
    assert_eq!(after_missing.items[0].label, "A");

    // 3. Frozen contest rejection.
    let frozen = preview.state.freeze_contest("r1");
    assert!(frozen.ok, "freeze failed: {:?}", frozen.error);
    let frozen_rm = preview.remove_problem_from_contest("r1".into(), "pa".into());
    assert!(!frozen_rm.ok);
    assert_eq!(frozen_rm.code.as_deref(), Some("contest_frozen"));

    // 4. Archived contest rejection.
    assert!(preview.unfreeze_contest("r1".into()).ok);
    assert!(preview.set_contest_archived("r1".into(), true).ok);
    let archived_rm = preview.remove_problem_from_contest("r1".into(), "pa".into());
    assert!(!archived_rm.ok);
    assert_eq!(archived_rm.code.as_deref(), Some("contest_archived"));
}

#[test]
fn fuzzy_jump_frecency_and_prefs_persistence() {
    let data = TempDir::new("prefs-frecency");
    let ws = TempDir::new("ws-frecency");

    let preview = Preview::new(Some(data.0.display().to_string()));
    assert!(
        preview
            .init_workspace(ws.0.display().to_string(), None)
            .error
            .is_none()
    );
    assert!(
        preview
            .create_problem("graph-a".into(), "Graph Walk".into())
            .ok
    );
    assert!(
        preview
            .create_problem("graph-b".into(), "Graph Walk".into())
            .ok
    );
    assert!(preview.create_contest("c1".into(), "Contest One".into()).ok);
    assert!(
        preview
            .compose_contest("c1".into(), vec!["graph-a".into(), "graph-b".into()])
            .ok
    );

    // Inside active contest `c1`, typing `"B"` ranks contest item B first.
    let label_hits = preview.fuzzy_jump("B".into(), Some("c1".into()));
    assert!(!label_hits.is_empty());
    assert_eq!(label_hits[0].kind, "contest_item");
    assert_eq!(label_hits[0].label.as_deref(), Some("B"));
    assert_eq!(label_hits[0].id, "graph-b");
    assert_eq!(label_hits[0].contest_id.as_deref(), Some("c1"));

    // Visiting `problem:graph-b` boosts it above `problem:graph-a` for identical query.
    preview.record_visit("problem:graph-b".into());
    preview.record_visit("problem:graph-b".into());
    let boosted = preview.fuzzy_jump("graph".into(), None);
    assert_eq!(boosted[0].kind, "problem");
    assert_eq!(boosted[0].id, "graph-b");

    // Save preferences (and verify split_ratio clamping + preserving frecency).
    let mut prefs = preview.load_prefs();
    prefs.split_ratio = 0.62;
    prefs.last_space = "contests".into();
    prefs.last_target = Some("contest".into());
    prefs.last_id = Some("c1".into());
    prefs.last_label = Some("B".into());
    prefs.last_book = "editorial".into();
    prefs.props_open = false;
    preview.save_prefs(prefs.clone());

    // Restarting with the same data_dir restores prefs AND persisted Frecency!
    drop(preview);
    let restarted = Preview::new(Some(data.0.display().to_string()));
    assert!(
        restarted
            .open_workspace(ws.0.display().to_string(), false)
            .error
            .is_none()
    );
    let loaded = restarted.load_prefs();
    assert!((loaded.split_ratio - 0.62).abs() < 1e-9);
    assert_eq!(loaded.last_space, "contests");
    assert_eq!(loaded.last_target.as_deref(), Some("contest"));
    assert_eq!(loaded.last_id.as_deref(), Some("c1"));
    assert_eq!(loaded.last_label.as_deref(), Some("B"));
    assert_eq!(loaded.last_book, "editorial");
    assert!(!loaded.props_open);

    let boosted_after_restart = restarted.fuzzy_jump("graph".into(), None);
    assert_eq!(boosted_after_restart[0].id, "graph-b");

    // Legacy `last-workspace` migration when `prefs.json` is absent.
    let legacy_data = TempDir::new("legacy-prefs");
    std::fs::write(
        legacy_data.0.join("last-workspace"),
        format!("{}\n", ws.0.display()),
    )
    .unwrap();
    let migrated = Preview::new(Some(legacy_data.0.display().to_string()));
    assert_eq!(migrated.recent_workspaces().len(), 1);
    let expected_ws = xcpc_storage::canonicalize_clean(&ws.0)
        .unwrap_or_else(|_| ws.0.clone())
        .display()
        .to_string();
    assert_eq!(migrated.recent_workspaces()[0], expected_ws);

    // Verify invalid split_ratio is safely clamped.
    migrated.save_prefs(AppPrefsJs {
        split_ratio: f64::NAN,
        ..Default::default()
    });
    assert!((migrated.load_prefs().split_ratio - 0.5).abs() < 1e-9);
}

#[test]
fn export_status_tracks_freshness_unsaved_edits_and_restart_mtime() {
    let (dir, preview) = init_temp_preview("export-freshness");
    assert!(preview.create_problem("p1".into(), "Fresh Demo".into()).ok);
    let stmt_v1 = "题面第一版。\n\n## 输入格式\n\n一个整数 $n$。\n\n## 输出格式\n\n输出答案。\n";
    let ed_v1 = "题解第一版。\n";
    assert!(
        preview
            .save("problems/p1/statement.md".into(), stmt_v1.into(), None)
            .ok
    );
    assert!(
        preview
            .save("problems/p1/editorial.md".into(), ed_v1.into(), None)
            .ok
    );

    let stmt_req = PreviewRequest {
        target: "problem".into(),
        id: "p1".into(),
        book: "statements".into(),
        path: "problems/p1/statement.md".into(),
        text: stmt_v1.into(),
    };
    let ed_req = PreviewRequest {
        target: "problem".into(),
        id: "p1".into(),
        book: "editorial".into(),
        path: "problems/p1/editorial.md".into(),
        text: ed_v1.into(),
    };

    // 1. Before any export, neither PDF exists nor is fresh.
    let s0 = preview.export_status(stmt_req.clone());
    assert_eq!(s0.statements.rel_path, "build/Fresh Demo.pdf");
    assert!(!s0.statements.exists);
    assert!(!s0.statements.fresh);
    assert_eq!(s0.editorial.rel_path, "build/Fresh Demo-题解.pdf");
    assert!(!s0.editorial.exists);
    assert!(!s0.editorial.fresh);

    // 2. Export statements and editorial -> both become fresh.
    let exp_s = preview.state.export(&stmt_req);
    assert!(
        exp_s.error.is_none(),
        "export stmt error: {:?}",
        exp_s.error
    );
    let s1 = preview.export_status(stmt_req.clone());
    assert!(s1.statements.exists && s1.statements.fresh);
    assert!(!s1.editorial.exists && !s1.editorial.fresh);

    let exp_e = preview.state.export(&ed_req);
    assert!(exp_e.error.is_none(), "export ed error: {:?}", exp_e.error);
    let s2 = preview.export_status(stmt_req.clone());
    assert!(s2.statements.exists && s2.statements.fresh);
    assert!(s2.editorial.exists && s2.editorial.fresh);

    // 3. Unsaved edit to statement.md invalidates statements only; editorial remains fresh.
    let dirty_stmt_req = PreviewRequest {
        text: format!("{stmt_v1}\n额外未保存一行。\n"),
        ..stmt_req.clone()
    };
    let s3 = preview.export_status(dirty_stmt_req);
    assert!(s3.statements.exists && !s3.statements.fresh);
    assert!(s3.editorial.exists && s3.editorial.fresh);

    // Undoing back to disk text immediately restores statements freshness.
    let s3_undo = preview.export_status(stmt_req.clone());
    assert!(s3_undo.statements.fresh);

    // 4. Saving modified statement.md invalidates statements via fingerprint (even within same mtime tick);
    //    reverting disk text back to stmt_v1 restores freshness!
    let stmt_v2 = "题面第二版。\n\n## 输入格式\n\n$n$\n\n## 输出格式\n\n$n$\n";
    assert!(
        preview
            .save("problems/p1/statement.md".into(), stmt_v2.into(), None)
            .ok
    );
    let s4 = preview.export_status(PreviewRequest {
        text: stmt_v2.into(),
        ..stmt_req.clone()
    });
    assert!(s4.statements.exists && !s4.statements.fresh);
    assert!(s4.editorial.exists && s4.editorial.fresh);

    assert!(
        preview
            .save("problems/p1/statement.md".into(), stmt_v1.into(), None)
            .ok
    );
    let s4_revert = preview.export_status(stmt_req.clone());
    assert!(s4_revert.statements.fresh);

    // 5. Restart recovery: fresh Preview without in-session export map uses mtime comparison.
    //    Re-export after a short sleep so pdf_mtime is strictly >= all source mtimes.
    std::thread::sleep(Duration::from_millis(25));
    assert!(preview.state.export(&stmt_req).error.is_none());
    assert!(preview.state.export(&ed_req).error.is_none());

    let restarted = Preview::new(None);
    assert!(
        restarted
            .open_workspace(dir.0.display().to_string(), false)
            .error
            .is_none()
    );
    let r0 = restarted.export_status(stmt_req.clone());
    assert!(r0.statements.exists && r0.statements.fresh);
    assert!(r0.editorial.exists && r0.editorial.fresh);

    // Unsaved edit after restart still marks only that book stale.
    let r_dirty = restarted.export_status(PreviewRequest {
        text: "未保存修改".into(),
        ..stmt_req.clone()
    });
    assert!(!r_dirty.statements.fresh);
    assert!(r_dirty.editorial.fresh);

    // Modifying statement.md on disk advances its mtime past pdf_mtime -> statements stale, editorial fresh.
    std::thread::sleep(Duration::from_millis(25));
    assert!(
        restarted
            .save("problems/p1/statement.md".into(), stmt_v2.into(), None)
            .ok
    );
    let r1 = restarted.export_status(PreviewRequest {
        text: stmt_v2.into(),
        ..stmt_req.clone()
    });
    assert!(r1.statements.exists && !r1.statements.fresh);
    assert!(r1.editorial.exists && r1.editorial.fresh);

    // 6. Frozen contest isolation: editing library problem does not stale a frozen contest's PDF.
    assert!(
        restarted
            .create_contest("c1".into(), "Frozen Fresh".into())
            .ok
    );
    assert!(restarted.compose_contest("c1".into(), vec!["p1".into()]).ok);
    let frozen = restarted.state.freeze_contest("c1");
    assert!(frozen.ok, "freeze error: {:?}", frozen.error);
    let contest_req = PreviewRequest {
        target: "contest".into(),
        id: "c1".into(),
        book: "statements".into(),
        path: String::new(),
        text: String::new(),
    };
    std::thread::sleep(Duration::from_millis(25));
    assert!(restarted.state.export(&contest_req).error.is_none());
    std::thread::sleep(Duration::from_millis(25));
    assert!(
        restarted
            .save("problems/p1/statement.md".into(), stmt_v1.into(), None)
            .ok
    );
    let c_in_session = restarted.export_status(contest_req.clone());
    assert!(c_in_session.statements.exists && c_in_session.statements.fresh);

    let restarted2 = Preview::new(None);
    assert!(
        restarted2
            .open_workspace(dir.0.display().to_string(), false)
            .error
            .is_none()
    );
    let c_after_restart = restarted2.export_status(contest_req);
    assert!(c_after_restart.statements.exists && c_after_restart.statements.fresh);
}

#[test]
fn last_workspace_missing_flags_deleted_or_invalid_remembered_workspace() {
    let empty_cwd = TempDir::new("empty-cwd");

    // 1. Fresh launch with no history -> last_workspace_missing is false.
    let fresh_data = TempDir::new("fresh-data");
    let fresh_state =
        crate::state::State::new_with_sources(Some(fresh_data.0.clone()), None, &empty_cwd.0);
    let fresh_info = fresh_state.info();
    assert!(fresh_info.root.is_empty());
    assert!(!fresh_info.last_workspace_missing);

    // 2. Remembered workspace in prefs.json whose directory was deleted -> true.
    let deleted_data = TempDir::new("deleted-data");
    let gone = empty_cwd.0.join("no-such-workspace");
    std::fs::write(
        deleted_data.0.join("prefs.json"),
        format!(
            r#"{{"recentWorkspaces":[{:?}]}}"#,
            gone.display().to_string()
        ),
    )
    .unwrap();
    let missing_state =
        crate::state::State::new_with_sources(Some(deleted_data.0.clone()), None, &empty_cwd.0);
    let missing_info = missing_state.info();
    assert!(missing_info.root.is_empty());
    assert!(missing_info.last_workspace_missing);

    // 3. Remembered directory exists on disk but lacks workspace.toml -> true.
    let invalid_ws = TempDir::new("no-toml-dir");
    let invalid_data = TempDir::new("invalid-data");
    std::fs::write(
        invalid_data.0.join("prefs.json"),
        format!(
            r#"{{"recentWorkspaces":[{:?}]}}"#,
            invalid_ws.0.display().to_string()
        ),
    )
    .unwrap();
    let invalid_state =
        crate::state::State::new_with_sources(Some(invalid_data.0.clone()), None, &empty_cwd.0);
    let invalid_info = invalid_state.info();
    assert!(invalid_info.root.is_empty());
    assert!(invalid_info.last_workspace_missing);

    // 4. Legacy last-workspace pointing to a deleted path -> true; opening a valid workspace resets to false.
    let legacy_data = TempDir::new("legacy-missing");
    std::fs::write(
        legacy_data.0.join("last-workspace"),
        format!("{}\n", gone.display()),
    )
    .unwrap();
    let legacy_state =
        crate::state::State::new_with_sources(Some(legacy_data.0.clone()), None, &empty_cwd.0);
    assert!(legacy_state.info().last_workspace_missing);

    let valid_ws = TempDir::new("valid-reopen");
    let ws = xcpc_storage::init_workspace(&valid_ws.0).unwrap();
    let old = legacy_state.install_workspace(ws);
    drop(old);
    assert!(!legacy_state.info().last_workspace_missing);
    assert!(!legacy_state.info().root.is_empty());
}

#[test]
fn reveal_in_folder_enforces_workspace_sandbox_and_existence() {
    let (dir, preview) = init_temp_preview("reveal-sandbox");
    assert!(preview.create_problem("p1".into(), "Reveal".into()).ok);

    // Valid relative path inside workspace.
    let rel_ok = preview
        .state
        .resolve_reveal_path("problems/p1/statement.md");
    assert!(rel_ok.is_ok(), "relative reveal failed: {:?}", rel_ok);

    // Valid absolute path inside workspace.
    let abs_target = dir.0.join("problems/p1/problem.toml");
    let abs_ok = preview
        .state
        .resolve_reveal_path(&abs_target.display().to_string());
    assert!(abs_ok.is_ok(), "absolute reveal failed: {:?}", abs_ok);

    // Missing file returns not_found.
    let missing = preview
        .state
        .resolve_reveal_path("build/does-not-exist.pdf")
        .unwrap_err();
    assert!(!missing.ok);
    assert_eq!(missing.code.as_deref(), Some("not_found"));

    // Relative path traversal outside workspace is rejected with path_escape.
    let outside = TempDir::new("reveal-outside");
    let outside_file = outside.0.join("secret.txt");
    std::fs::write(&outside_file, "secret").unwrap();

    let rel_escape = preview
        .state
        .resolve_reveal_path("../escape.txt")
        .unwrap_err();
    assert_eq!(rel_escape.code.as_deref(), Some("path_escape"));

    // Absolute path outside workspace is rejected with path_escape.
    let abs_escape = preview
        .state
        .resolve_reveal_path(&outside_file.display().to_string())
        .unwrap_err();
    assert_eq!(abs_escape.code.as_deref(), Some("path_escape"));

    // Symlink inside workspace pointing outside workspace is rejected with path_escape.
    #[cfg(unix)]
    {
        let link = dir.0.join("problems/p1/evil-link.txt");
        std::os::unix::fs::symlink(&outside_file, &link).unwrap();
        let sym_escape = preview
            .state
            .resolve_reveal_path("problems/p1/evil-link.txt")
            .unwrap_err();
        assert_eq!(sym_escape.code.as_deref(), Some("path_escape"));
    }
}

#[test]
fn prefs_preserves_window_state_and_exposes_snapshots_dir() {
    let data = TempDir::new("prefs-seams");
    assert_eq!(
        crate::prefs::snapshots_dir(&data.0),
        data.0.join("snapshots")
    );

    // Default prefs.json omits `windowState` when absent.
    let preview = Preview::new(Some(data.0.display().to_string()));
    preview.save_prefs(AppPrefsJs {
        split_ratio: 0.48,
        ..Default::default()
    });
    let raw_without = std::fs::read_to_string(data.0.join("prefs.json")).unwrap();
    assert!(
        !raw_without.contains("windowState"),
        "windowState should be omitted when None: {raw_without}"
    );

    // Inject a Phase 2.5 `windowState` payload and ensure `save_prefs` preserves it verbatim.
    let mut parsed: JsonValue = raw_without.parse().unwrap();
    parsed["windowState"] = r#"{"width":1360,"height":860,"maximized":false}"#.parse().unwrap();
    std::fs::write(data.0.join("prefs.json"), format!("{parsed:#}\n")).unwrap();

    let reloaded = Preview::new(Some(data.0.display().to_string()));
    let mut app = reloaded.load_prefs();
    app.split_ratio = 0.55;
    reloaded.save_prefs(app);

    let after: JsonValue = std::fs::read_to_string(data.0.join("prefs.json"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(after["windowState"]["width"], 1360);
    assert_eq!(after["windowState"]["height"], 860);
    assert_eq!(after["windowState"]["maximized"], false);
    assert!((after["splitRatio"].as_f64().unwrap() - 0.55).abs() < 1e-9);
}

#[test]
fn ui_methods_do_not_block_while_compiler_lock_is_held() {
    let (_dir, preview) = init_temp_preview("non-blocking-ui");
    assert!(preview.create_problem("p1".into(), "Smooth".into()).ok);
    assert!(preview.create_contest("c1".into(), "Contest".into()).ok);
    assert!(preview.compose_contest("c1".into(), vec!["p1".into()]).ok);

    let md = "## 题目描述\n\n给定整数 $n$。\n\n## 输入格式\n\n一行一个整数。\n\n## 输出格式\n\n一行一个整数。\n";
    assert!(
        preview
            .save("problems/p1/statement.md".into(), md.into(), None)
            .ok
    );

    let req = PreviewRequest {
        target: "contest".into(),
        id: "c1".into(),
        book: "statements".into(),
        path: "problems/p1/statement.md".into(),
        text: md.into(),
    };
    let latest = AtomicU64::new(1);
    let token = CancelToken {
        generation: 1,
        latest: &latest,
    };
    let compiled = preview.state.run(&req, 1.0, &[page_view(0)], token);
    assert!(compiled.error.is_none());

    // Simulate an in-flight background Typst compilation by holding `compiler` lock on the
    // current thread. If ANY UI-thread bridge method attempted to lock `compiler`, it would
    // immediately deadlock here.
    let _compiler_guard = preview.state.render.compiler.lock().unwrap();

    // Fast UI queries & mutations must all complete immediately without touching `compiler`.
    let ws_info = preview.workspace();
    assert_eq!(ws_info.problems.len(), 1);
    assert_eq!(ws_info.contests.len(), 1);
    let tpl_json: serde_json::Value = serde_json::from_str(&preview.list_templates_json()).unwrap();
    assert!(tpl_json["templates"].is_array());
    assert!(!preview.has_package("p1".into()));
    assert!(
        preview
            .read("problems/p1/statement.md".into())
            .error
            .is_none()
    );
    assert!(preview.problem_detail("p1".into()).error.is_none());
    assert!(preview.contest_detail("c1".into()).error.is_none());
    assert!(
        !preview
            .search_problems(ProblemSearchQuery::default())
            .is_empty()
    );
    let _ = preview.workspace_facets();
    let _ = preview.export_status(req.clone());
    let _ = preview.fuzzy_jump("p1".into(), Some("c1".into()));
    let prefs = preview.load_prefs();
    preview.save_prefs(prefs);

    // Same-text `save()` succeeds without blocking and preserves the compiled snapshot!
    let rev_before = preview.state.revision();
    let saved = preview.save("problems/p1/statement.md".into(), md.into(), None);
    assert!(saved.ok);
    assert_eq!(preview.state.revision(), rev_before);

    // Different-text `save()` also succeeds without blocking and invalidates revision.
    let saved2 = preview.save(
        "problems/p1/statement.md".into(),
        format!("{md}\n新行。\n"),
        Some(saved.hash),
    );
    assert!(saved2.ok);
    assert_eq!(preview.state.revision(), rev_before + 1);

    // Metadata mutation also succeeds without blocking on `compiler`.
    assert!(
        preview
            .update_problem_meta(
                "p1".into(),
                ProblemMetaPatchJs {
                    title: Some("Smooth Updated".into()),
                    ..Default::default()
                },
            )
            .ok
    );
}

#[test]
fn markdown_spans_utf16_columns_and_fine_grained_kinds() {
    let text = concat!(
        "## 题目描述\n",
        "给定中文 😀 序列 $2 \\le n \\le 2 \\times 10^5$ 和 $a_1, a_2, \\ldots, a_n$。\n",
        "```cpp\n",
        "#include <cstdio>\n",
        "// 注释\n",
        "int x = 42;\n",
        "```\n",
    );
    let spans = Preview::markdown_spans(text.into());
    let lines: Vec<Vec<u16>> = text
        .split('\n')
        .map(|l| l.encode_utf16().collect())
        .collect();
    let slice_utf16 = |s: &crate::types::MarkdownSpanJs| -> String {
        assert_eq!(s.start_line, s.end_line, "expected single-line span: {s:?}");
        let row = &lines[s.start_line as usize];
        String::from_utf16(&row[s.start_column as usize..s.end_column as usize]).unwrap()
    };

    // Heading: `## ` is markup, `题目描述` is heading (no overlap).
    let heading = spans.iter().find(|s| s.kind == "heading").unwrap();
    assert_eq!(heading.level, 2);
    assert_eq!(slice_utf16(heading), "题目描述");
    assert_eq!(heading.start_column, 3);
    let heading_hash = spans
        .iter()
        .find(|s| s.kind == "markup" && s.start_line == 0)
        .unwrap();
    assert_eq!(slice_utf16(heading_hash), "## ");
    assert_eq!(heading_hash.start_column, 0);
    assert_eq!(heading_hash.end_column, 3);

    // Math internal spans after Chinese + astral emoji (UTF-16 surrogate pair = 2 units).
    let math_cmds: Vec<String> = spans
        .iter()
        .filter(|s| s.kind == "mathCommand")
        .map(slice_utf16)
        .collect();
    assert_eq!(math_cmds, ["\\le", "\\le", "\\times", "\\ldots"]);

    let math_ops: Vec<String> = spans
        .iter()
        .filter(|s| s.kind == "mathOperator")
        .map(slice_utf16)
        .collect();
    assert_eq!(math_ops, ["^", "_", "_", "_"]);

    // Code block fine-grained spans.
    let keywords: Vec<String> = spans
        .iter()
        .filter(|s| s.kind == "codeKeyword")
        .map(slice_utf16)
        .collect();
    assert_eq!(keywords, ["#include", "int"]);
    let comments: Vec<String> = spans
        .iter()
        .filter(|s| s.kind == "codeComment")
        .map(slice_utf16)
        .collect();
    assert_eq!(comments, ["// 注释"]);
    let numbers: Vec<String> = spans
        .iter()
        .filter(|s| s.kind == "codeNumber")
        .map(slice_utf16)
        .collect();
    assert_eq!(numbers, ["42"]);
}

#[test]
fn ui_fonts_loads_jetbrains_mono_and_prefers_ttf_over_otf() {
    let dir = TempDir::new("ui-fonts");
    let ttf_dir = dir.0.join("truetype");
    let otf_dir = dir.0.join("opentype");
    std::fs::create_dir_all(&ttf_dir).unwrap();
    std::fs::create_dir_all(&otf_dir).unwrap();
    std::fs::write(ttf_dir.join("JetBrainsMono-Regular.ttf"), b"TTF-REG").unwrap();
    std::fs::write(otf_dir.join("JetBrainsMono-Regular.otf"), b"OTF-REG").unwrap();
    std::fs::write(otf_dir.join("JetBrainsMono-Bold.otf"), b"OTF-BOLD").unwrap();

    let loaded = crate::load_ui_fonts_from(std::slice::from_ref(&dir.0));
    assert_eq!(loaded, vec![b"TTF-REG".to_vec(), b"OTF-BOLD".to_vec()]);

    // In `nix develop`, `XCPC_FONT_DIRS` supplies JetBrains Mono directly.
    if std::env::var_os("XCPC_FONT_DIRS").is_some() {
        let env_fonts = Preview::ui_fonts();
        assert!(
            env_fonts.len() >= 4,
            "expected at least 4 JetBrains Mono faces from XCPC_FONT_DIRS, got {}",
            env_fonts.len()
        );
    }
}

#[test]
fn parse_macos_apple_languages_extracts_first_locale() {
    let zh_plist = "(\n    \"zh-Hans-CN\",\n    \"en-US\"\n)\n";
    let first = crate::parse_macos_apple_languages(zh_plist).unwrap();
    assert_eq!(first, "zh-Hans-CN");
    assert_eq!(crate::normalize_system_locale(&first), "zh-CN");

    let en_plist = "(\n    en-US,\n    zh-Hans-CN\n)\n";
    let first_en = crate::parse_macos_apple_languages(en_plist).unwrap();
    assert_eq!(first_en, "en-US");
    assert_eq!(crate::normalize_system_locale(&first_en), "en");

    assert_eq!(crate::parse_macos_apple_languages("(\n)\n"), None);
}

#[test]
fn app_font_dirs_includes_macos_bundle_resources() {
    use std::path::PathBuf;
    let macos_bin = PathBuf::from("/Applications/XCPC Workstation.app/Contents/MacOS");
    let dirs = crate::app_font_dirs(&macos_bin);
    assert_eq!(
        dirs,
        vec![
            PathBuf::from("/Applications/XCPC Workstation.app/Contents/MacOS/fonts"),
            PathBuf::from("/Applications/XCPC Workstation.app/Contents/Resources/fonts"),
        ]
    );

    let linux_bin = PathBuf::from("/opt/xcpc");
    assert_eq!(
        crate::app_font_dirs(&linux_bin),
        vec![PathBuf::from("/opt/xcpc/fonts")]
    );
}

#[test]
fn image_import_enforces_security_boundaries_and_unique_names() {
    let (dir, preview) = init_temp_preview("image-import");
    assert!(preview.create_problem("p1".into(), "Graph".into()).ok);
    assert!(preview.create_contest("c1".into(), "Round 1".into()).ok);
    assert!(preview.compose_contest("c1".into(), vec!["p1".into()]).ok);

    // 1. Import from external file: cleans filename and avoids collisions.
    let src_dir = TempDir::new("image-src");
    let src_png = src_dir.0.join("My Diagram 01.PNG");
    std::fs::write(&src_png, b"\x89PNG\r\n\x1a\nfake1").unwrap();

    let rel1 = preview
        .state
        .import_image_file("problem", "p1", None, &src_png)
        .expect("first import should succeed");
    assert_eq!(rel1, "assets/My-Diagram-01.png");
    assert_eq!(
        std::fs::read(dir.0.join("problems/p1/assets/My-Diagram-01.png")).unwrap(),
        b"\x89PNG\r\n\x1a\nfake1"
    );

    // Second import with same filename creates -2 without overwriting the first.
    std::fs::write(&src_png, b"\x89PNG\r\n\x1a\nfake2").unwrap();
    let rel2 = preview
        .state
        .import_image_file("problem", "p1", None, &src_png)
        .expect("second import should auto-increment");
    assert_eq!(rel2, "assets/My-Diagram-01-2.png");
    assert_eq!(
        std::fs::read(dir.0.join("problems/p1/assets/My-Diagram-01.png")).unwrap(),
        b"\x89PNG\r\n\x1a\nfake1"
    );
    assert_eq!(
        std::fs::read(dir.0.join("problems/p1/assets/My-Diagram-01-2.png")).unwrap(),
        b"\x89PNG\r\n\x1a\nfake2"
    );

    // 2. Import clipboard bytes via contest target + label.
    let pasted = preview
        .import_image_bytes(
            "contest".into(),
            "c1".into(),
            Some("A".into()),
            "png".into(),
            b"\x89PNG\r\n\x1a\npaste".to_vec(),
        )
        .expect("contest image bytes import should succeed");
    assert!(pasted.starts_with("assets/paste-"));
    assert!(pasted.ends_with(".png"));
    assert!(dir.0.join("problems/p1").join(&pasted).is_file());

    // 3. Rejects unsupported extension, empty bytes, path traversal, and missing label.
    assert!(
        preview
            .import_image_bytes(
                "problem".into(),
                "p1".into(),
                None,
                "exe".into(),
                b"bad".to_vec()
            )
            .is_err()
    );
    assert!(
        preview
            .import_image_bytes(
                "problem".into(),
                "p1".into(),
                None,
                "png".into(),
                Vec::new()
            )
            .is_err()
    );
    assert!(
        preview
            .import_image_bytes(
                "problem".into(),
                "../escape".into(),
                None,
                "png".into(),
                b"x".to_vec()
            )
            .is_err()
    );
    assert!(
        preview
            .import_image_bytes(
                "contest".into(),
                "c1".into(),
                None,
                "png".into(),
                b"x".to_vec()
            )
            .is_err()
    );

    // 4. Rejects frozen contest.
    let stmt = "## 题目描述\n\n给定 $n$。\n\n## 输入格式\n\n$n$\n\n## 输出格式\n\n$n$\n";
    assert!(
        preview
            .save("problems/p1/statement.md".into(), stmt.into(), None)
            .ok
    );
    assert!(
        preview
            .save_samples(
                "p1".into(),
                vec![SamplePairJs {
                    name: String::new(),
                    input: "1\n".into(),
                    output: "1\n".into(),
                }]
            )
            .ok
    );
    let frozen = preview.state.freeze_contest("c1");
    assert!(frozen.ok, "freeze failed: {:?}", frozen.error);
    assert!(
        preview
            .import_image_bytes(
                "contest".into(),
                "c1".into(),
                Some("A".into()),
                "png".into(),
                b"x".to_vec()
            )
            .is_err(),
        "frozen contest must reject image import"
    );

    // 5. Rejects read-only workspace.
    let ro_preview = Preview::new(None);
    assert!(
        ro_preview
            .open_workspace(dir.0.display().to_string(), true)
            .error
            .is_none()
    );
    assert!(
        ro_preview
            .import_image_bytes(
                "problem".into(),
                "p1".into(),
                None,
                "png".into(),
                b"x".to_vec()
            )
            .is_err(),
        "read-only workspace must reject image import"
    );
}

#[test]
fn asset_library_list_rename_delete_and_guards() {
    let dir = TempDir::new("asset-lib");
    let preview = Preview::new(None);
    assert!(
        preview
            .init_workspace(dir.0.display().to_string(), None)
            .error
            .is_none()
    );
    assert!(preview.create_problem("p1".into(), "资产测试".into()).ok);
    assert!(
        preview
            .save(
                "problems/p1/statement.md".into(),
                "图：![](assets/fig1.png)\n\n## 输入格式\n\n无。\n\n## 输出格式\n\n无。\n".into(),
                None,
            )
            .ok
    );
    assert!(
        preview
            .save(
                "problems/p1/editorial.md".into(),
                "详见 ![](assets/fig1.png)。\n".into(),
                None,
            )
            .ok
    );
    let assets_dir = dir.0.join("problems/p1/assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("fig1.png"), b"PNG-ONE").unwrap();
    std::fs::write(assets_dir.join("unused.svg"), b"<svg/>").unwrap();

    // 1. list_problem_assets detects size, referenced flag, and exact reference locations.
    let list = preview.state.list_problem_assets("problem", "p1", None);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "fig1.png");
    assert_eq!(list[0].rel_path, "assets/fig1.png");
    assert_eq!(list[0].bytes, 7.0);
    assert!(list[0].referenced);
    assert_eq!(list[0].references.len(), 2);
    assert_eq!(list[1].name, "unused.svg");
    assert!(!list[1].referenced);
    assert!(list[1].references.is_empty());

    // 2. rename_problem_asset atomically renames and updates statement.md & editorial.md.
    let ren = preview.rename_problem_asset(
        "problem".into(),
        "p1".into(),
        None,
        "fig1.png".into(),
        "diagram.png".into(),
    );
    assert!(ren.ok, "rename failed: {:?}", ren.error);
    assert!(!assets_dir.join("fig1.png").exists());
    assert!(assets_dir.join("diagram.png").is_file());
    assert!(
        preview
            .read("problems/p1/statement.md".into())
            .text
            .contains("assets/diagram.png")
    );
    assert!(
        preview
            .read("problems/p1/editorial.md".into())
            .text
            .contains("assets/diagram.png")
    );

    // 2b. set_asset_width updates width attribute without duplicating it.
    let w1 = preview.set_asset_width(
        "problem".into(),
        "p1".into(),
        None,
        "diagram.png".into(),
        Some(60.5),
        Some("problems/p1/statement.md".into()),
    );
    assert!(w1.ok, "set_asset_width failed: {:?}", w1.error);
    assert!(
        preview
            .read("problems/p1/statement.md".into())
            .text
            .contains("assets/diagram.png){width=60.5%}")
    );
    let w2 = preview.set_asset_width(
        "problem".into(),
        "p1".into(),
        None,
        "diagram.png".into(),
        Some(75.0),
        Some("problems/p1/statement.md".into()),
    );
    assert!(w2.ok);
    let st_after = preview.read("problems/p1/statement.md".into()).text;
    assert!(st_after.contains("assets/diagram.png){width=75%}"));
    assert!(!st_after.contains("60.5"));

    // 3. Refuses overwrite, Windows illegal/reserved names, & path traversal.
    let dup = preview.rename_problem_asset(
        "problem".into(),
        "p1".into(),
        None,
        "diagram.png".into(),
        "unused.svg".into(),
    );
    assert!(!dup.ok);
    let win_reserved = preview.rename_problem_asset(
        "problem".into(),
        "p1".into(),
        None,
        "diagram.png".into(),
        "CON.png".into(),
    );
    assert!(!win_reserved.ok);
    let win_illegal = preview.rename_problem_asset(
        "problem".into(),
        "p1".into(),
        None,
        "diagram.png".into(),
        "bad:name.png".into(),
    );
    assert!(!win_illegal.ok);
    let escape = preview.delete_problem_asset(
        "problem".into(),
        "p1".into(),
        None,
        "../problem.toml".into(),
    );
    assert!(!escape.ok);

    // 4. clean_unused_assets removes unreferenced assets and keeps referenced ones.
    let cleaned = preview.clean_unused_assets("problem".into(), "p1".into(), None);
    assert!(
        cleaned.ok,
        "clean_unused_assets failed: {:?}",
        cleaned.error
    );
    assert_eq!(cleaned.removed, vec!["unused.svg"]);
    assert!(!assets_dir.join("unused.svg").exists());
    assert!(assets_dir.join("diagram.png").is_file());

    // 5. Read-only workspace rejects rename/delete/clean, but still allows list.
    let ro = Preview::new(None);
    assert!(
        ro.open_workspace(dir.0.display().to_string(), true)
            .error
            .is_none()
    );
    assert_eq!(ro.state.list_problem_assets("problem", "p1", None).len(), 1);
    let ro_del = ro.delete_problem_asset("problem".into(), "p1".into(), None, "diagram.png".into());
    assert!(!ro_del.ok);
    assert_eq!(ro_del.code.as_deref(), Some("read_only"));
}

#[test]
fn cold_start_snapshot_roundtrips_and_invalidates_on_content_and_asset_change() {
    let ws_dir = TempDir::new("snap-ws");
    let data_dir = TempDir::new("snap-data");

    let preview = Preview::new(Some(data_dir.0.display().to_string()));
    let info = preview.init_example_workspace(ws_dir.0.display().to_string(), None, None);
    assert!(
        info.error.is_none(),
        "init example failed: {:?}",
        info.error
    );
    assert_eq!(info.problems.len(), 12);
    assert_eq!(info.contests.len(), 2);

    let req = PreviewRequest {
        target: "problem".into(),
        id: "crc-check".into(),
        book: "statements".into(),
        path: String::new(),
        text: String::new(),
    };
    let latest = AtomicU64::new(1);
    let res = preview.state.run(
        &req,
        1.0,
        &[PreviewView::default()],
        CancelToken {
            generation: 1,
            latest: &latest,
        },
    );
    assert!(res.error.is_none(), "compile error: {:?}", res.error);

    let meta_json = format!(
        r#"{{"workspace":{:?},"target":"problem","id":"crc-check","book":"statements","zoom":1.25,"scrollY":42.5}}"#,
        info.root
    );
    // When compiler lock is held, save_cold_start_snapshot skips immediately without blocking.
    {
        let _guard = preview.state.render.compiler.lock().unwrap();
        assert!(
            !preview
                .state
                .save_cold_start_snapshot(&meta_json, &[0, 1], 2.0)
        );
    }
    assert!(
        preview
            .state
            .save_cold_start_snapshot(&meta_json, &[0, 1], 3.0)
    );

    // Snapshot stores PNG-compressed pages (no `.rgba`) and clamps render_scale to 2.0.
    let snap_dir = data_dir.0.join("snapshots");
    let page0_png = snap_dir.join("page-0.png");
    assert!(page0_png.is_file(), "expected page-0.png in snapshot dir");
    assert!(!snap_dir.join("page-0.rgba").exists());
    let (pw, _ph) = xcpc_storage::read_image_dimensions(&page0_png).unwrap();
    // A4 width is ~595pt; at 2.0x it is ~1191px (well below 3.0x = ~1786px).
    assert!(
        pw <= 1250,
        "expected render_scale clamped to 2.0, got width {pw}"
    );

    let loaded = preview
        .load_cold_start_snapshot()
        .expect("expected valid cold-start snapshot");
    assert_eq!(loaded.target, "problem");
    assert_eq!(loaded.id, "crc-check");
    assert_eq!(loaded.book, "statements");
    assert_eq!(loaded.zoom, 1.25);
    assert_eq!(loaded.scroll_y, 42.5);
    assert!(!loaded.pages.is_empty());
    assert!(!loaded.pages[0].layers.is_empty());

    // Mutate assets/ -> content hash changes -> snapshot is automatically ignored.
    let assets_dir = ws_dir.0.join("problems/crc-check/assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("new.png"), b"img-bytes").unwrap();
    assert!(
        preview.load_cold_start_snapshot().is_none(),
        "stale snapshot must be ignored after assets/ change"
    );

    // Re-save with the new asset, then mutate statement.md -> invalidated again.
    assert!(
        preview
            .state
            .save_cold_start_snapshot(&meta_json, &[0], 1.5)
    );
    assert!(preview.load_cold_start_snapshot().is_some());
    assert!(
        preview
            .save(
                "problems/crc-check/statement.md".into(),
                "修改后的内容。\n\n## 输入格式\n\n无。\n\n## 输出格式\n\n无。\n".into(),
                None,
            )
            .ok
    );
    assert!(
        preview.load_cold_start_snapshot().is_none(),
        "stale snapshot must be ignored after content change"
    );
}

#[test]
fn example_workspace_respects_language_template_and_target_directory() {
    let parent = TempDir::new("example-parent");
    let preview = Preview::new(None);
    let target = parent.0.join("demo");
    let info = preview.init_example_workspace(
        target.display().to_string(),
        Some("minimal".into()),
        Some("en".into()),
    );
    assert!(info.error.is_none(), "{:?}", info.error);
    assert_eq!(info.problems.len(), 12);
    assert_eq!(info.contests.len(), 2);
    assert!(target.join("contests/minimal-round/contest.toml").is_file());
    let config = std::fs::read_to_string(target.join("workspace.toml")).unwrap();
    assert!(config.contains("template = \"minimal\""));

    let occupied = parent.0.join("occupied");
    std::fs::create_dir(&occupied).unwrap();
    std::fs::write(occupied.join("keep.txt"), "existing").unwrap();
    for dir in [&occupied, &target] {
        let failed = preview.init_example_workspace(dir.display().to_string(), None, None);
        assert!(failed.error.is_some());
        assert_eq!(preview.workspace().root, info.root);
    }
    assert_eq!(std::fs::read_dir(&occupied).unwrap().count(), 1);
    assert_eq!(
        std::fs::read_to_string(occupied.join("keep.txt")).unwrap(),
        "existing"
    );
    assert!(!target.join("contests/oi-mock").exists());
}

#[test]
fn about_info_exposes_build_and_runtime_diagnostics() {
    let info = Preview::about_info();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert!(!info.commit.is_empty());
    assert!(!info.build_date.is_empty());
    assert_eq!(info.is_dev, cfg!(debug_assertions));
    assert_eq!(info.os, std::env::consts::OS);
    assert_eq!(info.arch, std::env::consts::ARCH);
    assert!(!info.font_source.is_empty());
}

#[test]
fn theme_overrides_load_global_only() {
    let data = TempDir::new("theme-global");
    std::fs::write(
        data.0.join("theme.toml"),
        "[colors.light]\nprimary = \"#112233\"\nbackground = \"#fafafa\"\n[editor]\nfont_family = \"JetBrains Mono\"\nfont_size = 15\n[radius]\nbase = 10\n",
    )
    .unwrap();

    let loaded = crate::theme_config::load_theme_overrides(Some(&data.0));
    let find_light = |k: &str| {
        loaded
            .light_colors
            .iter()
            .find(|c| c.key == k)
            .map(|c| c.value.as_str())
    };
    assert_eq!(find_light("primary"), Some("#112233"));
    assert_eq!(find_light("background"), Some("#fafafa"));
    assert_eq!(loaded.editor_font_family.as_deref(), Some("JetBrains Mono"));
    assert_eq!(loaded.editor_font_size, Some(15.0));
    assert_eq!(loaded.radius, Some(10.0));
    assert_eq!(loaded.preset, None);
    assert_eq!(
        loaded.active_path.as_deref(),
        Some(data.0.join("theme.toml").to_string_lossy().as_ref())
    );
}

#[test]
fn theme_preset_load_valid_normalized_and_ignores_unknown() {
    let data = TempDir::new("theme-preset-load");
    let path = data.0.join("theme.toml");

    // Valid preset with surrounding whitespace and mixed case is normalized to lowercase.
    std::fs::write(&path, "preset = \"  Sage-Green  \"\n").unwrap();
    let loaded = crate::theme_config::load_theme_overrides(Some(&data.0));
    assert_eq!(loaded.preset.as_deref(), Some("sage-green"));

    // All 9 allowed presets load cleanly.
    for &id in crate::ALLOWED_THEME_PRESETS {
        std::fs::write(&path, format!("preset = \"{id}\"\n")).unwrap();
        let loaded = crate::theme_config::load_theme_overrides(Some(&data.0));
        assert_eq!(loaded.preset.as_deref(), Some(id));
    }

    // Unknown preset is ignored (returns None) without breaking other overrides.
    std::fs::write(&path, "preset = \"neon-cyberpunk\"\n[radius]\nbase = 12\n").unwrap();
    let loaded = crate::theme_config::load_theme_overrides(Some(&data.0));
    assert_eq!(loaded.preset, None);
    assert_eq!(loaded.radius, Some(12.0));
}

#[test]
fn theme_preset_creates_starter_file_when_absent() {
    let data = TempDir::new("theme-preset-create");
    let path = data.0.join("theme.toml");
    assert!(!path.exists());

    let loaded = crate::set_theme_preset(Some(&data.0), "  Baby-Blue ").unwrap();
    assert_eq!(loaded.preset.as_deref(), Some("baby-blue"));
    assert_eq!(
        loaded.active_path.as_deref(),
        Some(path.to_string_lossy().as_ref())
    );

    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(raw.contains("preset = \"baby-blue\""));
    assert!(raw.contains("# [colors.light]"));
    assert!(raw.contains("# [editor]"));
    assert!(raw.contains("amber-glow"));
}

#[test]
fn theme_preset_preserves_comments_and_sections_and_is_idempotent() {
    let data = TempDir::new("theme-preset-preserve");
    let path = data.0.join("theme.toml");
    let original = "\
# 用户顶部注释 1
# 用户顶部注释 2

[colors.light]
# 保留浅色注释
primary = \"#123456\"

[colors.dark]
# 保留深色注释
background = \"#101012\"

[editor]
# 编辑器字体注释
font_family = \"JetBrains Mono\"
font_size = 15
line_height = 24

[radius]
# 圆角注释
base = 10
";
    std::fs::write(&path, original).unwrap();

    // First switch inserts `preset = "sage-meadow"` after top comments, before [colors.light].
    let first = crate::set_theme_preset(Some(&data.0), "sage-meadow").unwrap();
    assert_eq!(first.preset.as_deref(), Some("sage-meadow"));
    assert_eq!(first.radius, Some(10.0));
    assert_eq!(first.editor_font_size, Some(15.0));
    assert_eq!(first.editor_line_height, Some(24.0));
    assert_eq!(first.light_colors.len(), 1);
    assert_eq!(first.light_colors[0].value, "#123456");
    assert_eq!(first.dark_colors.len(), 1);
    assert_eq!(first.dark_colors[0].value, "#101012");

    let after_first = std::fs::read_to_string(&path).unwrap();
    for expected in [
        "# 用户顶部注释 1",
        "# 用户顶部注释 2",
        "preset = \"sage-meadow\"",
        "# 保留浅色注释",
        "primary = \"#123456\"",
        "# 保留深色注释",
        "background = \"#101012\"",
        "# 编辑器字体注释",
        "font_family = \"JetBrains Mono\"",
        "# 圆角注释",
        "base = 10",
    ] {
        assert!(
            after_first.contains(expected),
            "missing `{expected}` in:\n{after_first}"
        );
    }
    assert!(
        after_first.find("preset = \"sage-meadow\"").unwrap()
            < after_first.find("[colors.light]").unwrap()
    );

    // Repeated switches update in place, stay idempotent, and never duplicate lines.
    let second = crate::set_theme_preset(Some(&data.0), "rose-blush").unwrap();
    assert_eq!(second.preset.as_deref(), Some("rose-blush"));
    let after_second = std::fs::read_to_string(&path).unwrap();

    let third = crate::set_theme_preset(Some(&data.0), "rose-blush").unwrap();
    assert_eq!(third.preset.as_deref(), Some("rose-blush"));
    let after_third = std::fs::read_to_string(&path).unwrap();
    assert_eq!(after_second, after_third);
    assert_eq!(after_third.matches("preset = ").count(), 1);

    let fourth = crate::set_theme_preset(Some(&data.0), "indigo-dusk").unwrap();
    assert_eq!(fourth.preset.as_deref(), Some("indigo-dusk"));
    let after_fourth = std::fs::read_to_string(&path).unwrap();
    assert_eq!(after_fourth.matches("preset = ").count(), 1);
    assert!(after_fourth.contains("# 用户顶部注释 1"));
    assert!(after_fourth.contains("# 保留深色注释"));
    assert!(after_fourth.contains("# 圆角注释"));

    // Invalid preset returns Err and does not modify the file.
    let err = crate::set_theme_preset(Some(&data.0), "not-a-preset").unwrap_err();
    assert!(err.contains("not-a-preset"), "unexpected err: {err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), after_fourth);

    // AppController convenience method delegates cleanly.
    let app = crate::AppController::new(Some(data.0.display().to_string()));
    let via_app = app.set_theme_preset("amber-glow").unwrap();
    assert_eq!(via_app.preset.as_deref(), Some("amber-glow"));
}

#[test]
fn template_presets_contest_local_and_image_bridge() {
    let (dir, preview) = init_temp_preview("tpl-bridge");

    // list_templates_json returns materialized templates and all bundled presets.
    let raw = preview.list_templates_json();
    let catalog: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let presets = catalog["presets"].as_array().unwrap();
    assert!(presets.iter().any(|p| p["id"] == "olymp-classic"));
    assert!(presets.iter().any(|p| p["id"] == "cnoi-classic"));
    assert!(presets.iter().any(|p| p["id"] == "minimal"));
    let templates = catalog["templates"].as_array().unwrap();
    assert!(
        templates
            .iter()
            .any(|t| t["id"] == "olymp-classic" && t["path"].is_string())
    );

    // Installing a preset materializes templates/<target>.typ.
    let res = preview.install_preset_template("minimal".into(), Some("clean".into()));
    assert!(res.ok, "install_preset_template failed: {:?}", res.error);
    assert!(dir.0.join("templates/clean.typ").is_file());

    // Create contest, detach local template, inspect contest_detail, then remove it.
    assert!(preview.create_contest("round1".into(), "Round 1".into()).ok);
    let before = preview.contest_detail("round1".into());
    assert!(!before.has_contest_template);
    assert!(before.contest_template_json.is_none());

    let detached = preview.detach_contest_template("round1".into());
    assert!(detached.ok, "detach failed: {:?}", detached.error);
    assert!(dir.0.join("contests/round1/template.typ").is_file());

    let after = preview.contest_detail("round1".into());
    assert!(after.has_contest_template);
    let local_json = after.contest_template_json.as_deref().unwrap();
    let local_info: serde_json::Value = serde_json::from_str(local_json).unwrap();
    assert!(local_info["schema"]["fields"].is_array());

    // Importing a template image copies into contests/round1/assets/.
    let src_img = dir.0.join("sample-logo.svg");
    std::fs::write(&src_img, "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
    let rel = preview
        .state
        .import_template_image(Some("round1"), &src_img)
        .unwrap();
    assert!(rel.starts_with("contests/round1/assets/"));
    assert!(dir.0.join(&rel).is_file());

    let removed = preview.remove_contest_template("round1".into());
    assert!(removed.ok, "remove failed: {:?}", removed.error);
    assert!(!dir.0.join("contests/round1/template.typ").exists());
    assert!(!preview.contest_detail("round1".into()).has_contest_template);
}

#[test]
fn duplicate_problem_and_contest_archive_bridge() {
    let (_dir, preview) = init_temp_preview("spec3-bridge");
    assert!(
        preview
            .create_problem("two-sum".into(), "两数之和".into())
            .ok
    );

    // Duplicate problem with custom title.
    let dup = preview.duplicate_problem(
        "two-sum".into(),
        "two-sum-copy".into(),
        Some("两数之和（副本）".into()),
    );
    assert!(dup.ok, "duplicate_problem failed: {:?}", dup.error);
    let ws = preview.workspace();
    assert!(
        ws.problems
            .iter()
            .any(|p| p.id == "two-sum-copy" && p.title == "两数之和（副本）")
    );

    // Conflict on duplicate target ID.
    let conflict = preview.duplicate_problem("two-sum".into(), "two-sum-copy".into(), None);
    assert!(!conflict.ok);
    assert_eq!(conflict.code.as_deref(), Some("conflict"));

    // Create two contests and archive one.
    assert!(
        preview
            .create_contest("alpha".into(), "Alpha Contest".into())
            .ok
    );
    assert!(
        preview
            .create_contest("beta".into(), "Beta Contest".into())
            .ok
    );
    assert!(!preview.contest_detail("alpha".into()).archived);

    let arch = preview.set_contest_archived("alpha".into(), true);
    assert!(arch.ok, "archive failed: {:?}", arch.error);
    assert!(preview.contest_detail("alpha".into()).archived);
    assert!(
        preview
            .workspace()
            .contests
            .iter()
            .find(|c| c.id == "alpha")
            .unwrap()
            .archived
    );

    // Writes to an archived contest return `contest_archived`.
    let blocked = preview.compose_contest("alpha".into(), vec!["two-sum".into()]);
    assert!(!blocked.ok);
    assert_eq!(blocked.code.as_deref(), Some("contest_archived"));

    // Fuzzy jump still finds archived contest, flags it, and ranks active contests higher.
    let hits = preview.fuzzy_jump("contest".into(), None);
    let alpha_pos = hits
        .iter()
        .position(|h| h.kind == "contest" && h.id == "alpha")
        .unwrap();
    let beta_pos = hits
        .iter()
        .position(|h| h.kind == "contest" && h.id == "beta")
        .unwrap();
    assert!(hits[alpha_pos].archived);
    assert!(!hits[beta_pos].archived);
    assert!(beta_pos < alpha_pos);

    // Unarchive restores writability.
    let unarch = preview.set_contest_archived("alpha".into(), false);
    assert!(unarch.ok);
    assert!(!preview.contest_detail("alpha".into()).archived);
    assert!(
        preview
            .compose_contest("alpha".into(), vec!["two-sum".into()])
            .ok
    );
}

#[test]
fn normalize_system_locale_maps_zh_and_fallbacks_to_en() {
    use crate::normalize_system_locale;

    assert_eq!(normalize_system_locale("zh_CN.UTF-8"), "zh-CN");
    assert_eq!(normalize_system_locale("zh-TW"), "zh-CN");
    assert_eq!(normalize_system_locale("ZH_HK.UTF-8@euro"), "zh-CN");
    assert_eq!(normalize_system_locale("zh_Hans"), "zh-CN");
    assert_eq!(normalize_system_locale(":zh_CN:en_US"), "zh-CN");
    assert_eq!(normalize_system_locale("en_US.UTF-8"), "en");
    assert_eq!(normalize_system_locale("en_GB:zh_CN"), "en");
    assert_eq!(normalize_system_locale("C"), "en");
    assert_eq!(normalize_system_locale("POSIX"), "en");
    assert_eq!(normalize_system_locale("ja_JP.UTF-8"), "en");
    assert_eq!(normalize_system_locale(""), "en");
    assert_eq!(normalize_system_locale("   "), "en");
}

#[test]
fn app_prefs_language_persists_and_validates() {
    let data = TempDir::new("prefs-lang");
    let mut stored = crate::prefs::StoredPrefs::load(Some(&data.0));
    assert_eq!(stored.app.language, None);

    // Valid values persist across save/load.
    for lang in ["en", "zh-CN", "system"] {
        let mut next = stored.app.clone();
        next.language = Some(lang.to_owned());
        stored.apply_app_prefs(next);
        stored.persist(Some(&data.0));

        let reloaded = crate::prefs::StoredPrefs::load(Some(&data.0));
        assert_eq!(reloaded.app.language.as_deref(), Some(lang));
    }

    // Invalid language values are sanitized to None.
    let mut bad = stored.app.clone();
    bad.language = Some("fr-FR".to_owned());
    stored.apply_app_prefs(bad);
    assert_eq!(stored.app.language, None);
}

#[test]
fn preset_schemas_emit_bilingual_localized_text() {
    let (_dir, preview) = init_temp_preview("bilingual-schema");
    let raw = preview.list_templates_json();
    let catalog: serde_json::Value = serde_json::from_str(&raw).unwrap();

    let presets = catalog["presets"].as_array().unwrap();
    for preset in presets {
        assert!(
            preset["name"]["zh"].is_string(),
            "missing zh on preset {preset}"
        );
        assert!(
            preset["name"]["en"].is_string(),
            "missing en on preset {preset}"
        );
        assert!(
            preset["description"]["zh"].is_string(),
            "missing zh desc on preset {preset}"
        );
        assert!(
            preset["description"]["en"].is_string(),
            "missing en desc on preset {preset}"
        );
    }

    let olymp = catalog["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "olymp-classic")
        .unwrap();
    assert_eq!(olymp["schema"]["name"]["zh"], "XCPC 经典");
    assert_eq!(olymp["schema"]["name"]["en"], "XCPC Classic");
    let fields = olymp["schema"]["fields"].as_array().unwrap();
    assert!(
        fields
            .iter()
            .all(|f| f["label"]["zh"].is_string() && f["label"]["en"].is_string())
    );
}

#[test]
fn toolchain_override_persists_in_prefs_and_refreshes_status() {
    let data = TempDir::new("toolchain-prefs");
    let ws_dir = TempDir::new("toolchain-ws");
    xcpc_storage::init_workspace(&ws_dir.0).unwrap();

    let state =
        crate::state::State::new_with_sources(Some(data.0.clone()), Some(&ws_dir.0), &ws_dir.0);
    let initial = state.toolchain_status();
    assert!(initial.override_path.is_none());

    // Fix A-5: invalid compiler path is rejected and never persisted to prefs.json.
    let rejected = state.set_cxx_override(Some("  /nonexistent/custom-g++  ".into()));
    assert!(rejected.error.is_some());
    assert!(rejected.override_path.is_none());
    assert!(state.load_prefs().cxx_override.is_none());

    // Valid compiler path (if present on host) persists across reload and clears cleanly.
    if let Some(valid) = initial.compilers.first() {
        let updated = state.set_cxx_override(Some(format!("  {}  ", valid.path)));
        assert!(updated.error.is_none());
        assert_eq!(updated.override_path.as_deref(), Some(valid.path.as_str()));
        assert_eq!(
            updated.active.as_ref().map(|c| c.path.as_str()),
            Some(valid.path.as_str())
        );

        let reloaded =
            crate::state::State::new_with_sources(Some(data.0.clone()), Some(&ws_dir.0), &ws_dir.0);
        assert_eq!(
            reloaded.load_prefs().cxx_override.as_deref(),
            Some(valid.path.as_str())
        );
        assert_eq!(
            reloaded.toolchain_status().override_path.as_deref(),
            Some(valid.path.as_str())
        );

        let cleared = reloaded.set_cxx_override(Some("   ".into()));
        assert!(cleared.error.is_none());
        assert!(cleared.override_path.is_none());
        assert!(reloaded.load_prefs().cxx_override.is_none());
    }
}

#[test]
fn save_prefs_preserves_dedicated_setter_fields() {
    let data = TempDir::new("prefs-preserve-dedicated");
    let ws_dir = TempDir::new("prefs-preserve-ws");
    xcpc_storage::init_workspace(&ws_dir.0).unwrap();

    let state =
        crate::state::State::new_with_sources(Some(data.0.clone()), Some(&ws_dir.0), &ws_dir.0);

    // Capture a stale snapshot like the desktop frontend does at cold start.
    let mut stale_snapshot = state.load_prefs();
    assert!(stale_snapshot.cxx_override.is_none());
    assert!(stale_snapshot.library_checker_mirror_url.is_none());
    assert!(stale_snapshot.library_checker_local_repo_path.is_none());

    // Mutate dedicated-setter fields on the Rust side.
    let lc_res = state.set_library_checker_config(
        Some("https://mirror.example/".into()),
        Some("/tmp/library-checker-problems".into()),
    );
    assert!(lc_res.ok);

    let detected_compiler = state.toolchain_status().compilers.into_iter().next();
    if let Some(ref valid) = detected_compiler {
        let updated = state.set_cxx_override(Some(valid.path.clone()));
        assert!(updated.error.is_none());
        assert_eq!(updated.override_path.as_deref(), Some(valid.path.as_str()));
    }

    // Frontend navigates away and flushes a stale `savePrefs` snapshot with `cxxOverride: None`.
    stale_snapshot.last_space = "problems".into();
    stale_snapshot.split_ratio = 0.6;
    stale_snapshot.cxx_override = None;
    stale_snapshot.library_checker_mirror_url = None;
    stale_snapshot.library_checker_local_repo_path = None;
    stale_snapshot.recent_workspaces.clear();
    state.save_prefs(stale_snapshot);

    // Reload from disk and verify UI prefs updated while dedicated fields survived intact.
    let reloaded =
        crate::state::State::new_with_sources(Some(data.0.clone()), Some(&ws_dir.0), &ws_dir.0);
    let loaded = reloaded.load_prefs();
    assert!((loaded.split_ratio - 0.6).abs() < 1e-9);
    assert_eq!(loaded.last_space, "problems");
    assert_eq!(
        loaded.library_checker_mirror_url.as_deref(),
        Some("https://mirror.example/")
    );
    assert_eq!(
        loaded.library_checker_local_repo_path.as_deref(),
        Some("/tmp/library-checker-problems")
    );
    assert!(!loaded.recent_workspaces.is_empty());
    if let Some(ref valid) = detected_compiler {
        assert_eq!(loaded.cxx_override.as_deref(), Some(valid.path.as_str()));
    }
}

#[test]
fn package_inspect_init_and_sandboxed_file_resolution() {
    let ws_dir = TempDir::new("pkg-ops");
    xcpc_storage::init_workspace(&ws_dir.0).unwrap();
    let state = crate::state::State::new_with_sources(None, Some(&ws_dir.0), &ws_dir.0);

    assert!(state.create_problem("sum", "A + B").ok);

    // Before init: not a package.
    let before = state.inspect_package("sum");
    assert!(before.ok);
    assert!(!before.has_package);
    assert_eq!(before.freshness_status, "not_a_package");

    // Init package scaffolds files and refreshes inspection.
    let init = state.init_package("sum");
    assert!(init.ok, "init_package failed: {:?}", init.error);
    assert!(init.created_files.iter().any(|f| f == "validator.cpp"));
    assert!(init.created_files.iter().any(|f| f == "solutions/std.cpp"));
    assert!(init.inspection_json.is_some());

    let after = state.inspect_package("sum");
    assert!(after.ok);
    assert!(after.has_package);
    assert_eq!(after.freshness_status, "unverified");

    // Valid files and directories inside problem directory resolve (including `problem.toml` and `solutions`).
    let resolved = state.resolve_package_file("sum", "solutions/std.cpp");
    assert!(resolved.is_ok(), "expected valid path, got {resolved:?}");
    let resolved_toml = state.resolve_package_file("sum", "problem.toml");
    assert!(
        resolved_toml.is_ok(),
        "expected problem.toml to resolve, got {resolved_toml:?}"
    );
    let resolved_dir = state.resolve_package_file("sum", "solutions");
    assert!(
        resolved_dir.is_ok() && resolved_dir.unwrap().is_dir(),
        "expected solutions directory to resolve"
    );

    // Safe test-case inspection works for expanded tests.
    let preview = state.inspect_test_case("sum", "1", Some(10), Some(10));
    assert!(preview.ok, "inspect_test_case failed: {:?}", preview.error);
    assert_eq!(preview.index, 1);

    // Path traversal outside problem directory is rejected.
    let escape = state.resolve_package_file("sum", "../../workspace.toml");
    assert!(escape.is_err());
    assert_eq!(escape.unwrap_err().code.as_deref(), Some("path_escape"));

    // Structured mutations: checker, solution config, create source, hand/gen test, remove, normalize.
    assert!(state.set_package_checker("sum", "ncmp").ok);
    let created_sol = state.create_package_source("sum", "solution", "wrong_wa");
    assert!(
        created_sol.ok,
        "create solution failed: {:?}",
        created_sol.error
    );
    assert_eq!(created_sol.rel_path, "solutions/wrong_wa.cpp");
    assert!(
        state
            .set_solution_config(
                "sum",
                "wrong_wa",
                Some(false),
                Some(vec!["WA".into()]),
                None
            )
            .ok
    );

    let hand = state.add_hand_test("sum", Some("edge"), Some("hand"), "1 2\r\n");
    assert!(hand.ok, "add_hand_test failed: {:?}", hand.error);
    let hand_rel = hand.file_rel.clone().unwrap();

    // Quick-editor read & conflict-checked save round-trip + dirty input normalization + undo.
    let read_back = state.read_package_file("sum", &hand_rel);
    assert!(read_back.ok && !read_back.too_large && !read_back.content_hash.is_empty());
    let saved = state.save_package_file("sum", &hand_rel, "3 4\r\n", Some(&read_back.content_hash));
    assert!(saved.ok && !saved.conflict && saved.content_hash.is_some());

    // Fix A-3: stale hash returns conflict=true without overwriting.
    let conflict =
        state.save_package_file("sum", &hand_rel, "9 9\n", Some(&read_back.content_hash));
    assert!(!conflict.ok && conflict.conflict);
    assert_eq!(state.read_package_file("sum", &hand_rel).content, "3 4\r\n");

    let norm = state.normalize_dirty_inputs("sum");
    assert!(norm.ok && !norm.fixed.is_empty());
    let after_norm = state.read_package_file("sum", &hand_rel);
    assert_eq!(after_norm.content, "3 4\n");

    // P0-3: Undo restores original CRLF bytes.
    assert!(state.undo_normalize_dirty_inputs("sum").ok);
    assert_eq!(state.read_package_file("sum", &hand_rel).content, "3 4\r\n");

    // Fix A-5: Invalid compiler override is rejected and NOT persisted.
    let bad_cc = state.set_cxx_override(Some("/nonexistent/definitely-not-a-compiler".into()));
    assert!(bad_cc.error.is_some());
    assert!(bad_cc.override_path.is_none());

    // P1-14: Library search reports static package_status for package problems.
    let probs = state.search_problems(ProblemSearchQuery::default());
    let sum_row = probs.iter().find(|p| p.id == "sum").unwrap();
    assert_eq!(sum_row.package_status.as_deref(), Some("unverified"));

    // 256 KiB cap rejects loading oversized files into JS.
    let big_path = ws_dir.0.join("problems/sum/tests/big.in");
    std::fs::write(&big_path, vec![b'a'; 300 * 1024]).unwrap();
    let too_big = state.read_package_file("sum", "tests/big.in");
    assert!(too_big.ok && too_big.too_large && too_big.content.is_empty());

    // Sandbox rejects path traversal on save.
    let save_escape = state.save_package_file("sum", "../../evil.txt", "nope", None);
    assert!(!save_escape.ok);
    assert_eq!(save_escape.code.as_deref(), Some("path_escape"));

    // Generator batch, update, rule removal, and delete APIs (solution, generator, self-test, sample).
    let gen_added =
        state.add_generator_test("sum", "gen_random", "-n 100 {i}", 2, Some("max"), None);
    assert!(
        gen_added.ok,
        "add_generator_test failed: {:?}",
        gen_added.error
    );
    assert!(
        state
            .update_generator_test(
                "sum",
                gen_added.rule_index,
                "gen_random",
                "-n 200 {i}",
                3,
                Some("large"),
                None,
            )
            .ok
    );
    assert!(state.remove_test_rule("sum", gen_added.rule_index).ok);

    // Delete solution removes file & config cleanly.
    assert!(state.delete_solution("sum", "wrong_wa").ok);
    assert!(
        !ws_dir
            .0
            .join("problems/sum/solutions/wrong_wa.cpp")
            .exists()
    );

    // Delete self-test removes file cleanly and rejects path escape.
    let self_created = state.create_package_source("sum", "validator_self_test_valid", "99-temp");
    assert!(self_created.ok);
    assert!(state.delete_self_test("sum", &self_created.rel_path).ok);
    assert!(!state.delete_self_test("sum", "../problem.toml").ok);

    // Checker self-test creates in/out/ans and cleans up cleanly.
    let chk_ok = state.create_package_source("sum", "checker_self_test_ok", "ok-99");
    assert!(chk_ok.ok);
    assert_eq!(chk_ok.rel_path, "tests/checker/ok-99/out");
    let chk_wa = state.create_package_source("sum", "checker_self_test_wa", "99");
    assert!(chk_wa.ok);
    assert_eq!(chk_wa.rel_path, "tests/checker/wa-99/out");
    for case in ["ok-99", "wa-99"] {
        for fname in ["in", "out", "ans"] {
            assert!(
                state
                    .delete_self_test("sum", &format!("tests/checker/{case}/{fname}"))
                    .ok
            );
        }
    }

    // Delete generator with referencing test rules removes both.
    let gen_ref = state.add_generator_test("sum", "gen_random", "-n 10 {i}", 2, Some("tmp"), None);
    assert!(gen_ref.ok);
    assert!(state.delete_generator("sum", "gen_random.cpp", true).ok);
    assert!(
        !ws_dir
            .0
            .join("problems/sum/generators/gen_random.cpp")
            .exists()
    );

    // Delete sample renumbers remaining samples contiguously.
    assert!(
        state
            .save_samples(
                "sum",
                vec![
                    SamplePairJs {
                        name: "01".into(),
                        input: "1 2\n".into(),
                        output: "3\n".into(),
                    },
                    SamplePairJs {
                        name: "02".into(),
                        input: "4 5\n".into(),
                        output: "9\n".into(),
                    },
                ],
            )
            .ok
    );
    assert!(state.delete_sample("sum", 1).ok);
    let detail_after_del = state.problem_detail("sum");
    assert_eq!(detail_after_del.samples.len(), 1);
    assert_eq!(detail_after_del.samples[0].name, "01");
    assert_eq!(detail_after_del.samples[0].input, "4 5\n");
}

// ---- Phase 3B+: Library groups, batch mutations & async batch task streaming -----------

#[test]
fn prefs_round_trip_library_sidebar_and_group_by() {
    let data = TempDir::new("prefs-library-ui");
    let preview = Preview::new(Some(data.0.display().to_string()));

    // Defaults: every sidebar open, no dynamic grouping override.
    let initial = preview.load_prefs();
    assert!(initial.collapsed_sidebars.is_empty());
    assert_eq!(initial.library_group_by, None);

    // Save valid preferences and verify JSON keys & reload round-trip.
    for valid in [
        "none",
        "group",
        "difficulty",
        "platform",
        "contest",
        "package_status",
    ] {
        let mut p = preview.load_prefs();
        p.collapsed_sidebars = vec!["library".to_owned(), "contests".to_owned()];
        p.library_group_by = Some(valid.to_owned());
        preview.save_prefs(p);

        let reloaded = Preview::new(Some(data.0.display().to_string())).load_prefs();
        assert_eq!(reloaded.collapsed_sidebars, vec!["contests", "library"]);
        assert_eq!(reloaded.library_group_by.as_deref(), Some(valid));
    }

    let raw_json = std::fs::read_to_string(data.0.join("prefs.json")).unwrap();
    let parsed: JsonValue = raw_json.parse().expect("valid prefs.json");
    assert_eq!(
        parsed["collapsedSidebars"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(parsed["libraryGroupBy"], "package_status");

    // Invalid libraryGroupBy values are rejected/cleared to None.
    let mut bad = preview.load_prefs();
    bad.collapsed_sidebars.clear();
    bad.library_group_by = Some("not_a_valid_mode".to_owned());
    preview.save_prefs(bad);
    let after_bad = Preview::new(Some(data.0.display().to_string())).load_prefs();
    assert!(after_bad.collapsed_sidebars.is_empty());
    assert_eq!(after_bad.library_group_by, None);
}

#[test]
fn prefs_round_trip_wiki_recent_dedups_and_caps() {
    let data = TempDir::new("prefs-wiki-recent");
    let preview = Preview::new(Some(data.0.display().to_string()));
    assert!(preview.load_prefs().wiki_recent.is_empty());

    let mut p = preview.load_prefs();
    p.wiki_recent = (0..12).map(|i| format!("wd_{i}")).collect();
    p.wiki_recent.insert(1, "wd_0".to_owned());
    preview.save_prefs(p);

    let reloaded = Preview::new(Some(data.0.display().to_string())).load_prefs();
    assert_eq!(reloaded.wiki_recent.len(), 8);
    assert_eq!(reloaded.wiki_recent[0], "wd_0");
    assert_eq!(reloaded.wiki_recent[1], "wd_1");
}

#[test]
fn group_crud_facets_search_and_detail() {
    let (_dir, preview) = init_temp_preview("group-crud");
    assert!(preview.create_problem("p1".into(), "Alpha".into()).ok);
    assert!(preview.create_problem("p2".into(), "Beta".into()).ok);
    assert!(preview.create_problem("p3".into(), "Gamma".into()).ok);

    // Create groups & enforce validation / uniqueness.
    assert!(preview.create_group("省赛候选".into()).ok);
    assert!(preview.create_group("校赛备选".into()).ok);
    let dup = preview.create_group("省赛候选".into());
    assert!(!dup.ok);
    assert_eq!(dup.code.as_deref(), Some("group_already_exists"));
    let invalid = preview.create_group("   ".into());
    assert!(!invalid.ok);
    assert_eq!(invalid.code.as_deref(), Some("invalid_group_name"));

    let facets = preview.workspace_facets();
    assert_eq!(facets.total_count, 3);
    assert_eq!(facets.ungrouped_count, 3);
    assert_eq!(facets.groups.len(), 2);
    assert_eq!(facets.groups[0].name, "省赛候选");
    assert_eq!(facets.groups[0].count, 0);
    assert!(facets.groups[0].declared);
    assert_eq!(facets.groups[1].name, "校赛备选");

    // Batch assign group and verify facets, search, and detail immediately reflect it.
    let assign = preview.batch_set_group(vec!["p1".into(), "p2".into()], Some("省赛候选".into()));
    assert!(assign.ok);
    assert_eq!(assign.succeeded, 2);
    assert_eq!(assign.skipped, 0);

    // Re-assigning the same group skips unchanged problems.
    let assign_again = preview.batch_set_group(vec!["p1".into()], Some("省赛候选".into()));
    assert!(assign_again.ok);
    assert_eq!(assign_again.succeeded, 0);
    assert_eq!(assign_again.skipped, 1);

    let detail = preview.problem_detail("p1".into());
    assert_eq!(detail.group.as_deref(), Some("省赛候选"));

    let in_group = preview.search_problems(ProblemSearchQuery {
        group: Some("省赛候选".into()),
        ..Default::default()
    });
    assert_eq!(in_group.len(), 2);
    assert!(
        in_group
            .iter()
            .all(|p| p.group.as_deref() == Some("省赛候选"))
    );

    let ungrouped = preview.search_problems(ProblemSearchQuery {
        ungrouped_only: true,
        ..Default::default()
    });
    assert_eq!(ungrouped.len(), 1);
    assert_eq!(ungrouped[0].id, "p3");
    assert_eq!(ungrouped[0].group, None);

    // Reorder groups.
    assert!(
        preview
            .reorder_groups(vec!["校赛备选".into(), "省赛候选".into()])
            .ok
    );
    let facets_reordered = preview.workspace_facets();
    assert_eq!(facets_reordered.groups[0].name, "校赛备选");
    assert_eq!(facets_reordered.groups[1].name, "省赛候选");
    assert_eq!(facets_reordered.groups[1].count, 2);
    assert_eq!(facets_reordered.ungrouped_count, 1);

    // Rename group updates workspace.toml + member problems + index.
    assert!(preview.rename_group("省赛候选".into(), "区域赛".into()).ok);
    let detail_renamed = preview.problem_detail("p1".into());
    assert_eq!(detail_renamed.group.as_deref(), Some("区域赛"));
    let facets_renamed = preview.workspace_facets();
    assert_eq!(facets_renamed.groups[1].name, "区域赛");
    assert_eq!(facets_renamed.groups[1].count, 2);

    // Delete group removes the group and returns members to ungrouped without deleting problems.
    assert!(preview.delete_group("区域赛".into()).ok);
    let facets_deleted = preview.workspace_facets();
    assert_eq!(facets_deleted.total_count, 3);
    assert_eq!(facets_deleted.ungrouped_count, 3);
    assert_eq!(facets_deleted.groups.len(), 1);
    assert_eq!(preview.problem_detail("p1".into()).group, None);
}

#[test]
fn batch_mutations_and_delete_with_contest_guards() {
    let (_dir, preview) = init_temp_preview("batch-ops");
    assert!(preview.create_problem("p1".into(), "One".into()).ok);
    assert!(preview.create_problem("p2".into(), "Two".into()).ok);
    assert!(preview.create_problem("p3".into(), "Three".into()).ok);
    assert!(preview.create_contest("c1".into(), "Contest 1".into()).ok);

    // Batch tags + rating.
    let tag_res = preview.batch_edit_tags(
        vec!["p1".into(), "p2".into()],
        vec!["dp".into(), "math".into()],
        vec![],
    );
    assert!(tag_res.ok);
    assert_eq!(tag_res.succeeded, 2);

    let rating_res = preview.batch_set_difficulty(vec!["p1".into(), "p2".into()], Some(4));
    assert!(rating_res.ok);
    assert_eq!(rating_res.succeeded, 2);
    assert!(!preview.batch_set_difficulty(vec!["p1".into()], Some(6)).ok);

    // Batch add to contest populates contest_ids on ProblemSummaryJs with zero N+1.
    let add_res = preview.batch_add_to_contest("c1".into(), vec!["p1".into(), "p2".into()]);
    assert!(add_res.ok);
    assert_eq!(add_res.succeeded, 2);

    let add_dup = preview.batch_add_to_contest("c1".into(), vec!["p1".into()]);
    assert!(add_dup.ok);
    assert_eq!(add_dup.skipped, 1);
    assert_eq!(add_dup.items[0].code.as_deref(), Some("already_in_contest"));

    let hits = preview.search_problems(ProblemSearchQuery::default());
    let p1 = hits.iter().find(|p| p.id == "p1").unwrap();
    let p3 = hits.iter().find(|p| p.id == "p3").unwrap();
    assert_eq!(p1.contest_ids, vec!["c1".to_owned()]);
    assert_eq!(p1.difficulty, Some(4));
    assert!(p1.tags.contains(&"dp".to_owned()));
    assert!(p3.contest_ids.is_empty());

    // Batch delete skips problems referenced by unfrozen contest and deletes unreferenced ones.
    let del_res = preview.batch_delete_problems(vec!["p1".into(), "p3".into()]);
    assert!(del_res.ok);
    assert_eq!(del_res.deleted, 1);
    assert_eq!(del_res.skipped, 1);
    assert_eq!(del_res.failed, 0);

    let p1_del = del_res.items.iter().find(|i| i.id == "p1").unwrap();
    assert_eq!(p1_del.status, "skipped");
    assert_eq!(p1_del.code.as_deref(), Some("problem_referenced"));
    assert_eq!(p1_del.referencing_contests, vec!["c1".to_owned()]);

    let p3_del = del_res.items.iter().find(|i| i.id == "p3").unwrap();
    assert_eq!(p3_del.status, "ok");

    // Index is immediately fresh after batch delete.
    let after_del = preview.search_problems(ProblemSearchQuery::default());
    assert_eq!(after_del.len(), 2);
    assert!(after_del.iter().all(|p| p.id != "p3"));
}

#[test]
fn batch_task_streaming_completion_and_cancellation() {
    let (dir, preview) = init_temp_preview("batch-stream");
    assert!(preview.create_problem("p1".into(), "First".into()).ok);
    assert!(preview.create_problem("p2".into(), "Second".into()).ok);

    // 1. Batch OJ export on pure-publishing problems skips them cleanly and emits all_finished.
    let started = preview.start_batch_export(BatchExportRequestJs {
        format: "domjudge".into(),
        problem_ids: vec!["p1".into(), "p2".into()],
        ..Default::default()
    });
    assert!(started.ok, "start_batch_export failed: {:?}", started.error);
    assert!(started.task_id > 0);

    let (rx_opt, _) = preview.state.batch_event_receiver(started.task_id);
    let rx = rx_opt.expect("event receiver should exist for active task");
    let mut kinds = Vec::new();
    let mut final_snap = None;
    loop {
        match rx.lock().unwrap().recv_timeout(Duration::from_secs(10)) {
            Ok(ev) => {
                kinds.push(ev.kind.clone());
                if ev.kind == "all_finished" {
                    final_snap = Some(ev.snapshot);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!("timed out waiting for batch export stream to close; kinds={kinds:?}");
            }
        }
    }
    assert!(kinds.contains(&"problem_started".to_owned()));
    assert!(kinds.contains(&"problem_finished".to_owned()));
    assert_eq!(kinds.last().map(String::as_str), Some("all_finished"));
    let snap = final_snap.expect("expected all_finished snapshot");
    assert!(!snap.running);
    assert_eq!(snap.skipped, 2);
    assert_eq!(snap.succeeded, 0);

    // 2. Merged PDF batch export compiles and writes a real PDF without creating contests/.
    let pdf_start = preview.start_batch_export(BatchExportRequestJs {
        format: "merged_pdf".into(),
        problem_ids: vec!["p1".into(), "p2".into()],
        title: Some("练习题集".into()),
        language: Some("chinese".into()),
        book: Some("statements".into()),
        output_path: None,
    });
    assert!(
        pdf_start.ok,
        "start_batch_export(merged_pdf) failed: {:?}",
        pdf_start.error
    );
    let (pdf_rx_opt, _) = preview.state.batch_event_receiver(pdf_start.task_id);
    let pdf_rx = pdf_rx_opt.expect("pdf receiver");
    let mut pdf_final = None;
    loop {
        match pdf_rx.lock().unwrap().recv_timeout(Duration::from_secs(20)) {
            Ok(ev) => {
                if ev.kind == "all_finished" || ev.kind == "error" {
                    pdf_final = Some(ev);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!("timed out waiting for merged PDF batch export");
            }
        }
    }
    let pdf_ev = pdf_final.expect("expected terminal PDF event");
    assert_eq!(
        pdf_ev.kind, "all_finished",
        "merged PDF failed: {:?}",
        pdf_ev.error
    );
    let out_path = pdf_ev
        .snapshot
        .output_path
        .as_deref()
        .expect("output_path should be set");
    assert!(std::path::Path::new(out_path).is_file());
    assert!(
        dir.0.join("contests").read_dir().unwrap().next().is_none(),
        "merged_pdf must not create any contest directory"
    );

    // 3. Stopping batch task on workspace switch / Preview drop wakes a blocked receiver immediately with "closed".
    let (manual_tx, manual_rx) = std::sync::mpsc::channel();
    let rx_arc = std::sync::Arc::new(std::sync::Mutex::new(manual_rx));
    let cancel_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut slot = preview.state.jobs.batch_task.lock().unwrap();
        slot.task_id = 999;
        slot.running = true;
        slot.cancel_flag = Some(cancel_flag.clone());
        slot.close_tx = Some(manual_tx);
        slot.event_rx = Some(rx_arc.clone());
    }

    assert!(preview.cancel_batch_task().ok);
    assert!(cancel_flag.load(Ordering::Relaxed));
    assert!(preview.batch_task_status().cancelled);

    let (woke_tx, woke_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let ev = rx_arc.lock().unwrap().recv().ok();
        let _ = woke_tx.send(ev.map(|e| e.kind));
    });

    drop(preview);
    let woke_kind = woke_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("blocked batch receiver should wake immediately on Preview drop");
    assert_eq!(woke_kind.as_deref(), Some("closed"));
}

#[test]
fn phase3c_interactive_runs_subtasks_and_scoring_bridge() {
    let (_dir, preview) = init_temp_preview("phase3c-bridge");
    assert!(preview.create_problem("guess".into(), "Guess".into()).ok);

    // Init with interactive + multi-run + subtasks options.
    let init = preview.init_package_with_options("guess".into(), true, Some(2), true);
    assert!(
        init.ok,
        "init_package_with_options failed: {:?}",
        init.error
    );
    assert!(init.created_files.iter().any(|f| f == "interactor.cpp"));

    let insp_res = preview.inspect_package("guess".into(), None);
    assert!(insp_res.ok && insp_res.has_package);
    let insp: JsonValue = insp_res
        .inspection_json
        .parse()
        .expect("valid inspection json");
    assert_eq!(insp["interactive"], true);
    assert_eq!(insp["runs"], 2);
    assert_eq!(insp["total_score"], 100);
    assert_eq!(insp["files"]["interactor"], "interactor.cpp");
    assert_eq!(insp["subtasks"].as_array().unwrap().len(), 2);

    // Update runs and delete/recreate interactor.
    assert!(preview.set_package_runs("guess".into(), Some(3)).ok);
    let after_runs: JsonValue = preview
        .inspect_package("guess".into(), None)
        .inspection_json
        .parse()
        .unwrap();
    assert_eq!(after_runs["runs"], 3);

    assert!(preview.delete_interactor("guess".into()).ok);
    let after_del_int: JsonValue = preview
        .inspect_package("guess".into(), None)
        .inspection_json
        .parse()
        .unwrap();
    assert_eq!(after_del_int["interactive"], false);

    let recreated =
        preview.create_package_source("guess".into(), "interactor".into(), "interactor".into());
    assert!(
        recreated.ok,
        "recreate interactor failed: {:?}",
        recreated.error
    );
    assert_eq!(recreated.rel_path, "interactor.cpp");

    // Reset runs to single-run default.
    assert!(preview.set_package_runs("guess".into(), None).ok);
    let after_reset_runs: JsonValue = preview
        .inspect_package("guess".into(), None)
        .inspection_json
        .parse()
        .unwrap();
    assert_eq!(after_reset_runs["runs"], 1);

    // Upsert subtask, assign test subtask, set solution scoring, and delete subtask with reference cleanup.
    assert!(
        preview
            .upsert_subtask(
                "guess".into(),
                "3".into(),
                20,
                vec!["1".into()],
                "sum".into(),
            )
            .ok
    );
    assert!(
        preview
            .set_test_subtask("guess".into(), 0, Some("3".into()))
            .ok
    );

    let brute = preview.create_package_source("guess".into(), "solution".into(), "brute".into());
    assert!(brute.ok);
    assert!(
        preview
            .set_solution_scoring(
                "guess".into(),
                "brute".into(),
                Some("[20, 50]".into()),
                Some(r#"{"1":"AC","3":["WA","TLE"]}"#.into()),
            )
            .ok
    );

    let with_sub3: JsonValue = preview
        .inspect_package("guess".into(), None)
        .inspection_json
        .parse()
        .unwrap();
    assert_eq!(with_sub3["total_score"], 120);
    let brute_info = with_sub3["solutions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "brute")
        .expect("brute solution in inspection");
    assert_eq!(brute_info["score"], serde_json::json!([20, 50]));
    assert_eq!(brute_info["subtasks"]["1"], "AC");

    assert!(preview.delete_subtask("guess".into(), "3".into(), true).ok);
    let after_del_sub3: JsonValue = preview
        .inspect_package("guess".into(), None)
        .inspection_json
        .parse()
        .unwrap();
    assert_eq!(after_del_sub3["total_score"], 100);
    assert_eq!(after_del_sub3["subtasks"].as_array().unwrap().len(), 2);
}

#[test]
fn functional_grader_app_bridge_crud_and_options() {
    let dir = TempDir::new("func-grader-app");
    let preview = Preview::new(None);
    let info = preview.init_workspace(dir.0.display().to_string(), None);
    assert!(info.error.is_none());
    assert!(
        preview
            .create_problem("guess-fn".into(), "Guess Function".into())
            .ok
    );

    // 1. init_package_with_full_options (grader + sample_grader)
    let init =
        preview.init_package_with_full_options("guess-fn".into(), false, true, true, None, false);
    assert!(init.ok, "init failed: {:?}", init.error);
    assert!(init.created_files.iter().any(|f| f == "grader/grader.cpp"));
    assert!(init.created_files.iter().any(|f| f == "grader/guess_fn.h"));
    assert!(
        init.created_files
            .iter()
            .any(|f| f == "grader/sample_grader.cpp")
    );

    let insp: JsonValue = preview
        .inspect_package("guess-fn".into(), None)
        .inspection_json
        .parse()
        .unwrap();
    assert_eq!(insp["grader"], "grader/grader.cpp");
    assert_eq!(insp["sample_grader"], "grader/sample_grader.cpp");
    assert_eq!(
        insp["grader_headers"],
        serde_json::json!(["grader/guess_fn.h"])
    );

    // 2. CRUD: create extra header, read, write, rename, delete, and path escape rejection.
    let extra =
        preview.create_package_source("guess-fn".into(), "grader_header".into(), "aux.hpp".into());
    assert!(extra.ok, "{:?}", extra.error);
    assert_eq!(extra.rel_path, "grader/aux.hpp");

    let read = preview.read_package_source("guess-fn".into(), "grader/aux.hpp".into());
    assert!(read.ok && read.content.contains("#pragma once"));

    let wrote = preview.write_package_source(
        "guess-fn".into(),
        "grader/aux.hpp".into(),
        "#pragma once\nint aux_fn();\n".into(),
    );
    assert!(wrote.ok, "{:?}", wrote.error);
    assert!(
        preview
            .read_package_source("guess-fn".into(), "grader/aux.hpp".into())
            .content
            .contains("aux_fn")
    );

    let renamed = preview.rename_grader_header(
        "guess-fn".into(),
        "grader/aux.hpp".into(),
        "helper.h".into(),
    );
    assert!(renamed.ok, "{:?}", renamed.error);
    assert_eq!(renamed.rel_path, "grader/helper.h");

    assert!(
        preview
            .delete_package_source("guess-fn".into(), "grader/helper.h".into())
            .ok
    );
    assert!(
        !preview
            .read_package_source("guess-fn".into(), "../escape.cpp".into())
            .ok
    );

    // 3. Disable grader mode (delete_grader_dir) and re-enable (enable_grader_mode).
    assert!(preview.delete_grader_dir("guess-fn".into()).ok);
    let insp_off: JsonValue = preview
        .inspect_package("guess-fn".into(), None)
        .inspection_json
        .parse()
        .unwrap();
    assert!(insp_off["grader"].is_null());

    let enabled = preview.enable_grader_mode("guess-fn".into());
    assert!(enabled.ok, "{:?}", enabled.error);
    assert!(
        enabled
            .created_files
            .iter()
            .any(|f| f == "grader/grader.cpp")
    );
    assert!(
        enabled
            .created_files
            .iter()
            .any(|f| f == "grader/guess_fn.h")
    );
}

// ---- Phase 4A: Training status, URL resolution, Plugins & Sync bridge tests ------------

#[test]
fn phase4a_resolve_problem_url_and_create_dedup() {
    let ws_dir = TempDir::new("p4a-url-ws");
    let data_dir = TempDir::new("p4a-url-data");
    let preview = Preview::new(Some(data_dir.0.display().to_string()));
    let info = preview.init_workspace(ws_dir.0.display().to_string(), None);
    assert!(info.error.is_none());

    // Pre-populate oj_problem_meta cache so resolve_problem_url stays 100% offline.
    let mut db = xcpc_sync::SyncDb::open(&data_dir.0).unwrap();
    db.upsert_problem_meta(&xcpc_sync::CachedProblemMeta {
        platform: "codeforces".into(),
        problem_key: "1999A".into(),
        title: Some("A+B Again?".into()),
        url: Some("https://codeforces.com/problemset/problem/1999/A".into()),
        raw_rating: Some(800),
        normalized_rating: Some(800),
        tags: vec!["implementation".into(), "math".into()],
        updated_at: "2026-11-24T00:00:00Z".into(),
    })
    .unwrap();

    let resolved = preview
        .state
        .resolve_problem_url("https://codeforces.com/problemset/problem/1999/A");
    assert!(resolved.ok, "resolve error: {:?}", resolved.error);
    assert_eq!(resolved.platform, "codeforces");
    assert_eq!(resolved.problem_key, "1999A");
    assert_eq!(resolved.suggested_slug, "cf-1999a");
    assert_eq!(resolved.title.as_deref(), Some("A+B Again?"));
    assert_eq!(resolved.tags, vec!["implementation", "math"]);
    assert!(resolved.existing_problem_id.is_none());

    // Create from URL.
    let created = preview.create_problem_from_url(
        resolved.suggested_slug.clone(),
        resolved.title.clone().unwrap(),
        resolved.platform.clone(),
        resolved.problem_key.clone(),
        resolved.url.clone(),
        resolved.tags.clone(),
        None,
    );
    assert!(created.ok);
    assert!(!created.existed);
    assert_eq!(created.problem_id, "cf-1999a");

    // Re-resolving now detects existing_problem_id, and creating again deduplicates.
    let resolved2 = preview
        .state
        .resolve_problem_url("https://codeforces.com/contest/1999/problem/A");
    assert!(resolved2.ok);
    assert_eq!(resolved2.existing_problem_id.as_deref(), Some("cf-1999a"));

    let dup = preview.create_problem_from_url(
        "another-slug".into(),
        "Dup".into(),
        "codeforces".into(),
        "1999A".into(),
        resolved2.url,
        vec![],
        None,
    );
    assert!(dup.ok);
    assert!(dup.existed);
    assert_eq!(dup.problem_id, "cf-1999a");
}

#[test]
fn phase4a_plugins_overview_handles_repos_and_export() {
    let data_dir = TempDir::new("p4a-plugins-data");
    let preview = Preview::new(Some(data_dir.0.display().to_string()));

    let overview = preview.get_plugins_overview();
    assert!(overview.error.is_none());
    assert!(overview.auto_sync_on_startup);
    assert!(
        overview
            .plugins
            .iter()
            .any(|p| p.id == "codeforces" && p.origin == "builtin")
    );
    assert!(
        overview
            .plugins
            .iter()
            .any(|p| p.id == "atcoder" && p.origin == "builtin")
    );

    // Configure handle, auto-sync, enable/disable, repo, and export built-in copy.
    assert!(
        preview
            .set_sync_handle("codeforces".into(), "tourist".into())
            .ok
    );
    assert!(preview.set_auto_sync_on_startup(false).ok);
    assert!(preview.set_plugin_enabled("atcoder".into(), false).ok);
    assert!(
        preview
            .add_plugin_repo("https://example.com/plugins/index.json".into())
            .ok
    );
    let exported = preview.export_builtin_plugin("codeforces".into());
    assert!(exported.ok, "export failed: {:?}", exported.error);
    assert!(exported.path.is_some());

    let updated = preview.reload_plugins();
    assert!(!updated.auto_sync_on_startup);
    // Fresh data_dir subscribes to the official plugin repo by default, plus the custom repo added above.
    assert_eq!(updated.repos.len(), 2);
    assert!(
        updated
            .repos
            .iter()
            .any(|r| r.url == "https://example.com/plugins/index.json")
    );

    let cf = updated
        .plugins
        .iter()
        .find(|p| p.id == "codeforces")
        .unwrap();
    assert_eq!(cf.origin, "local_override");
    assert_eq!(cf.handle.as_deref(), Some("tourist"));

    let ac = updated.plugins.iter().find(|p| p.id == "atcoder").unwrap();
    assert!(!ac.enabled);

    assert!(
        preview
            .remove_plugin_repo("https://example.com/plugins/index.json".into())
            .ok
    );
    let after_remove = preview.get_plugins_overview();
    assert_eq!(after_remove.repos.len(), 1);
    assert!(
        !after_remove
            .repos
            .iter()
            .any(|r| r.url == "https://example.com/plugins/index.json")
    );
}

// ---- Phase 4B: Training Dashboard, Contests, Submissions & Ingest bridge tests ---------

#[test]
fn phase4b_training_dashboard_contests_submissions_and_ingest() {
    let ws_dir = TempDir::new("p4b-train-ws");
    let data_dir = TempDir::new("p4b-train-data");
    let preview = Preview::new(Some(data_dir.0.display().to_string()));
    let info = preview.init_workspace(ws_dir.0.display().to_string(), None);
    assert!(info.error.is_none());

    // Seed oj_sync.db with account, rating history, submissions, and contests.
    let mut db = xcpc_sync::SyncDb::open(&data_dir.0).unwrap();
    db.upsert_account(
        "codeforces",
        &xcpc_plugin::OjAccountSync {
            handle: "alice".into(),
            rating: Some(1950),
            max_rating: Some(2010),
            rank: Some("candidate master".into()),
            rating_history: vec![xcpc_plugin::OjRatingChange {
                contest_id: "2000".into(),
                contest_name: "Codeforces Round 1000".into(),
                rating_before: 1890,
                rating_after: 1950,
                rank: Some(320),
                at: 1_760_000_000,
            }],
        },
        "2026-11-24T12:00:00Z",
    )
    .unwrap();
    db.upsert_submissions(
        "codeforces",
        &[
            xcpc_plugin::OjSubmission {
                submission_id: "s1".into(),
                handle: "alice".into(),
                contest_id: Some("2000".into()),
                problem_index: Some("C".into()),
                problem_key: "2000C".into(),
                problem_title: "Graph Paths".into(),
                problem_url: Some("https://codeforces.com/problemset/problem/2000/C".into()),
                raw_rating: Some(1900.0),
                normalized_rating: Some(1900),
                tags: vec!["graphs".into(), "dp".into()],
                verdict: "WA".into(),
                language: Some("C++20".into()),
                submitted_at: 1_760_000_100,
            },
            xcpc_plugin::OjSubmission {
                submission_id: "s2".into(),
                handle: "alice".into(),
                contest_id: Some("2000".into()),
                problem_index: Some("C".into()),
                problem_key: "2000C".into(),
                problem_title: "Graph Paths".into(),
                problem_url: Some("https://codeforces.com/problemset/problem/2000/C".into()),
                raw_rating: Some(1900.0),
                normalized_rating: Some(1900),
                tags: vec!["graphs".into(), "dp".into()],
                verdict: "AC".into(),
                language: Some("C++20".into()),
                submitted_at: 1_760_000_200,
            },
            xcpc_plugin::OjSubmission {
                submission_id: "s3".into(),
                handle: "alice".into(),
                contest_id: Some("2000".into()),
                problem_index: Some("D".into()),
                problem_key: "2000D".into(),
                problem_title: "Hard Tree".into(),
                problem_url: Some("https://codeforces.com/problemset/problem/2000/D".into()),
                raw_rating: Some(2200.0),
                normalized_rating: Some(2200),
                tags: vec!["trees".into()],
                verdict: "TLE".into(),
                language: Some("C++20".into()),
                submitted_at: 1_760_000_300,
            },
        ],
        "2026-11-24T12:00:00Z",
    )
    .unwrap();
    db.upsert_contests(
        "codeforces",
        &[xcpc_plugin::OjContest {
            contest_id: "2100".into(),
            name: "Codeforces Round 1050".into(),
            start_time: 4_000_000_000,
            duration_sec: 7200,
            format: Some("CF".into()),
            url: Some("https://codeforces.com/contest/2100".into()),
        }],
        "2026-11-24T12:00:00Z",
    )
    .unwrap();

    // 1. Dashboard query.
    let dash_res = preview.training_dashboard(Some("all".into()), Some(2025), Some(1600));
    assert!(dash_res.ok, "dashboard error: {:?}", dash_res.error);
    let dash = dash_res.dashboard.unwrap();
    assert_eq!(dash.accounts[0].handle, "alice");
    assert_eq!(dash.accounts[0].rating, Some(1950));
    assert_eq!(dash.kpi.total_ac, 1);
    assert_eq!(dash.kpi.total_submissions, 3);
    assert_eq!(dash.rating_series[0].platform, "codeforces");
    assert_eq!(dash.rating_series[0].points[0].delta, Some(60));

    // 2. Contests query.
    let contests_res = preview.training_contests(Some("codeforces".into()), false);
    assert!(contests_res.ok, "contests error: {:?}", contests_res.error);
    assert_eq!(contests_res.contests.len(), 1);
    assert_eq!(contests_res.contests[0].contest_id, "2100");
    assert_eq!(contests_res.contests[0].status, "upcoming");

    // 3. Submissions query (by_problem + unsolved_only).
    let subs_res = preview.training_submissions(crate::TrainingSubmissionsQueryJs {
        by_problem: true,
        unsolved_only: true,
        ..Default::default()
    });
    assert!(subs_res.ok, "submissions error: {:?}", subs_res.error);
    let subs = subs_res.page.unwrap();
    assert_eq!(subs.total, 1);
    assert_eq!(subs.items[0].problem_key, "2000D");
    assert!(subs.items[0].library_problem_id.is_none());

    // 4. Recent official contests query returns authoritative RecentContestProblemJs fields.
    let recent_res = preview.training_recent_official_contests(Some(5));
    assert!(
        recent_res.ok,
        "recent official contests error: {:?}",
        recent_res.error
    );
    assert_eq!(recent_res.contests.len(), 1);
    let recent_c = &recent_res.contests[0];
    assert_eq!(recent_c.contest_id, "2000");
    let prob_d = recent_c
        .unsolved_problems
        .iter()
        .find(|p| p.problem_key == "2000D")
        .expect("2000D in recent official contest");
    assert_eq!(prob_d.problem_index.as_deref(), Some("D"));
    assert_eq!(prob_d.attempt_count, 1);
    assert!(!prob_d.already_in_practice);

    // 5. External URL validation rejects non-http(s) schemes.
    let bad_url = Preview::open_external_url("javascript:alert(1)".into());
    assert!(!bad_url.ok);
    assert_eq!(bad_url.code.as_deref(), Some("invalid_url"));

    // 6. Tier matching in Rust Core via AppController static methods.
    let cf_diff = crate::DifficultySpecJs {
        kind: "rating".into(),
        tiers: vec![
            crate::DifficultyTierSpecJs {
                min: Some(800),
                value: None,
                label: "灰".into(),
                label_en: Some("Newbie".into()),
                color: "#808080".into(),
            },
            crate::DifficultyTierSpecJs {
                min: Some(1600),
                value: None,
                label: "蓝".into(),
                label_en: Some("Expert".into()),
                color: "#0000ff".into(),
            },
        ],
    };
    let matched_diff = Preview::match_difficulty_tier(cf_diff.clone(), 1700).unwrap();
    assert_eq!(matched_diff.label, "蓝");
    assert_eq!(matched_diff.label_en.as_deref(), Some("Expert"));
    let below_min = Preview::match_difficulty_tier(cf_diff, 500).unwrap();
    assert_eq!(below_min.label, "灰");

    let luogu_diff = crate::DifficultySpecJs {
        kind: "tiers".into(),
        tiers: vec![crate::DifficultyTierSpecJs {
            min: None,
            value: Some(1),
            label: "入门".into(),
            label_en: Some("Intro".into()),
            color: "#fe4c61".into(),
        }],
    };
    assert_eq!(
        Preview::match_difficulty_tier(luogu_diff.clone(), 1)
            .unwrap()
            .label,
        "入门"
    );
    assert!(Preview::match_difficulty_tier(luogu_diff, 99).is_none());

    let cf_rating = crate::RatingSpecJs {
        tiers: vec![
            crate::RatingTierSpecJs {
                min: 0,
                label: "新手".into(),
                label_en: Some("Newbie".into()),
                color: "#808080".into(),
            },
            crate::RatingTierSpecJs {
                min: 1900,
                label: "紫名".into(),
                label_en: Some("Candidate Master".into()),
                color: "#aa00aa".into(),
            },
        ],
    };
    let matched_rating = Preview::match_rating_tier(cf_rating, 1950).unwrap();
    assert_eq!(matched_rating.label_en.as_deref(), Some("Candidate Master"));

    // 7. Platform display table and OJ platforms metadata return typed DTOs.
    let table_res = preview.platform_display_table();
    assert!(table_res.ok);
    assert!(table_res.platforms.iter().any(|p| p.id == "codeforces"));
    let meta_res = preview.oj_platforms_metadata();
    assert!(meta_res.ok);
    assert!(
        meta_res
            .platforms
            .iter()
            .any(|p| p.plugin_id == "codeforces")
    );
}

#[test]
fn phase4c_plugin_toolbox_commands_and_render_bridge() {
    let data_dir = TempDir::new("phase4c-toolbox");
    let ws_dir = TempDir::new("phase4c-toolbox-ws");
    let preview = Preview::new(Some(data_dir.0.display().to_string()));
    let ws_info = preview.init_workspace(ws_dir.0.display().to_string(), None);
    assert!(ws_info.error.is_none());
    assert!(
        preview
            .create_problem("alpha".into(), "Alpha Problem".into())
            .ok
    );

    // Install two local tool plugins (official tools live in the remote official repo):
    // 1. `demo-headless`: zero-permission headless tool + global command, no UI entry.
    let headless_src = TempDir::new("phase4c-headless-src");
    std::fs::write(
        headless_src.0.join("manifest.toml"),
        r#"id = "demo-headless"
name = "Demo Headless"
version = "0.1.0"
description = "Headless tool"
capabilities = ["tool", "commands"]
entry = "index.js"

[[tools]]
id = "echo"
name = "Echo"
description = "Echoes text"

[[commands]]
id = "open-echo"
title = "Open Echo"
context = "global"
"#,
    )
    .unwrap();
    std::fs::write(
        headless_src.0.join("index.js"),
        r#"exports.runTool = function(toolId, inputs) {
  return { blocks: [{ type: "text", content: "echo:" + (inputs.text || "") }] };
};
exports.runCommand = function() {
  return { kind: "toast", message: "ok" };
};
"#,
    )
    .unwrap();
    let inst1 = preview
        .state
        .install_plugin_from_path(&headless_src.0, false);
    assert!(inst1.ok, "install demo-headless failed: {:?}", inst1.error);

    // 2. `demo-web-ui`: pure-Web `ui.html` plugin declaring `workspace_read = true` (starts pending_trust).
    let webui_src = TempDir::new("phase4c-webui-src");
    std::fs::write(
        webui_src.0.join("manifest.toml"),
        r#"id = "demo-web-ui"
name = "Demo Web UI"
version = "0.1.0"
description = "WebView tool"
capabilities = ["tool", "commands"]
ui_entry = "ui.html"

[permissions]
workspace_read = true

[[commands]]
id = "open-ui"
title = "Open Web UI"
context = "global"
"#,
    )
    .unwrap();
    std::fs::write(
        webui_src.0.join("index.js"),
        r#"exports.runCommand = function() { return { kind: "open_tool", plugin_id: "demo-web-ui" }; };"#,
    )
    .unwrap();
    std::fs::write(
        webui_src.0.join("ui.html"),
        "<!doctype html><html><body><h1>Demo Web UI</h1></body></html>",
    )
    .unwrap();
    let inst2 = preview.state.install_plugin_from_path(&webui_src.0, false);
    assert!(inst2.ok, "install demo-web-ui failed: {:?}", inst2.error);

    // 1. Before trusting demo-web-ui, plugin_list_tools only returns trusted demo-headless,
    //    and load_plugin_ui_html + plugin_workspace_query return PLUGIN_UNTRUSTED.
    let listed_before = preview.plugin_list_tools();
    assert!(
        listed_before.ok,
        "list tools error: {:?}",
        listed_before.error
    );
    let ids_before: HashSet<&str> = listed_before
        .groups
        .iter()
        .map(|g| g.plugin_id.as_str())
        .collect();
    assert!(
        ids_before.contains("demo-headless"),
        "missing demo-headless: {ids_before:?}"
    );
    assert!(
        !ids_before.contains("demo-web-ui"),
        "untrusted demo-web-ui should not appear in list_tools: {ids_before:?}"
    );

    let untrusted_ui = preview.load_plugin_ui_html("demo-web-ui".into());
    assert!(!untrusted_ui.ok);
    assert_eq!(untrusted_ui.error_code.as_deref(), Some("PLUGIN_UNTRUSTED"));

    let untrusted_ws =
        preview.plugin_workspace_query("demo-web-ui".into(), "listProblems".into(), None);
    assert!(!untrusted_ws.ok);
    assert_eq!(untrusted_ws.error_code.as_deref(), Some("PLUGIN_UNTRUSTED"));

    // 2. Trust demo-web-ui: now it appears in plugin_list_tools, and load_plugin_ui_html +
    //    plugin_workspace_query succeed.
    assert!(preview.trust_plugin("demo-web-ui".into()).ok);
    let listed = preview.plugin_list_tools();
    assert!(listed.ok, "list tools error: {:?}", listed.error);
    let ids: HashSet<&str> = listed.groups.iter().map(|g| g.plugin_id.as_str()).collect();
    assert!(
        ids.contains("demo-headless"),
        "missing demo-headless: {ids:?}"
    );
    assert!(ids.contains("demo-web-ui"), "missing demo-web-ui: {ids:?}");

    // 3. plugin_run_tool runs headless tool cleanly.
    let run_res = preview
        .state
        .plugin_run_tool("demo-headless", "echo", r#"{"text":"hello"}"#);
    assert!(run_res.ok, "run_tool error: {:?}", run_res.error);
    let exec_json: serde_json::Value = serde_json::from_str(&run_res.report_json.unwrap()).unwrap();
    assert_eq!(exec_json["blocks"][0]["content"], "echo:hello");

    let web_ui = preview.load_plugin_ui_html("demo-web-ui".into());
    assert!(web_ui.ok, "load_plugin_ui_html error: {:?}", web_ui.error);
    assert_eq!(web_ui.plugin_id.as_deref(), Some("demo-web-ui"));
    assert_eq!(web_ui.workspace_read, Some(true));
    assert!(
        web_ui
            .html
            .as_deref()
            .unwrap_or("")
            .contains("<h1>Demo Web UI</h1>")
    );

    let ws_list = preview.plugin_workspace_query("demo-web-ui".into(), "listProblems".into(), None);
    assert!(ws_list.ok, "workspace query error: {:?}", ws_list.error);
    let ws_problems: serde_json::Value = serde_json::from_str(&ws_list.data_json.unwrap()).unwrap();
    assert_eq!(ws_problems.as_array().unwrap().len(), 1);
    assert_eq!(ws_problems[0]["id"], "alpha");

    // demo-headless does not declare workspace_read -> PERMISSION_DENIED.
    let denied_ws =
        preview.plugin_workspace_query("demo-headless".into(), "listProblems".into(), None);
    assert!(!denied_ws.ok);
    assert_eq!(denied_ws.error_code.as_deref(), Some("PERMISSION_DENIED"));

    // 4. plugin_kv_{get,set,remove} roundtrip.
    assert!(
        preview
            .plugin_kv_set("demo-web-ui".into(), "state".into(), r#"{"n":42}"#.into())
            .ok
    );
    let got = preview.plugin_kv_get("demo-web-ui".into(), "state".into());
    assert!(got.ok && got.found);
    assert_eq!(got.value_json.as_deref(), Some(r#"{"n":42}"#));
    assert!(
        preview
            .plugin_kv_remove("demo-web-ui".into(), "state".into())
            .ok
    );
    let after_rm = preview.plugin_kv_get("demo-web-ui".into(), "state".into());
    assert!(after_rm.ok && !after_rm.found);

    // 5. plugin_render_svg_png rasterizes valid SVG into non-empty base64 PNG.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect width="64" height="32" fill="#0b6989"/></svg>"##;
    let png_res = Preview::plugin_render_svg_png(svg.into(), Some(2.0));
    assert!(png_res.ok, "svg_to_png error: {:?}", png_res.error);
    let b64 = png_res.png_base64.unwrap();
    assert!(!b64.is_empty());

    // 6. plugin_list_commands lists installed commands and respects disabling.
    let cmds = preview.plugin_list_commands(Some("global".into()));
    assert!(cmds.ok, "list commands error: {:?}", cmds.error);
    assert!(cmds.commands.iter().any(|c| c.plugin_id == "demo-headless"));
    assert!(cmds.commands.iter().any(|c| c.plugin_id == "demo-web-ui"));

    // Disabling demo-web-ui removes it from both list_tools and list_commands.
    let dis = preview.set_plugin_enabled("demo-web-ui".into(), false);
    assert!(dis.ok);
    let listed_after = preview.plugin_list_tools();
    assert!(
        !listed_after
            .groups
            .iter()
            .any(|g| g.plugin_id == "demo-web-ui")
    );
}

#[test]
fn state_info_reads_only_in_memory_index_without_disk_io() {
    let (dir, preview) = init_temp_preview("state-info-in-memory");
    assert!(preview.create_problem("p1".into(), "Alpha".into()).ok);
    assert!(preview.create_contest("c1".into(), "Round 1".into()).ok);
    assert!(preview.compose_contest("c1".into(), vec!["p1".into()]).ok);

    let before = preview.workspace();
    assert_eq!(before.problems.len(), 1);
    assert_eq!(before.problems[0].title, "Alpha");
    assert_eq!(before.contests.len(), 1);
    assert_eq!(before.contests[0].items.len(), 1);
    assert_eq!(before.contests[0].items[0].title, "Alpha");

    // Delete on-disk manifests behind State's back (bypassing index refresh).
    // `State::info` (`preview.workspace()`) must still return the exact same snapshot
    // strictly from the in-memory `core.index` without touching the filesystem.
    std::fs::remove_file(dir.0.join("problems/p1/problem.toml")).unwrap();
    std::fs::remove_file(dir.0.join("contests/c1/contest.toml")).unwrap();
    let _ = std::fs::remove_file(dir.0.join("workspace.toml"));

    let after = preview.workspace();
    assert_eq!(after.problems.len(), 1);
    assert_eq!(after.problems[0].id, "p1");
    assert_eq!(after.problems[0].title, "Alpha");
    assert_eq!(after.contests.len(), 1);
    assert_eq!(after.contests[0].id, "c1");
    assert_eq!(after.contests[0].items.len(), 1);
    assert_eq!(after.contests[0].items[0].id, "p1");
    assert_eq!(after.contests[0].items[0].title, "Alpha");
}

#[test]
fn list_templates_json_hits_cache_on_problem_edits_and_invalidates_on_template_change() {
    let (dir, preview) = init_temp_preview("templates-cache-hit");
    assert!(preview.create_problem("p1".into(), "Cache Test".into()).ok);

    // Warm the template schema cache.
    let initial: serde_json::Value = serde_json::from_str(&preview.list_templates_json()).unwrap();
    assert!(initial["templates"].is_array());

    // Hold `math_engine` lock while editing problem files and querying `list_templates_json`.
    // If `list_templates_json` attempted to re-evaluate templates via `math_engine`, it would
    // deadlock here.
    {
        let _math_guard = preview.state.render.math_engine.lock().unwrap();
        assert!(
            preview
                .save(
                    "problems/p1/statement.md".into(),
                    "## 题目描述\n\nEdited.\n".into(),
                    None,
                )
                .ok
        );
        assert!(
            preview
                .update_problem_meta(
                    "p1".into(),
                    ProblemMetaPatchJs {
                        title: Some("Cache Test Edited".into()),
                        ..Default::default()
                    },
                )
                .ok
        );
        let hit: serde_json::Value = serde_json::from_str(&preview.list_templates_json()).unwrap();
        assert_eq!(hit["templates"], initial["templates"]);
    }

    // Adding a new template file under `templates/` must invalidate the fingerprint cache
    // and expose the new template in `list_templates_json`.
    let templates_dir = dir.0.join("templates");
    std::fs::create_dir_all(&templates_dir).unwrap();
    std::fs::write(
        templates_dir.join("custom-perf.typ"),
        "#let xcpc-template = (name: (zh: \"自定义\", en: \"Custom\"), options: ())\n#let render(data) = [ok]\n",
    )
    .unwrap();

    let refreshed: serde_json::Value =
        serde_json::from_str(&preview.list_templates_json()).unwrap();
    let ids: Vec<&str> = refreshed["templates"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["id"].as_str())
        .collect();
    assert!(
        ids.contains(&"custom-perf"),
        "expected custom-perf template after cache invalidation, got {ids:?}"
    );
}

#[test]
fn phase7_app_plugin_workspace_rw_render_and_template_eject() {
    let (dir, _init_preview) = init_temp_preview("phase7-app");
    let data_dir = dir.0.join("_app_data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let preview = Preview::new(Some(data_dir.display().to_string()));
    assert!(
        preview
            .open_workspace(dir.0.display().to_string(), false)
            .error
            .is_none()
    );
    assert!(preview.create_problem("p1".into(), "Origin".into()).ok);

    // 1. Install a template plugin and eject it into workspace `templates/`.
    let tpl_src = dir.0.join("_tpl_src").join("tpl-pack");
    xcpc_plugin::init_plugin_scaffold(&tpl_src, xcpc_plugin::ScaffoldKind::Template).unwrap();
    let pm = xcpc_plugin::PluginManager::new(&data_dir);
    let inst_tpl = pm.install_from_dir(&tpl_src).unwrap();
    assert!(!inst_tpl.pending_trust);
    preview.state.sync_engine_plugin_mounts();

    let tpls: serde_json::Value = serde_json::from_str(&preview.list_templates_json()).unwrap();
    assert!(
        tpls["templates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == "plugin:tpl-pack/sample")
    );
    let ej = preview.eject_plugin_template(
        "tpl-pack".into(),
        "sample".into(),
        Some("my-ejected".into()),
    );
    assert!(ej.ok, "eject failed: {:?}", ej.error);
    assert!(dir.0.join("templates/my-ejected.typ").is_file());

    // 2. Install a workspace_read + workspace_write plugin, trust it, test read/write + render.
    let rw_src = dir.0.join("_rw_src");
    std::fs::create_dir_all(&rw_src).unwrap();
    std::fs::write(rw_src.join("index.js"), "module.exports = {};\n").unwrap();
    std::fs::write(
        rw_src.join("manifest.toml"),
        r#"
id = "rw-helper"
name = "RW Helper"
version = "0.1.0"
capabilities = ["tool"]
[permissions]
workspace_read = true
workspace_write = true
"#,
    )
    .unwrap();
    let inst_rw = pm.install_from_dir(&rw_src).unwrap();
    assert!(inst_rw.pending_trust);
    assert!(preview.trust_plugin("rw-helper".into()).ok);

    // Overview reports workspace_write = true.
    let overview = preview.get_plugins_overview();
    let rw_summary = overview
        .plugins
        .iter()
        .find(|p| p.id == "rw-helper")
        .unwrap();
    assert!(rw_summary.workspace_read);
    assert!(rw_summary.workspace_write);

    // Create problem & upsert snippet via plugin_workspace_query -> updates workspace & index.
    let created = preview.plugin_workspace_query(
        "rw-helper".into(),
        "createProblem".into(),
        Some(r#"{"id":"from-plugin","title":"From Plugin","tags":["ad-hoc"]}"#.into()),
    );
    assert!(created.ok, "createProblem error: {:?}", created.error);
    assert!(
        preview
            .workspace()
            .problems
            .iter()
            .any(|p| p.id == "from-plugin")
    );

    let snip = preview.plugin_workspace_query(
        "rw-helper".into(),
        "upsertSnippet".into(),
        Some(r#"{"id":"fenwick","title":"Fenwick Tree","code":"struct BIT {};"}"#.into()),
    );
    assert!(snip.ok, "upsertSnippet error: {:?}", snip.error);
    let listed_snips =
        preview.plugin_workspace_query("rw-helper".into(), "listSnippets".into(), None);
    assert!(listed_snips.ok);
    let snips_json: serde_json::Value =
        serde_json::from_str(&listed_snips.data_json.unwrap()).unwrap();
    assert!(
        snips_json
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == "fenwick")
    );

    // Render Typst & LaTeX math via plugin_render_{typst,math}.
    let typst_res = preview.plugin_render_typst(
        "rw-helper".into(),
        "= Preview\n$x + y$".into(),
        Some(r#"{"format":"svg","theme":"light"}"#.into()),
    );
    assert!(typst_res.ok, "render_typst error: {:?}", typst_res.error);
    let typst_val: serde_json::Value = serde_json::from_str(&typst_res.data_json.unwrap()).unwrap();
    assert!(typst_val["svg"].as_str().unwrap().contains("<svg"));

    let math_res = preview.plugin_render_math(
        "rw-helper".into(),
        r"\frac{a}{b}".into(),
        Some(r#"{"display":true,"format":"png","scale":1.5}"#.into()),
    );
    assert!(math_res.ok, "render_math error: {:?}", math_res.error);
    let math_val: serde_json::Value = serde_json::from_str(&math_res.data_json.unwrap()).unwrap();
    assert!(!math_val["pngBase64"].as_str().unwrap().is_empty());
}

#[test]
fn phase8_training_progression_skill_set_mark_seen_and_training_pack() {
    let (dir, _init_preview) = init_temp_preview("phase8-progression");
    let data_dir = dir.0.join("_app_data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let preview = Preview::new(Some(data_dir.display().to_string()));
    assert!(
        preview
            .open_workspace(dir.0.display().to_string(), false)
            .error
            .is_none()
    );
    assert!(preview.create_problem("p1".into(), "Origin".into()).ok);
    let problem_toml_before =
        std::fs::read_to_string(dir.0.join("problems/p1/problem.toml")).unwrap();

    // 1. Initial progression: default 10-domain / 110-node tree, 43 achievements, first-init zero-bombardment.
    let res = preview.training_progression(None);
    assert!(res.ok, "training_progression failed: {:?}", res.error);
    let prog = res.progression.unwrap();
    assert_eq!(
        prog.active_preset_id,
        xcpc_domain::BUILTIN_DEFAULT_PRESET_ID
    );
    assert_eq!(prog.domains.len(), 10);
    assert_eq!(prog.tree_summary.total_nodes, 110);
    assert_eq!(prog.achievements.len(), 42);
    assert!(prog.newly_unlocked.is_empty());
    assert!(
        prog.sheets
            .iter()
            .any(|s| s.id == xcpc_domain::BUILTIN_SFOI_SHEET_ID),
        "expected built-in SFOI sheet"
    );

    // 2. Manual skill status set & validation (never modifies problem.toml).
    let bad_status = preview.training_skill_set("dsu".into(), "mastered".into());
    assert!(!bad_status.ok);
    let bad_node = preview.training_skill_set("nonexistent-node".into(), "proficient".into());
    assert!(!bad_node.ok);

    let set_res = preview.training_skill_set("dsu".into(), "proficient".into());
    assert!(set_res.ok, "training_skill_set failed: {:?}", set_res.error);
    let after_set = set_res.progression.unwrap();
    let dsu = after_set
        .nodes
        .iter()
        .find(|n| n.id == "dsu")
        .expect("dsu node");
    assert_eq!(dsu.level, "proficient");
    assert!(dsu.self_assessed);
    assert!(dir.0.join("training/skill-states.toml").is_file());
    let problem_toml_after =
        std::fs::read_to_string(dir.0.join("problems/p1/problem.toml")).unwrap();
    assert_eq!(problem_toml_before, problem_toml_after);

    let clear_res = preview.training_skill_set("dsu".into(), "auto".into());
    assert!(clear_res.ok);
    let after_clear = clear_res.progression.unwrap();
    let dsu = after_clear
        .nodes
        .iter()
        .find(|n| n.id == "dsu")
        .expect("dsu node");
    assert_eq!(dsu.level, "untouched");
    assert!(!dsu.self_assessed);

    // 3. New achievement unlock after initial seed -> detected in newly_unlocked -> cleared by mark_seen.
    let mut db = xcpc_sync::SyncDb::open(&data_dir).unwrap();
    let sub = xcpc_plugin::OjSubmission {
        submission_id: "9001".into(),
        handle: "alice".into(),
        contest_id: Some("1984".into()),
        problem_index: Some("D".into()),
        problem_key: "1984D".into(),
        problem_title: "Hard Problem".into(),
        problem_url: Some("https://codeforces.com/problemset/problem/1984/D".into()),
        raw_rating: Some(2100.0),
        normalized_rating: Some(2100),
        tags: vec!["dp".into()],
        verdict: "AC".into(),
        language: Some("GNU C++20".into()),
        submitted_at: 1_710_000_000,
    };
    db.upsert_submissions("codeforces", &[sub], "2026-11-29T00:00:00Z")
        .unwrap();
    assert!(
        preview
            .set_training_difficulty(vec!["codeforces:1984D".into()], Some(4))
            .ok
    );

    let after_ac_res = preview.training_progression(None);
    assert!(after_ac_res.ok);
    let after_ac = after_ac_res.progression.unwrap();
    assert!(
        after_ac
            .newly_unlocked
            .iter()
            .any(|a| a.id == "one-shot-hard"),
        "expected one-shot-hard in newly_unlocked: {:?}",
        after_ac.newly_unlocked
    );

    let seen_res = preview.training_achievements_mark_seen();
    assert!(seen_res.ok, "mark_seen failed: {:?}", seen_res.error);
    let after_seen_res = preview.training_progression(None);
    assert!(after_seen_res.ok);
    let after_seen = after_seen_res.progression.unwrap();
    assert!(after_seen.newly_unlocked.is_empty());

    // 4. TrainingPack plugin: preset, overlay, capability reporting, and safe fallback.
    let pack_src = dir.0.join("_pack_src").join("my-training-pack");
    xcpc_plugin::init_plugin_scaffold(&pack_src, xcpc_plugin::ScaffoldKind::TrainingPack).unwrap();
    let pm = xcpc_plugin::PluginManager::new(&data_dir);
    let inst = pm.install_from_dir(&pack_src).unwrap();
    assert!(!inst.pending_trust);

    let overview = preview.get_plugins_overview();
    let pack_summary = overview
        .plugins
        .iter()
        .find(|p| p.id == "my-training-pack")
        .expect("installed training pack");
    assert!(
        pack_summary
            .capabilities
            .contains(&"training_pack".to_owned())
    );

    let preset_id = "plugin:my-training-pack/starter".to_owned();
    let preset_res = preview.training_progression(Some(preset_id.clone()));
    assert!(preset_res.ok, "preset failed: {:?}", preset_res.error);
    let preset_prog = preset_res.progression.unwrap();
    assert_eq!(preset_prog.active_preset_id, preset_id);
    assert!(preset_prog.fallback_notice.is_none());
    assert!(
        preset_prog
            .available_presets
            .iter()
            .any(|p| p.id == preset_id)
    );

    // Requesting a missing/disabled preset falls back safely to builtin:xcpc-default.
    let fallback_res = preview.training_progression(Some("plugin:missing/tree".into()));
    assert!(fallback_res.ok);
    let fallback_prog = fallback_res.progression.unwrap();
    assert_eq!(
        fallback_prog.active_preset_id,
        xcpc_domain::BUILTIN_DEFAULT_PRESET_ID
    );
    assert!(fallback_prog.fallback_notice.is_some());
}

#[test]
fn phase8c_problem_sheets_app_crud_ac_toggle_and_plugin_sheets() {
    let (dir, _init_preview) = init_temp_preview("phase8c-sheets");
    let data_dir = dir.0.join("_app_data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let preview = Preview::new(Some(data_dir.display().to_string()));
    assert!(
        preview
            .open_workspace(dir.0.display().to_string(), false)
            .error
            .is_none()
    );

    // 1. Built-in SFOI sheet is listed and inspectable with StudyingFather attribution.
    let listed = preview.list_problem_sheets();
    assert!(listed.ok, "list_problem_sheets failed: {:?}", listed.error);
    let sheets: Vec<xcpc_sync::ProblemSheetState> =
        serde_json::from_str(listed.report_json.as_deref().unwrap()).unwrap();
    assert!(
        sheets
            .iter()
            .any(|s| s.id == xcpc_domain::BUILTIN_SFOI_SHEET_ID)
    );

    let sfoi_res = preview.get_problem_sheet(xcpc_domain::BUILTIN_SFOI_SHEET_ID.to_owned());
    assert!(sfoi_res.ok);
    let sfoi: xcpc_sync::ProblemSheetState =
        serde_json::from_str(sfoi_res.report_json.as_deref().unwrap()).unwrap();
    assert_eq!(sfoi.attribution.as_ref().unwrap().author, "StudyingFather");
    assert!(!sfoi.editable);

    // 2. Create workspace sheet, add section & item, toggle AC, and verify proficiency updates.
    let mut sheet_name = std::collections::BTreeMap::new();
    sheet_name.insert("zh".to_owned(), "我的 DP 题单".to_owned());
    sheet_name.insert("en".to_owned(), "My DP Sheet".to_owned());
    let create = preview.create_workspace_problem_sheet(crate::CreateWorkspaceSheetRequestJs {
        id: "my-dp-sheet".into(),
        name: crate::LocalizedTextJs::Map(sheet_name),
        description: Some(crate::LocalizedTextJs::Plain("Custom sprint".into())),
    });
    assert!(create.ok, "create sheet failed: {:?}", create.error);
    assert!(dir.0.join("training/sheets/my-dp-sheet.toml").is_file());

    let mut sec_name = std::collections::BTreeMap::new();
    sec_name.insert("zh".to_owned(), "基础线性".to_owned());
    sec_name.insert("en".to_owned(), "Basic Linear".to_owned());
    let sec = preview.upsert_workspace_sheet_section(
        "my-dp-sheet".into(),
        crate::ProblemSheetSectionInputJs {
            id: "sec-1".into(),
            name: crate::LocalizedTextJs::Map(sec_name),
            description: None,
            skill_nodes: vec!["dp-linear".into()],
        },
    );
    assert!(sec.ok, "upsert section failed: {:?}", sec.error);

    let add = preview.add_workspace_sheet_item(
        "my-dp-sheet".into(),
        "sec-1".into(),
        crate::ProblemSheetItemInputJs {
            platform: Some("luogu".into()),
            problem_key: Some("P1020".into()),
            problem_id: None,
            title: Some("P1020 导弹拦截".into()),
            url: Some("https://www.luogu.com.cn/problem/P1020".into()),
            rating: None,
            required: true,
            note: None,
        },
    );
    assert!(add.ok, "add item failed: {:?}", add.error);

    let toggled = preview.toggle_sheet_item_ac(crate::ToggleSheetItemAcRequestJs {
        platform: Some("luogu".into()),
        problem_key: Some("P1020".into()),
        problem_id: None,
        title: Some("P1020 导弹拦截".into()),
        url: Some("https://www.luogu.com.cn/problem/P1020".into()),
        solved: true,
    });
    assert!(toggled.ok, "toggle AC failed: {:?}", toggled.error);
    let after_ac = toggled.progression.unwrap();
    let custom = after_ac
        .sheets
        .iter()
        .find(|s| s.id == "my-dp-sheet")
        .expect("my-dp-sheet");
    assert!(custom.editable);
    assert_eq!(custom.solved_items, 1);
    assert!(custom.completed);

    // 3. Install a training_pack plugin with `[[problem_sheets]]` and verify it merges in.
    let plug_dir = dir.0.join("_sheet_plug");
    std::fs::create_dir_all(plug_dir.join("sheets")).unwrap();
    std::fs::write(
        plug_dir.join("manifest.toml"),
        r#"
id = "club-sheets"
name = "Club Sheets"
version = "0.1.0"
capabilities = ["training_pack"]

[[problem_sheets]]
id = "club-warmup"
name = "Club Warmup"
entry = "sheets/warmup.toml"
"#,
    )
    .unwrap();
    std::fs::write(
        plug_dir.join("sheets/warmup.toml"),
        r#"
id = "club-warmup"
name = "Club Warmup"

[[sections]]
id = "s1"
name = "Warmup"
skill_nodes = ["intro-warmup"]

  [[sections.items]]
  platform = "codeforces"
  problem_key = "4A"
  title = "Watermelon"
  required = true
"#,
    )
    .unwrap();
    let pm = xcpc_plugin::PluginManager::new(&data_dir);
    let inst = pm.install_from_dir(&plug_dir).unwrap();
    assert!(!inst.pending_trust);

    let plug_sheet = preview.get_problem_sheet("club-warmup".into());
    assert!(
        plug_sheet.ok,
        "plugin sheet missing: {:?}",
        plug_sheet.error
    );
    let plug_state: xcpc_sync::ProblemSheetState =
        serde_json::from_str(plug_sheet.report_json.as_deref().unwrap()).unwrap();
    assert_eq!(plug_state.plugin_id.as_deref(), Some("club-sheets"));
    assert!(!plug_state.editable);
}

#[test]
fn close_workspace_and_remove_recent_keeps_files_on_disk() {
    let data = TempDir::new("close-ws-data");
    let ws1 = TempDir::new("close-ws-one");
    let ws2 = TempDir::new("close-ws-two");

    let app = Preview::new(Some(data.0.display().to_string()));
    let info1 = app.init_workspace(ws1.0.display().to_string(), None);
    assert!(!info1.root.is_empty());
    let info2 = app.init_workspace(ws2.0.display().to_string(), None);
    assert!(!info2.root.is_empty());
    assert_eq!(app.recent_workspaces().len(), 2);

    // Close active workspace: active root becomes empty, recent history stays intact.
    let closed = app.close_workspace();
    assert!(closed.root.is_empty());
    assert_eq!(app.recent_workspaces().len(), 2);

    // Restarting after explicit close does not auto-reopen the closed workspace.
    let restarted = Preview::new(Some(data.0.display().to_string()));
    assert!(restarted.workspace().root.is_empty());
    assert_eq!(restarted.recent_workspaces().len(), 2);

    // Removing from recent list does not touch files on disk and persists across restarts.
    let remaining = restarted.remove_recent_workspace(info1.root.clone());
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0], info2.root);
    assert!(ws1.0.join("workspace.toml").is_file());

    let after_remove = Preview::new(Some(data.0.display().to_string()));
    assert_eq!(after_remove.recent_workspaces(), vec![info2.root]);
}

#[test]
fn env_assistant_works_without_and_with_workspace() {
    let data = TempDir::new("env-assistant-data");
    let standalone = TempDir::new("env-assistant-standalone");
    let ws_dir = TempDir::new("env-assistant-ws");

    let app = Preview::new(Some(data.0.display().to_string()));
    // Explicitly close any auto-discovered workspace.
    app.close_workspace();
    assert!(app.workspace().root.is_empty());

    // Without workspace: env_doctor still succeeds.
    let doc = app.env_doctor(Some(standalone.0.display().to_string()), None);
    assert!(doc.ok, "env_doctor failed: {:?}", doc.error);
    assert_eq!(doc.report.unwrap().checks.len(), 10);

    // Without workspace and without target_dir: env_setup returns clear invalid_config error.
    let missing_target = app.env_setup(None, Some("all".into()));
    assert!(!missing_target.ok);
    assert_eq!(missing_target.code.as_deref(), Some("invalid_config"));

    // Without workspace but with explicit target_dir: env_setup succeeds without snippets_dir.
    let setup_standalone =
        app.env_setup(Some(standalone.0.display().to_string()), Some("all".into()));
    assert!(
        setup_standalone.ok,
        "standalone env_setup failed: {:?}",
        setup_standalone.error
    );
    assert!(setup_standalone.report.unwrap().snippets_dir.is_none());
    assert!(standalone.0.join(".vscode/launch.json").is_file());
    assert!(standalone.0.join(".clangd").is_file());

    // With an open workspace: env_setup defaults to workspace root and injects snippets/.
    let ws_info = app.init_workspace(ws_dir.0.display().to_string(), None);
    assert!(!ws_info.root.is_empty());
    let setup_ws = app.env_setup(None, Some("clangd".into()));
    assert!(
        setup_ws.ok,
        "workspace env_setup failed: {:?}",
        setup_ws.error
    );
    let expected_snippets = std::path::PathBuf::from(&ws_info.root).join("snippets");
    assert_eq!(
        setup_ws.report.unwrap().snippets_dir.as_deref(),
        Some(expected_snippets.to_string_lossy().as_ref())
    );
}

#[test]
fn prefs_practice_config_persists_and_is_backwards_compatible() {
    let data = TempDir::new("prefs-practice-compat");

    // 1. Legacy prefs.json without `practice` loads defaults cleanly.
    std::fs::write(
        data.0.join("prefs.json"),
        r#"{"splitRatio": 0.6, "language": "zh-CN", "frecency": {}}"#,
    )
    .unwrap();
    let loaded_legacy = crate::prefs::load_practice_config(Some(&data.0));
    assert_eq!(loaded_legacy, xcpc_storage::PracticeConfig::default());

    // 2. Partial `practice` object fills remaining fields with defaults.
    std::fs::write(
        data.0.join("prefs.json"),
        r#"{"splitRatio": 0.6, "practice": {"root_dir": "~/cp"}}"#,
    )
    .unwrap();
    let loaded_partial = crate::prefs::load_practice_config(Some(&data.0));
    assert_eq!(loaded_partial.root_dir.as_deref(), Some("~/cp"));
    assert_eq!(
        loaded_partial.path_template_contest,
        "{platform}/{contest}/{index}"
    );
    assert_eq!(
        loaded_partial
            .platform_aliases
            .get("codeforces")
            .map(String::as_str),
        Some("cf")
    );

    // 3. save_practice_config persists atomically and preserves other prefs fields.
    let mut custom = xcpc_storage::PracticeConfig {
        root_dir: Some("~/my-cp".to_owned()),
        path_template_single: "{platform}/single/{id}".to_owned(),
        ..Default::default()
    };
    custom
        .platform_aliases
        .insert("codeforces".to_owned(), "cf-dir".to_owned());
    custom
        .skeleton_by_platform
        .insert("codeforces".to_owned(), "// custom cf\n".to_owned());
    crate::prefs::save_practice_config(Some(&data.0), custom.clone());

    let reloaded = crate::prefs::load_practice_config(Some(&data.0));
    assert_eq!(reloaded, custom);

    // 4. Frontend save_prefs does not clobber persisted practice config.
    let app = Preview::new(Some(data.0.display().to_string()));
    let mut ui_prefs = app.load_prefs();
    ui_prefs.split_ratio = 0.45;
    app.save_prefs(ui_prefs);

    let after_ui_save = crate::prefs::load_practice_config(Some(&data.0));
    assert_eq!(after_ui_save, custom);
}

// ---- Phase 11C: practice workbench & Competitive Companion receiver ----------------------

fn practice_app(label: &str) -> (TempDir, TempDir, Preview) {
    let data = TempDir::new(&format!("{label}-data"));
    let ws = TempDir::new(&format!("{label}-ws"));
    let app = Preview::new(Some(data.0.display().to_string()));
    let info = app.init_training_workspace(ws.0.display().to_string(), None);
    assert!(info.error.is_none(), "init error: {:?}", info.error);
    (data, ws, app)
}

#[test]
fn practice_workbench_open_edit_samples_meta_and_source() {
    let (_data, ws, app) = practice_app("bench");
    let opened = app.practice_open(crate::PracticeOpenRequestJs {
        target: "https://codeforces.com/contest/1999/problem/A".into(),
        title: Some("Two Sums".into()),
        url: None,
    });
    assert!(opened.ok, "error: {:?} {:?}", opened.code, opened.error);
    let opened = opened.detail.unwrap();
    assert_eq!(opened.rel_path, "cf/1999/A");
    assert_eq!(opened.log_key, "codeforces:1999a");
    assert_eq!(opened.meta.title, "Two Sums");
    let dir = opened.dir.clone();
    assert!(dir.starts_with(&ws.0.canonicalize().unwrap().display().to_string()));

    // New sample → 01; then overwrite it by name; then add another and delete it.
    let d = app
        .practice_save_sample(dir.clone(), None, "1 2".into(), "3".into())
        .detail
        .unwrap();
    assert_eq!(d.samples[0].name, "01");
    assert_eq!(d.samples[0].input, "1 2\n");
    let d = app
        .practice_save_sample(dir.clone(), Some("01".into()), "2 2".into(), "4\n".into())
        .detail
        .unwrap();
    assert_eq!(d.samples[0].expected.as_deref(), Some("4\n"));
    let d = app
        .practice_save_sample(dir.clone(), None, "5 5".into(), "".into())
        .detail
        .unwrap();
    assert_eq!(d.samples.len(), 2);
    let d = app
        .practice_delete_sample(dir.clone(), "02".into())
        .detail
        .unwrap();
    assert_eq!(d.samples.len(), 1);
    assert!(
        !app.practice_save_sample(dir.clone(), Some("../x".into()), "".into(), "".into())
            .ok
    );

    // Meta: checker validated, stopwatch total kept.
    let m = app
        .practice_update_meta(
            dir.clone(),
            crate::PracticeMetaPatchJs {
                checker: Some("ncmp".into()),
                elapsed_seconds: Some(95.0),
                ..Default::default()
            },
        )
        .meta
        .unwrap();
    assert_eq!(m.checker, "ncmp");
    assert_eq!(m.elapsed_seconds, 95.0);
    assert!(
        !app.practice_update_meta(
            dir.clone(),
            crate::PracticeMetaPatchJs {
                checker: Some("evil".into()),
                ..Default::default()
            },
        )
        .ok
    );

    // Re-opening the same target keeps main.cpp.
    std::fs::write(
        std::path::Path::new(&dir).join("main.cpp"),
        "int main(){}\n",
    )
    .unwrap();
    let again = app
        .practice_open(crate::PracticeOpenRequestJs {
            target: "cf:1999A".into(),
            ..Default::default()
        })
        .detail
        .unwrap();
    assert_eq!(again.source.unwrap().text, "int main(){}\n");

    // Listed under 本地.
    let list = app.practice_local_list().list.unwrap();
    assert_eq!(list.problems.len(), 1);
    assert_eq!(list.problems[0].group, "cf");
}

#[test]
fn practice_workbench_refuses_dirs_outside_the_root() {
    let (_data, ws, app) = practice_app("bench-outside");
    std::fs::create_dir_all(ws.0.join("practice")).unwrap();
    let outside = TempDir::new("bench-outside-dir");
    std::fs::write(outside.0.join("meta.toml"), "title = \"x\"\n").unwrap();
    let res = app.practice_detail(outside.0.display().to_string());
    assert_eq!(res.code.as_deref(), Some("outside_root"));
    let res = app.practice_detail(ws.0.join("practice/nope").display().to_string());
    assert!(!res.ok);
}

#[test]
fn practice_mark_records_training_status() {
    let (_data, _ws, app) = practice_app("bench-mark");
    let opened = app
        .practice_open(crate::PracticeOpenRequestJs {
            target: "luogu:P1001".into(),
            title: Some("A+B".into()),
            url: None,
        })
        .detail
        .unwrap();
    let dir = opened.dir;
    let bad = app.practice_mark(dir.clone(), "upsolved".into());
    assert!(!bad.ok);
    assert_eq!(bad.code.as_deref(), Some("invalid_status"));
    let marked = app.practice_mark(dir, "ac".into());
    assert!(marked.ok, "error: {:?} {:?}", marked.code, marked.error);
    assert_eq!(marked.log_key.as_deref(), Some("luogu:p1001"));
    let view = app.training_practice();
    assert!(view.ok, "training_practice failed: {:?}", view.error);
    let view = view.view.unwrap();
    assert!(
        view.done.iter().any(|it| it.key == "luogu:p1001"),
        "{view:?}"
    );
}

#[test]
fn practice_new_takes_a_link_or_a_title_and_lists_it_as_todo() {
    let (_data, ws, app) = practice_app("bench-new");
    // A link: its contest path, its 做题 key.
    let made = app
        .practice_new("https://codeforces.com/contest/1999/problem/B".into())
        .data
        .unwrap();
    assert_eq!(made.log_key, "codeforces:1999b");
    assert!(std::path::Path::new(&made.dir).join("main.cpp").is_file());
    // A bare title, colon and slash included: one folder under `local/`, keyed by its title.
    let made = app.practice_new("Div 2: A/B".into()).data.unwrap();
    assert_eq!(made.log_key, "local:title:div 2: a/b");
    assert!(ws.0.join("practice/local/Div 2- A-B/meta.toml").is_file());
    assert!(!app.practice_new("  ".into()).ok);
    // Its 做题 row opens the same folder.
    let row = app
        .practice_open(crate::PracticeOpenRequestJs {
            target: "local:Div 2: A/B".into(),
            ..Default::default()
        })
        .detail
        .unwrap();
    assert_eq!(row.rel_path, "local/Div 2- A-B");

    let view = app.training_practice();
    assert!(view.ok, "training_practice failed: {:?}", view.error);
    let view = view.view.unwrap();
    for key in ["codeforces:1999b", "local:title:div 2: a/b"] {
        assert!(view.loose.iter().any(|it| it.key == key), "{key} {view:?}");
    }
}

#[test]
fn practice_detail_lists_contest_siblings_by_index() {
    let (_data, _ws, app) = practice_app("bench-siblings");
    let one = app
        .practice_open(crate::PracticeOpenRequestJs {
            target: "luogu:P1001".into(),
            ..Default::default()
        })
        .detail
        .unwrap();
    assert!(one.siblings.is_empty());
    assert!(
        app.practice_open(crate::PracticeOpenRequestJs {
            target: "cf:1999B".into(),
            ..Default::default()
        })
        .ok
    );
    let a = app
        .practice_open(crate::PracticeOpenRequestJs {
            target: "cf:1999A".into(),
            ..Default::default()
        })
        .detail
        .unwrap();
    assert!(
        app.practice_open(crate::PracticeOpenRequestJs {
            target: "cf:2000A".into(),
            ..Default::default()
        })
        .ok
    );
    let idx: Vec<&str> = a.siblings.iter().map(|s| s.index.as_str()).collect();
    assert_eq!(idx, ["A", "B"]);
    assert_eq!(a.siblings[1].log_key, "codeforces:1999b");
    // Same platform and contest in `meta.toml` is enough: the folder layout does not matter.
    let b = std::path::PathBuf::from(&a.siblings[1].dir);
    let root = b
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    std::fs::create_dir_all(root.join("moved")).unwrap();
    std::fs::rename(&b, root.join("moved").join("B")).unwrap();
    let a = app.practice_detail(a.dir).detail.unwrap();
    let idx: Vec<&str> = a.siblings.iter().map(|s| s.index.as_str()).collect();
    assert_eq!(idx, ["A", "B"]);
}

#[test]
fn practice_path_preview_validates_all_templates_and_source_file() {
    let (_data, _ws, app) = practice_app("bench-preview");
    let mut aliases = std::collections::BTreeMap::new();
    aliases.insert("codeforces".to_owned(), "codeforces-cf".to_owned());
    aliases.insert("luogu".to_owned(), "lg".to_owned());
    let res = app
        .practice_path_preview(crate::PracticePathPreviewRequestJs {
            path_template_contest: Some("{year}/{month}/{platform}/{contest}/{index}".into()),
            path_template_single: Some("{date}/{platform}/{id}".into()),
            path_template_vp: Some("vp/{contest}/{index_lower}".into()),
            source_file_template: Some("{index}.cpp".into()),
            platform_aliases: Some(aliases),
        })
        .report
        .unwrap();
    assert!(res.valid);
    assert!(
        res.contest
            .path
            .as_deref()
            .unwrap()
            .ends_with("/codeforces-cf/1999/A/A.cpp")
    );
    assert!(
        res.single
            .path
            .as_deref()
            .unwrap()
            .ends_with("/lg/P1001/P1001.cpp")
    );
    assert!(
        res.vp
            .path
            .as_deref()
            .unwrap()
            .ends_with("/vp/icpc-2025/a/A.cpp")
    );
    assert_eq!(res.source_file.file.as_deref(), Some("A.cpp"));

    let bad = app
        .practice_path_preview(crate::PracticePathPreviewRequestJs {
            path_template_contest: Some("{platform}/{unknown}/{index}".into()),
            path_template_single: Some("{platform}".into()),
            source_file_template: Some("meta.toml".into()),
            ..Default::default()
        })
        .report
        .unwrap();
    assert!(!bad.valid);
    assert!(!bad.contest.ok);
    assert!(!bad.single.ok);
    assert!(!bad.source_file.ok);
}

#[test]
fn practice_custom_groups_create_move_rename_delete() {
    let (_data, ws, app) = practice_app("bench-groups");
    let edit = |req: crate::PracticeGroupsEditJs| app.training_practice_groups_edit(req);
    assert!(
        edit(crate::PracticeGroupsEditJs {
            op: "create".into(),
            name: Some("数论专题".into()),
            ..Default::default()
        })
        .ok
    );
    assert!(
        edit(crate::PracticeGroupsEditJs {
            op: "create".into(),
            name: Some("DP".into()),
            ..Default::default()
        })
        .ok
    );
    assert!(
        !edit(crate::PracticeGroupsEditJs {
            op: "create".into(),
            name: Some("DP".into()),
            ..Default::default()
        })
        .ok
    );
    assert!(
        !edit(crate::PracticeGroupsEditJs {
            op: "create".into(),
            name: Some("  ".into()),
            ..Default::default()
        })
        .ok
    );
    // A key sits in one group: moving it again takes it out of the first.
    assert!(
        edit(crate::PracticeGroupsEditJs {
            op: "move".into(),
            keys: vec!["Codeforces:1999A".into(), "luogu:p1001".into()],
            name: Some("DP".into()),
            ..Default::default()
        })
        .ok
    );
    let g = edit(crate::PracticeGroupsEditJs {
        op: "move".into(),
        keys: vec!["codeforces:1999a".into()],
        name: Some("数论专题".into()),
        ..Default::default()
    });
    assert!(g.ok, "{:?}", g.error);
    assert_eq!(g.groups[0].keys, vec!["codeforces:1999a"]);
    assert_eq!(g.groups[1].keys, vec!["luogu:p1001"]);
    let g = edit(crate::PracticeGroupsEditJs {
        op: "move".into(),
        keys: vec!["luogu:p1001".into()],
        ..Default::default()
    });
    assert!(g.ok, "{:?}", g.error);
    // Emptied by the move: the group goes with its last problem.
    assert_eq!(g.groups.len(), 1);
    assert!(
        edit(crate::PracticeGroupsEditJs {
            op: "create".into(),
            name: Some("DP".into()),
            ..Default::default()
        })
        .ok
    );
    assert!(
        edit(crate::PracticeGroupsEditJs {
            op: "rename".into(),
            name: Some("DP".into()),
            to: Some("动态规划".into()),
            ..Default::default()
        })
        .ok
    );
    let g = edit(crate::PracticeGroupsEditJs {
        op: "delete".into(),
        name: Some("数论专题".into()),
        ..Default::default()
    });
    assert!(g.ok, "{:?}", g.error);
    assert_eq!(g.groups.len(), 1);
    assert_eq!(g.groups[0].name, "动态规划");
    assert!(ws.0.join("training/practice-groups.json").is_file());
    let view = app.training_practice();
    assert!(view.ok, "{:?}", view.error);
    assert_eq!(view.view.unwrap().custom_groups[0].name, "动态规划");
}

#[test]
fn practice_view_reads_contests_off_loose_problem_keys() {
    assert_eq!(
        crate::practice::contest_of_problem_key("codeforces", "1999D1").as_deref(),
        Some("1999")
    );
    assert_eq!(
        crate::practice::contest_of_problem_key("atcoder", "abc350_a").as_deref(),
        Some("abc350")
    );
    assert_eq!(
        crate::practice::contest_of_problem_key("codeforces", "1999"),
        None
    );
    assert_eq!(
        crate::practice::contest_of_problem_key("luogu", "P1001"),
        None
    );

    let (_data, _ws, app) = practice_app("bench-derived");
    assert!(
        app.practice_new("https://codeforces.com/contest/1999/problem/A".into())
            .ok
    );
    assert!(app.practice_new("luogu:P1001".into()).ok);
    let view = app.training_practice().view.unwrap();
    let d = &view.derived_contests["codeforces:1999a"];
    assert_eq!(d.key, "contest:codeforces:1999");
    assert_eq!(d.title, "Codeforces 1999");
    assert!(!view.derived_contests.contains_key("luogu:p1001"));

    // A whole contest from the extension is one contest group under the name it sent.
    for (name, url) in [
        ("A. One", "https://codeforces.com/contest/2001/problem/A"),
        ("B. Two", "https://codeforces.com/contest/2001/problem/B"),
    ] {
        let task: xcpc_storage::CompanionTask = serde_json::from_value(serde_json::json!({
            "name": name, "group": "Codeforces Round 2001", "url": url,
            "batch": {"id": "b1", "size": 2},
        }))
        .unwrap();
        app.state.practice_ingest_companion(&task).unwrap();
    }
    let view = app.training_practice().view.unwrap();
    let g = view
        .contest_groups
        .iter()
        .find(|g| g.key == "contest:codeforces:2001")
        .unwrap_or_else(|| panic!("{view:?}"));
    assert_eq!(g.title, "Codeforces Round 2001");
    assert_eq!(g.total, 2);
}

#[test]
fn practice_copy_expands_only_the_snippets_main_uses() {
    let (_data, ws, app) = practice_app("bench-bundle");
    let snippet = |slug: &str, code: &str| {
        let dir = ws.0.join("snippets").join(slug);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("snippet.toml"), format!("title = \"{slug}\"\n")).unwrap();
        std::fs::write(dir.join("code.hpp"), code).unwrap();
    };
    snippet(
        "dsu",
        "#pragma once\nstruct DSU { int n; DSU(int n): n(n) {} };\n",
    );
    snippet("fenwick", "#pragma once\nstruct Fenwick { int n; };\n");
    snippet(
        "pairio",
        "#pragma once\ninline std::ostream& operator<<(std::ostream& o, const std::pair<int, int>& p) { return o << p.first << ' ' << p.second; }\n",
    );
    let made = app.practice_new("cf:1999A".into()).data.unwrap();
    let dir = made.dir;
    // The new main.cpp starts with the aggregate header, kept up to date with the snippets.
    let main = std::path::Path::new(&dir).join("main.cpp");
    assert!(
        std::fs::read_to_string(&main)
            .unwrap()
            .contains("#include \"snippets.h\"")
    );
    let have_gpp = xcpc_judge::detect_toolchain(None).active.is_some();
    if !have_gpp {
        return;
    }

    std::fs::write(&main, "#include \"snippets.h\"\nusing namespace std;\nint main() { DSU d(3); cout << d.n << '\\n'; }\n").unwrap();
    let b = app.practice_bundle(dir.clone()).bundle.unwrap();
    assert!(!b.all_snippets);
    assert_eq!(b.snippets, vec!["dsu"]);
    let code = &b.code;
    assert!(
        code.contains("struct DSU") && !code.contains("Fenwick") && !code.contains("snippets.h"),
        "{code}"
    );
    assert!(ws.0.join("snippets/snippets.h").is_file());

    // An operator the names miss: the trimmed file does not compile, so everything is expanded.
    std::fs::write(&main, "#include \"snippets.h\"\nusing namespace std;\nint main() { cout << pair<int, int>(1, 2) << '\\n'; }\n").unwrap();
    let b = app.practice_bundle(dir.clone()).bundle.unwrap();
    assert!(b.all_snippets);
    assert!(b.code.contains("operator<<"));
}

#[test]
fn companion_receiver_ingests_posted_task_and_lists_it_as_todo() {
    use std::io::{Read, Write};
    let (_data, ws, app) = practice_app("companion");
    // Pick a free port, then enable the receiver on it.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut settings = app.practice_settings().settings.unwrap().config;
    settings.companion_enabled = true;
    settings.companion_ports = vec![u32::from(port)];
    assert!(app.set_practice_settings(settings.clone()).ok);
    let status = app.companion_sync();
    assert!(status.running, "{status:?}");

    let body = serde_json::json!({
        "name": "A. Two Sums",
        "group": "Codeforces Round 999",
        "url": "https://codeforces.com/contest/1999/problem/A",
        "timeLimit": 1000,
        "memoryLimit": 256,
        "tests": [{"input": "1 2\n", "output": "3\n"}],
    })
    .to_string();
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    )
    .unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");

    match app
        .state
        .services
        .companion
        .next_event(Duration::from_secs(5))
    {
        Some(crate::companion::CompanionEvent::Received {
            problems, batch, ..
        }) => {
            assert!(!batch);
            assert_eq!(problems[0].rel_path, "cf/1999/A");
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(ws.0.join("practice/cf/1999/A/samples/01.in").is_file());
    let view = app.training_practice().view.unwrap();
    assert!(
        view.loose.iter().any(|it| it.key == "codeforces:1999a"),
        "{view:?}"
    );

    // Disabling stops it.
    settings.companion_enabled = false;
    assert!(app.set_practice_settings(settings).ok);
    assert!(!app.companion_sync().running);
}

#[test]
fn practice_template_file_drives_new_main_cpp_and_resets() {
    let (data, _ws, app) = practice_app("bench-template");
    let tpl = data.0.join("practice/template.cpp");
    std::fs::create_dir_all(tpl.parent().unwrap()).unwrap();
    std::fs::write(&tpl, "// {{title}} from my template\n").unwrap();
    let settings = app.practice_settings().settings.unwrap();
    assert!(settings.custom_template);
    let opened = app
        .practice_open(crate::PracticeOpenRequestJs {
            target: "luogu:P1001".into(),
            title: Some("A+B".into()),
            url: None,
        })
        .detail
        .unwrap();
    assert_eq!(opened.source.unwrap().text, "// A+B from my template\n");
    let reset = app.practice_template_reset().settings.unwrap();
    assert!(!reset.custom_template);
    assert!(!tpl.exists());
}

#[test]
fn workspace_vp_lifecycle_read_only_and_legacy_migration() {
    let ws_dir = TempDir::new("ws_vp_life");
    let data = TempDir::new("data_vp_life");
    xcpc_storage::init_training_workspace(&ws_dir.0, None).unwrap();

    let srk_json = r#"{
        "type": "general",
        "version": "0.3.14",
        "contest": {
            "title": { "text": "Demo Regional" },
            "startAt": "2025-11-01T09:00:00+08:00",
            "duration": [5, "h"],
            "frozenDuration": [1, "h"]
        },
        "problems": [{ "alias": "A" }, { "alias": "B" }],
        "rows": [
            {
                "user": { "id": "t1", "name": { "text": "RealTeam" }, "official": true },
                "score": { "value": 1, "time": [20, "min"] },
                "statuses": [
                    { "result": "AC", "tries": 1, "time": [20, "min"] },
                    { "result": null, "tries": 0 }
                ]
            }
        ]
    }"#;
    let srk_path = data.0.join("demo.srk.json");
    std::fs::write(&srk_path, srk_json).unwrap();

    let info_db_path = data.0.join(xcpc_info::DB_FILENAME);
    let contest_id = {
        let svc = xcpc_info::InfoService::open(&info_db_path).unwrap();
        svc.import_local_board(&srk_path).unwrap().id
    };

    // Without an open workspace, VP reads and writes return `no_workspace`.
    let app = crate::AppController::new(Some(data.0.display().to_string()));
    app.close_workspace();
    let no_ws_list = app.info_list_vp_sessions(None, None);
    assert!(!no_ws_list.ok);
    assert_eq!(no_ws_list.code.as_deref(), Some("no_workspace"));
    let no_ws_start = app.info_start_vp(crate::VpStartInputJs {
        contest_id: contest_id.clone(),
        team_name: "NoWsTeam".to_owned(),
        apply_freeze: Some(false),
        ..Default::default()
    });
    assert!(!no_ws_start.ok);
    assert_eq!(no_ws_start.code.as_deref(), Some("no_workspace"));

    // Open the writable workspace and run the full workspace JSON VP lifecycle.
    assert!(
        app.open_workspace(ws_dir.0.display().to_string(), false)
            .error
            .is_none()
    );

    let started_res = app.info_start_vp(crate::VpStartInputJs {
        contest_id: contest_id.clone(),
        team_name: "FreshTeam".to_owned(),
        apply_freeze: Some(false),
        ..Default::default()
    });
    assert!(
        started_res.ok,
        "info_start_vp error: {:?}",
        started_res.error
    );
    let new_id = started_res.session.expect("started VP session").id;
    assert!(
        ws_dir
            .0
            .join(format!("training/vp/{new_id}.json"))
            .is_file()
    );

    // Notes linked to workspace JSON VP sessions resolve labels, contest filters, link counts,
    // and `@` link picker candidates.
    let saved_note = app.notes_write(crate::NoteWriteRequestJs {
        body: "Post-VP review note".to_owned(),
        links: Some(crate::NoteLinksJs {
            vps: vec![new_id.clone()],
            ..Default::default()
        }),
        ..Default::default()
    });
    assert!(saved_note.ok, "notes_write error: {:?}", saved_note.error);
    let note_id = saved_note.note.expect("saved note").id;

    let by_contest = app.notes_list(Some(crate::NotesListRequestJs {
        link: Some(format!("contest:{contest_id}")),
        ..Default::default()
    }));
    assert!(by_contest.ok, "notes_list error: {:?}", by_contest.error);
    let by_contest_data = by_contest.data.expect("notes_list data");
    assert_eq!(by_contest_data.notes.len(), 1);
    assert_eq!(by_contest_data.notes[0].id, note_id);
    assert_eq!(
        by_contest_data
            .labels
            .get(&format!("vps:{new_id}"))
            .and_then(|l| l.contest_id.as_deref()),
        Some(contest_id.as_str())
    );
    assert_eq!(
        by_contest_data
            .labels
            .get(&format!("contest:{contest_id}"))
            .and_then(|l| l.session_id.as_deref()),
        Some(new_id.as_str())
    );

    let counts = app.notes_link_counts();
    assert!(counts.ok, "notes_link_counts error: {:?}", counts.error);
    assert_eq!(
        counts.counts.get(&format!("contest:{contest_id}")),
        Some(&1)
    );
    assert_eq!(counts.counts.get(&format!("vps:{new_id}")), Some(&1));

    let candidates = app.notes_link_candidates("".to_owned());
    assert!(
        candidates.ok,
        "notes_link_candidates error: {:?}",
        candidates.error
    );
    let vp_group = candidates
        .groups
        .iter()
        .find(|g| g.kind == "vps")
        .expect("vps group present");
    assert!(vp_group.items.iter().any(|item| item.target == new_id));

    let run_res = app.info_add_vp_run(
        new_id.clone(),
        crate::VpAddRunInputJs {
            problem_index: Some(0),
            timestamp_seconds: 300.0,
            status: "AC".to_owned(),
            ..Default::default()
        },
    );
    assert!(run_res.ok, "info_add_vp_run error: {:?}", run_res.error);
    let run_id = run_res.run.expect("added VP run").id;
    let elapsed_res = app.info_update_vp_elapsed(new_id.clone(), 600);
    assert!(
        elapsed_res.ok,
        "info_update_vp_elapsed error: {:?}",
        elapsed_res.error
    );
    assert_eq!(
        elapsed_res
            .session
            .expect("updated VP session")
            .elapsed_seconds,
        600.0
    );
    let standings_res = app.info_compute_vp_standings(new_id.clone(), None, None, None);
    assert!(
        standings_res.ok,
        "info_compute_vp_standings error: {:?}",
        standings_res.error
    );
    assert_eq!(
        standings_res
            .standings
            .expect("VP standings")
            .virtual_row
            .expect("virtual row")
            .solved,
        1
    );

    let finished_res = app.info_finish_vp(new_id.clone(), Some(18_000));
    assert!(
        finished_res.ok,
        "info_finish_vp error: {:?}",
        finished_res.error
    );
    assert_eq!(
        finished_res
            .summary
            .expect("VP finish summary")
            .session
            .solved_count,
        1
    );
    assert!(app.info_delete_vp_run(new_id.clone(), run_id).ok);
    assert!(app.info_delete_vp_session(new_id.clone()).ok);
    assert!(!ws_dir.0.join(format!("training/vp/{new_id}.json")).exists());

    // Read-only workspace rejects VP writes with `read_only`.
    let ro_app = crate::AppController::new(Some(data.0.display().to_string()));
    assert!(
        ro_app
            .open_workspace(ws_dir.0.display().to_string(), true)
            .error
            .is_none()
    );
    let ro_res = ro_app.info_start_vp(crate::VpStartInputJs {
        contest_id: contest_id.clone(),
        team_name: "Blocked".to_owned(),
        apply_freeze: Some(true),
        ..Default::default()
    });
    assert!(!ro_res.ok);
    assert_eq!(ro_res.code.as_deref(), Some("read_only"));
}

#[test]
fn workspace_profile_theme_template_and_missing_extensions() {
    let ws_dir = TempDir::new("ws_prof");
    let data = TempDir::new("data_prof");
    xcpc_storage::init_workspace(&ws_dir.0).unwrap();

    // Authoring workspace starts with profile inactive.
    let app = crate::AppController::new(Some(data.0.display().to_string()));
    assert!(
        app.open_workspace(ws_dir.0.display().to_string(), false)
            .error
            .is_none()
    );
    let st0 = app.workspace_profile_status().status.unwrap();
    assert!(!st0.active);

    // Enabling workspace profile writes `.xcpc/profile.toml` and activates write-back.
    let st1 = app.set_workspace_profile_enabled(true).status.unwrap();
    assert!(st1.active);
    assert!(st1.has_profile_file);
    assert!(ws_dir.0.join(".xcpc/profile.toml").is_file());

    // Layered theme: global -> profile.toml theme_preset -> workspace .xcpc/theme.toml.
    crate::set_theme_preset(Some(&data.0), "sage-green").unwrap();
    app.set_theme_preset("indigo-dusk").unwrap();
    let t1 = app.load_theme_overrides();
    assert_eq!(t1.preset.as_deref(), Some("indigo-dusk"));

    std::fs::write(
        ws_dir.0.join(".xcpc/theme.toml"),
        "preset = \"amber-glow\"\n[radius]\nbase = 12\n",
    )
    .unwrap();
    let t2 = app.load_theme_overrides();
    assert_eq!(t2.preset.as_deref(), Some("amber-glow"));
    assert_eq!(t2.radius, Some(12.0));

    // Missing extensions diff ignores built-ins and reports missing external plugins/repos.
    std::fs::write(
        ws_dir.0.join(".xcpc/profile.toml"),
        r#"schema_version = 1

[extensions]
[[extensions.repos]]
name = "Custom Repo"
url = "https://example.com/custom-index.json"

[[extensions.plugins]]
id = "codeforces"
enabled = true

[[extensions.plugins]]
id = "atcoder"
enabled = true

[[extensions.plugins]]
id = "xcpc-official"
enabled = true

[[extensions.plugins]]
id = "luogu"
enabled = true
"#,
    )
    .unwrap();
    let diff = app.workspace_missing_extensions().data.unwrap();
    assert!(diff.active);
    assert_eq!(diff.missing_repos.len(), 1);
    assert_eq!(diff.missing_plugins.len(), 1);
    assert_eq!(diff.missing_plugins[0].id, "luogu");

    // 3-tier practice/template.cpp resolution in practice_settings & reset.
    let ws_tpl = ws_dir.0.join("practice/template.cpp");
    std::fs::create_dir_all(ws_tpl.parent().unwrap()).unwrap();
    std::fs::write(&ws_tpl, "// ws cpp template\n").unwrap();
    let ps = app.practice_settings().settings.unwrap();
    assert!(ps.custom_template);
    assert_eq!(ps.template_scope, "workspace");
    assert_eq!(ps.config.skeleton_default, "// ws cpp template\n");
    let after_reset = app.practice_template_reset().settings.unwrap();
    assert_eq!(after_reset.template_scope, "builtin");
    assert!(!ws_tpl.exists());

    // Disabling stops write-back without deleting `.xcpc/profile.toml`.
    let st2 = app.set_workspace_profile_enabled(false).status.unwrap();
    assert!(!st2.active);
    assert!(ws_dir.0.join(".xcpc/profile.toml").is_file());
}

#[test]
fn practice_read_source_sandbox_and_128kib_cap() {
    let ws_dir = TempDir::new("ws_read_src");
    let data = TempDir::new("data_read_src");
    xcpc_storage::init_training_workspace(&ws_dir.0, None).unwrap();
    let app = crate::AppController::new(Some(data.0.display().to_string()));
    assert!(
        app.open_workspace(ws_dir.0.display().to_string(), false)
            .error
            .is_none()
    );

    let created = app.practice_new("demo".into()).data.unwrap();
    let prob_dir = created.dir;

    // Normal small source file
    let res = app.practice_read_source(prob_dir.clone()).preview.unwrap();
    assert!(res.exists);
    assert_eq!(res.file_name, "main.cpp");
    assert!(!res.truncated);
    assert!(res.total_lines > 0);

    // Oversized > 128 KiB UTF-8 file with multi-byte characters is safely truncated on char boundary.
    let big_line = "// 中文测试行 0123456789abcdef\n";
    let repeated = big_line.repeat(6000);
    assert!(repeated.len() > 128 * 1024);
    std::fs::write(std::path::Path::new(&prob_dir).join("main.cpp"), &repeated).unwrap();
    let capped = app.practice_read_source(prob_dir.clone()).preview.unwrap();
    assert!(capped.exists);
    assert!(capped.truncated);
    assert_eq!(capped.total_lines, 6000);
    assert!(capped.code.len() <= 128 * 1024);

    // Missing source file returns exists = false cleanly.
    std::fs::remove_file(std::path::Path::new(&prob_dir).join("main.cpp")).unwrap();
    let missing = app.practice_read_source(prob_dir).preview.unwrap();
    assert!(!missing.exists);
    assert_eq!(missing.total_lines, 0);

    // Outside practice root is rejected.
    let outside = app.practice_read_source(ws_dir.0.display().to_string());
    assert!(!outside.ok);
}

#[test]
fn read_workspace_asset_loads_images_with_dimensions_and_enforces_sandbox_and_size_cap() {
    let data = TempDir::new("xcpc-app-ws-asset-data");
    let ws_dir = TempDir::new("xcpc-app-ws-asset");
    let outside_dir = TempDir::new("xcpc-app-ws-asset-outside");
    let app = crate::AppController::new(Some(data.0.display().to_string()));

    // Before opening a workspace, returns no_workspace error.
    let no_ws = app.read_workspace_asset("problems/a/assets/example.png".into());
    assert!(!no_ws.ok);
    assert_eq!(no_ws.code.as_deref(), Some("no_workspace"));

    // Create a minimal workspace with a PNG and an SVG under problems/a/assets/.
    std::fs::write(ws_dir.0.join(xcpc_storage::WORKSPACE_FILE), "version = 1\n").unwrap();
    let assets_dir = ws_dir.0.join("problems/a/assets");
    std::fs::create_dir_all(&assets_dir).unwrap();

    // Valid 1x1 PNG
    let png_bytes: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00,
    ];
    std::fs::write(assets_dir.join("example.png"), png_bytes).unwrap();

    // Valid SVG with explicit width/height
    let svg_bytes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180" viewBox="0 0 320 180"><rect width="320" height="180" fill="red"/></svg>"#;
    std::fs::write(assets_dir.join("diagram.svg"), svg_bytes).unwrap();

    assert!(
        app.open_workspace(ws_dir.0.display().to_string(), false)
            .error
            .is_none()
    );

    // PNG loads with accurate dimensions and base64 payload (also tolerates ./ and backslashes).
    let png_res = app.read_workspace_asset("./problems\\a\\assets\\example.png".into());
    assert!(png_res.ok, "png asset error: {:?}", png_res.error);
    let png_asset = png_res.asset.expect("png asset");
    assert_eq!(png_asset.mime_type, "image/png");
    assert_eq!(png_asset.width, Some(3));
    assert_eq!(png_asset.height, Some(2));
    use base64::Engine as _;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&png_asset.base64)
        .unwrap();
    assert_eq!(decoded, png_bytes);

    // SVG loads with accurate dimensions and image/svg+xml MIME type.
    let svg_res = app.read_workspace_asset("problems/a/assets/diagram.svg".into());
    assert!(svg_res.ok, "svg asset error: {:?}", svg_res.error);
    let svg_asset = svg_res.asset.expect("svg asset");
    assert_eq!(svg_asset.mime_type, "image/svg+xml");
    assert_eq!(svg_asset.width, Some(320));
    assert_eq!(svg_asset.height, Some(180));

    // Missing file returns not_found.
    let missing = app.read_workspace_asset("problems/a/assets/missing.png".into());
    assert!(!missing.ok);
    assert_eq!(missing.code.as_deref(), Some("not_found"));

    // Path traversal & absolute paths are rejected.
    let traversal = app.read_workspace_asset("problems/a/../../outside.png".into());
    assert!(!traversal.ok);
    let abs = app.read_workspace_asset("/etc/passwd".into());
    assert!(!abs.ok);
    let empty = app.read_workspace_asset("   ".into());
    assert!(!empty.ok);

    // Symlink escaping workspace is rejected.
    #[cfg(unix)]
    {
        let secret = outside_dir.0.join("secret.png");
        std::fs::write(&secret, png_bytes).unwrap();
        let link = assets_dir.join("escape.png");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let escaped = app.read_workspace_asset("problems/a/assets/escape.png".into());
        assert!(!escaped.ok);
    }

    // Oversized (> 16 MiB) asset is rejected with too_large.
    let huge = assets_dir.join("huge.png");
    let huge_file = std::fs::File::create(&huge).unwrap();
    huge_file.set_len(16 * 1024 * 1024 + 1).unwrap();
    let too_big = app.read_workspace_asset("problems/a/assets/huge.png".into());
    assert!(!too_big.ok);
    assert_eq!(too_big.code.as_deref(), Some("too_large"));
}

#[test]
fn package_attachments_app_crud_roundtrip() {
    let dir = TempDir::new("app-attachments");
    let ws = xcpc_storage::init_workspace(&dir.0).unwrap();
    ws.create_problem("att", "Attachment Problem").unwrap();
    ws.write("problems/att/attachments/inter.cpp", b"// inter\n")
        .unwrap();

    let app = Preview::new(None);
    assert!(
        app.open_workspace(dir.0.display().to_string(), false)
            .error
            .is_none()
    );

    // Add by relative path
    let r1 = app.add_package_attachment(
        "att".into(),
        "attachments/inter.cpp".into(),
        Some("local_inter.cpp".into()),
    );
    assert!(r1.ok, "{:?}", r1.error);

    // Import from external path
    let ext = dir.0.join("ext_tool.py");
    std::fs::write(&ext, b"print(42)\n").unwrap();
    let r2 = app.import_package_attachment("att".into(), ext.display().to_string(), None);
    assert!(r2.ok, "{:?}", r2.error);

    // Inspect exposes both attachments
    let insp_res = app.inspect_package("att".into(), None);
    assert!(insp_res.ok, "{:?}", insp_res.error);
    let insp: serde_json::Value = serde_json::from_str(&insp_res.inspection_json).unwrap();
    let list = insp["attachments"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["export_name"], "local_inter.cpp");
    assert_eq!(list[0]["exists"], true);
    assert_eq!(list[1]["export_name"], "ext_tool.py");
    assert_eq!(list[1]["exists"], true);

    // Rename & remove
    assert!(
        app.update_package_attachment_name("att".into(), 1, Some("tool.py".into()))
            .ok
    );
    let insp2: serde_json::Value =
        serde_json::from_str(&app.inspect_package("att".into(), None).inspection_json).unwrap();
    assert_eq!(insp2["attachments"][1]["export_name"], "tool.py");

    assert!(app.remove_package_attachment("att".into(), 0).ok);
    let insp3: serde_json::Value =
        serde_json::from_str(&app.inspect_package("att".into(), None).inspection_json).unwrap();
    assert_eq!(insp3["attachments"].as_array().unwrap().len(), 1);
}

#[test]
fn compiler_mutex_released_during_rasterization_export_and_snapshot() {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Barrier};
    use std::time::Instant;

    let dir = TempDir::new("contention_regression");
    fn copy_dir_all(src: &std::path::Path, dst: &std::path::Path) {
        std::fs::create_dir_all(dst).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let ty = entry.file_type().unwrap();
            let to = dst.join(entry.file_name());
            if ty.is_dir() {
                copy_dir_all(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    copy_dir_all(std::path::Path::new(&Preview::fixture()), &dir.0);

    let data_dir = TempDir::new("contention_regression_data");
    let preview = Preview::new(Some(data_dir.0.display().to_string()));
    let info = preview.open_workspace(dir.0.display().to_string(), false);
    assert!(info.error.is_none(), "open error: {:?}", info.error);

    let req = contest_request("", "");
    let latest = Arc::new(AtomicU64::new(1));
    let token = CancelToken {
        generation: 1,
        latest: &latest,
    };

    // Warm compile once so `cached` is populated (5-page contest).
    let warm = preview.state.run(&req, 0.9, &[page_view(0)], token);
    assert!(warm.error.is_none(), "warm error: {:?}", warm.error);
    assert_eq!(warm.pages.len(), 5);

    let meta_json = format!(
        r#"{{"workspace":{:?},"target":"contest","id":"contest-zh","book":"statements","zoom":1.0,"scrollY":0.0}}"#,
        info.root
    );

    xcpc_trace::clear_all();
    xcpc_trace::start();

    let state = Arc::clone(&preview.state);
    let done = Arc::new(AtomicBool::new(false));
    let barrier = Arc::new(Barrier::new(5));

    // Probe thread: continuously checks `compiler.try_lock()` while rasterization,
    // prewarm, PDF export, and cold-start snapshot I/O run concurrently.
    let st_probe = Arc::clone(&state);
    let done_probe = Arc::clone(&done);
    let b_probe = Arc::clone(&barrier);
    let t_probe = std::thread::spawn(move || {
        let mut acquired = 0u64;
        let mut contended = 0u64;
        b_probe.wait();
        while !done_probe.load(Ordering::Acquire) {
            if let Ok(_guard) = st_probe.render.compiler.try_lock() {
                acquired += 1;
            } else {
                contended += 1;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        (acquired, contended)
    });

    // Background thread 1: prewarm pages 1..=4 at base scale.
    let st_prewarm = Arc::clone(&state);
    let b_prewarm = Arc::clone(&barrier);
    let lat_prewarm = Arc::clone(&latest);
    let t_prewarm = std::thread::spawn(move || {
        let tok = CancelToken {
            generation: 1,
            latest: &lat_prewarm,
        };
        b_prewarm.wait();
        let t0 = Instant::now();
        let count = st_prewarm.prewarm_neighbors(1.5, &[1, 2, 3, 4], tok);
        (count, t0.elapsed().as_secs_f64() * 1000.0)
    });

    // Background thread 2: export PDF from cached compile.
    let st_export = Arc::clone(&state);
    let b_export = Arc::clone(&barrier);
    let req_export = req.clone();
    let t_export = std::thread::spawn(move || {
        b_export.wait();
        let t0 = Instant::now();
        let f = st_export.export(&req_export);
        (f.error, t0.elapsed().as_secs_f64() * 1000.0)
    });

    // Background thread 3: cold-start snapshot rendering + PNG encoding + disk writes.
    let st_snap = Arc::clone(&state);
    let b_snap = Arc::clone(&barrier);
    let meta_snap = meta_json.clone();
    let t_snap = std::thread::spawn(move || {
        b_snap.wait();
        let t0 = Instant::now();
        let mut ok = false;
        for attempt in 0..5 {
            if st_snap.save_cold_start_snapshot(&meta_snap, &[0, 1], 1.5) {
                ok = true;
                break;
            }
            if attempt + 1 < 5 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        (ok, t0.elapsed().as_secs_f64() * 1000.0)
    });

    // Foreground thread: interactive State::run on page 2 while prewarm, export, and snapshot run.
    barrier.wait();
    std::thread::sleep(Duration::from_millis(5));
    let t_run_start = Instant::now();
    let run_res = state.run(&req, 1.25, &[page_view(2)], token);
    let run_wall_ms = t_run_start.elapsed().as_secs_f64() * 1000.0;
    assert!(run_res.error.is_none(), "run error: {:?}", run_res.error);
    assert_eq!(run_res.compile_ms, 0.0);
    assert_eq!(run_res.pages.len(), 5);
    assert!(!run_res.pages[2].layers.is_empty());

    let (prewarm_count, prewarm_ms) = t_prewarm.join().unwrap();
    let (export_err, export_ms) = t_export.join().unwrap();
    let (snap_ok, snap_ms) = t_snap.join().unwrap();
    done.store(true, Ordering::Release);
    let (probe_acquired, probe_contended) = t_probe.join().unwrap();

    assert!(export_err.is_none(), "export error: {:?}", export_err);
    assert!(
        snap_ok,
        "save_cold_start_snapshot should succeed without skipping during post-compile work"
    );
    assert!(
        probe_acquired > 0 && probe_acquired > probe_contended,
        "compiler lock should stay unlocked during post-compile work: acquired={probe_acquired} contended={probe_contended}"
    );

    let delta = xcpc_trace::poll_delta(0, 0, 1000, 100);
    xcpc_trace::stop();

    println!(
        "[CONTENTION] run_wall_ms={run_wall_ms:.2} compile_ms={:.2} render_ms={:.2} | prewarm_ms={prewarm_ms:.2} (pages={prewarm_count}) | export_ms={export_ms:.2} | snap_ms={snap_ms:.2} | probe_acquired={probe_acquired} probe_contended={probe_contended}",
        run_res.compile_ms, run_res.render_ms
    );
    for ev in &delta.events {
        if matches!(
            ev.name.as_str(),
            "preview_request" | "rasterize_cached" | "prewarm_neighbors"
        ) {
            println!(
                "[TRACE] name={} dur_ms={:.2} args={:?}",
                ev.name,
                ev.dur_us.unwrap_or(0.0) / 1000.0,
                ev.args
            );
        }
    }
}

#[test]
fn global_compile_defaults_persist_and_survive_stale_save_prefs() {
    let data = TempDir::new("compile-defaults-prefs");
    let state = crate::State::new(Some(data.0.clone()));

    // Invalid flag input is rejected without mutating prefs.
    let bad = state.set_compile_defaults(Some("c++23".into()), false, "-Wall; rm -rf /".into());
    assert!(!bad.ok);
    assert_eq!(bad.code.as_deref(), Some("invalid_compile_flags"));
    assert_eq!(state.load_prefs().default_cpp_std, None);
    assert!(state.load_prefs().define_local);

    // Valid global compile defaults persist cleanly.
    let saved = state.set_compile_defaults(
        Some("c++23".into()),
        false,
        "  -Wall -Wextra   -Wshadow ".into(),
    );
    assert!(saved.ok, "set_compile_defaults failed: {:?}", saved.error);

    // A stale frontend save_prefs snapshot must not overwrite global compile defaults.
    let stale = AppPrefsJs {
        split_ratio: 0.65,
        default_cpp_std: None,
        define_local: true,
        extra_compile_flags: Vec::new(),
        ..AppPrefsJs::default()
    };
    state.save_prefs(stale);

    let after_stale = state.load_prefs();
    assert_eq!(after_stale.default_cpp_std.as_deref(), Some("c++23"));
    assert!(!after_stale.define_local);
    assert_eq!(
        after_stale.extra_compile_flags,
        vec!["-Wall", "-Wextra", "-Wshadow"]
    );

    // Survives app restart (reloading from prefs.json).
    let reloaded = crate::State::new(Some(data.0.clone()));
    let loaded = reloaded.load_prefs();
    assert_eq!(loaded.default_cpp_std.as_deref(), Some("c++23"));
    assert!(!loaded.define_local);
    assert_eq!(
        loaded.extra_compile_flags,
        vec!["-Wall", "-Wextra", "-Wshadow"]
    );
}

#[test]
fn compile_settings_precedence_cli_over_meta_over_global_over_factory() {
    use crate::prefs::{CompileCliOverrides, CompileDefaults, resolve_compile_settings};
    use xcpc_judge::CppStd;

    // 1. Factory defaults
    let r0 = resolve_compile_settings(None, None, &CompileDefaults::default());
    assert_eq!(r0.std, CppStd::Cpp20);
    assert!(r0.define_local);
    assert!(r0.extra_flags.is_empty());
    assert!(r0.use_pch);

    // 2. Global defaults override factory
    let global = CompileDefaults {
        default_cpp_std: Some("c++17".into()),
        define_local: false,
        extra_compile_flags: vec!["-Wall".into()],
    };
    let r1 = resolve_compile_settings(None, None, &global);
    assert_eq!(r1.std, CppStd::Cpp17);
    assert!(!r1.define_local);
    assert_eq!(r1.extra_flags, vec!["-Wall"]);
    assert!(r1.use_pch);

    // 3. PracticeMeta overrides global
    let meta = xcpc_storage::PracticeMeta {
        cpp_std: Some("c++23".into()),
        define_local: Some(true),
        extra_flags: Some(vec!["-O0".into(), "-DDEBUG_TREE".into()]),
        use_pch: Some(false),
        ..Default::default()
    };
    let r2 = resolve_compile_settings(None, Some(&meta), &global);
    assert_eq!(r2.std, CppStd::Cpp23);
    assert!(r2.define_local);
    assert_eq!(r2.extra_flags, vec!["-O0", "-DDEBUG_TREE"]);
    assert!(!r2.use_pch);

    // 4. Explicit CLI overrides PracticeMeta
    let cli = CompileCliOverrides {
        cpp_std: Some(CppStd::Cpp20),
        no_local: true,
        extra_flags: Some(vec!["-Wshadow".into()]),
        no_pch: true,
    };
    let r3 = resolve_compile_settings(Some(&cli), Some(&meta), &global);
    assert_eq!(r3.std, CppStd::Cpp20);
    assert!(!r3.define_local);
    assert_eq!(r3.extra_flags, vec!["-Wshadow"]);
    assert!(!r3.use_pch);
}

#[test]
fn practice_meta_compile_overrides_and_env_setup_sync() {
    let (_data, ws, app) = practice_app("compile-overrides-e2e");

    // Configure global defaults and verify env_setup writes matching .clangd & compile_flags.txt.
    let res =
        app.set_compile_defaults(Some("c++23".into()), false, "-Wshadow -DGLOBAL_TEST".into());
    assert!(res.ok, "set_compile_defaults failed: {:?}", res.error);

    let setup = app.env_setup(None, Some("clangd".into()));
    assert!(setup.ok, "env_setup failed: {:?}", setup.error);
    let clangd = std::fs::read_to_string(ws.0.join(".clangd")).unwrap();
    assert!(clangd.contains("-std=c++23"), "{clangd}");
    assert!(!clangd.contains("-DLOCAL"), "{clangd}");
    assert!(clangd.contains("-Wshadow"), "{clangd}");
    assert!(clangd.contains("-DGLOBAL_TEST"), "{clangd}");

    // Open a practice problem, set per-problem overrides, reject invalid flags, then clear cleanly.
    let opened = app
        .practice_open(crate::PracticeOpenRequestJs {
            target: "cf:1999C".into(),
            title: Some("Override Test".into()),
            url: None,
        })
        .detail
        .unwrap();
    let dir = opened.dir;

    let bad_meta = app.practice_update_meta(
        dir.clone(),
        crate::PracticeMetaPatchJs {
            extra_flags_raw: xcpc_domain::Patch::Set("-Wall && echo bad".into()),
            ..Default::default()
        },
    );
    assert!(!bad_meta.ok);
    assert_eq!(bad_meta.code.as_deref(), Some("invalid_compile_flags"));

    let updated = app
        .practice_update_meta(
            dir.clone(),
            crate::PracticeMetaPatchJs {
                cpp_std: xcpc_domain::Patch::Set("c++17".into()),
                define_local: xcpc_domain::Patch::Set(true),
                use_pch: xcpc_domain::Patch::Set(false),
                extra_flags_raw: xcpc_domain::Patch::Set("-O0 -DPROB_ONLY".into()),
                ..Default::default()
            },
        )
        .meta
        .unwrap();
    assert_eq!(updated.cpp_std.as_deref(), Some("c++17"));
    assert_eq!(updated.define_local, Some(true));
    assert_eq!(updated.use_pch, Some(false));
    assert_eq!(
        updated.extra_flags.as_deref(),
        Some(&["-O0".to_owned(), "-DPROB_ONLY".to_owned()][..])
    );

    // Verify meta.toml on disk has the overrides.
    let on_disk = xcpc_storage::read_practice_meta(std::path::Path::new(&dir)).unwrap();
    assert_eq!(on_disk.cpp_std.as_deref(), Some("c++17"));
    assert_eq!(on_disk.define_local, Some(true));
    assert_eq!(on_disk.use_pch, Some(false));
    assert_eq!(
        on_disk.extra_flags.as_deref(),
        Some(&["-O0".to_owned(), "-DPROB_ONLY".to_owned()][..])
    );

    // Clear cleanly.
    let cleared = app
        .practice_update_meta(
            dir.clone(),
            crate::PracticeMetaPatchJs {
                clear_compile_overrides: Some(true),
                ..Default::default()
            },
        )
        .meta
        .unwrap();
    assert!(cleared.cpp_std.is_none());
    assert!(cleared.define_local.is_none());
    assert!(cleared.extra_flags.is_none());
    assert!(cleared.use_pch.is_none());
}

#[test]
fn desktop_snippet_status_and_strict_trd_freeze_use_cxx_override() {
    let tc = xcpc_judge::detect_toolchain(None);
    let Some(compiler_a) = tc.active else {
        return;
    };
    let wrapper_dir = TempDir::new("desktop-cxx-wrapper");
    let custom_cxx: std::path::PathBuf =
        if let Some(other) = tc.compilers.iter().find(|c| c.path != compiler_a.path) {
            std::path::PathBuf::from(&other.path)
        } else {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let p = wrapper_dir.0.join("custom-desktop-cxx");
                std::fs::write(
                    &p,
                    format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", compiler_a.path),
                )
                .unwrap();
                let mut perms = std::fs::metadata(&p).unwrap().permissions();
                perms.set_mode(0o755);
                std::fs::set_permissions(&p, perms).unwrap();
                p
            }
            #[cfg(not(unix))]
            {
                return;
            }
        };

    let data = TempDir::new("desktop-trd-cxx-data");
    let ws_dir = TempDir::new("desktop-trd-cxx-ws");
    let ws = xcpc_storage::init_workspace(&ws_dir.0).unwrap();
    let meta = xcpc_domain::SnippetMeta {
        title: "Custom Compiler Snippet".into(),
        verify: vec![xcpc_domain::SnippetVerifySpec::SelfTest {
            file: "verify.cpp".into(),
        }],
        ..Default::default()
    };
    ws.create_snippet(
        "add-one",
        &meta,
        Some("#pragma once\ninline int add_one(int x) { return x + 1; }\n"),
        None,
    )
    .unwrap();
    ws.write(
        "snippets/add-one/verify.cpp",
        b"#include <cassert>\n#include \"code.hpp\"\nint main() { assert(add_one(41) == 42); return 0; }\n",
    )
    .unwrap();
    ws.compose_trd(
        "custom-trd",
        &[xcpc_domain::TrdChapter {
            title: "Basics".into(),
            items: vec!["add-one".into()],
        }],
        None,
    )
    .unwrap();

    let state =
        crate::state::State::new_with_sources(Some(data.0.clone()), Some(&ws_dir.0), &ws_dir.0);
    let updated = state.set_cxx_override(Some(custom_cxx.display().to_string()));
    assert!(
        updated.error.is_none(),
        "set_cxx_override failed: {:?}",
        updated.error
    );

    let mut opts = state.snippet_verify_options(false);
    let cache_dir = TempDir::new("desktop-trd-cxx-cache");
    opts.cache_dir = Some(cache_dir.0.clone());
    let verified = xcpc_judge::verify_snippet(&ws, "add-one", &opts).unwrap();
    assert_eq!(verified.status, xcpc_domain::SnippetVerifyStatus::Passed);

    // All Desktop status readers must report Passed and zero preflight warnings.
    let list = state.list_snippets();
    assert!(list.ok, "list_snippets error: {:?}", list.error);
    let snip_entry = list
        .data
        .expect("list_snippets data")
        .snippets
        .into_iter()
        .find(|s| s.slug == "add-one")
        .expect("add-one in list");
    assert_eq!(snip_entry.status, "passed");

    let detail = state.load_snippet("add-one");
    assert!(detail.ok, "load_snippet error: {:?}", detail.error);
    assert_eq!(detail.data.expect("load_snippet data").status, "passed");

    let trd_detail = state.load_trd("custom-trd");
    assert!(trd_detail.ok, "load_trd error: {:?}", trd_detail.error);
    assert_eq!(trd_detail.data.expect("load_trd data").preflight.len(), 0);

    // Strict freeze must succeed with the matching cxx_override.
    let frozen = state.freeze_trd("custom-trd", true);
    assert!(
        frozen.ok,
        "strict freeze_trd with matching cxx_override should succeed, got: {:?} ({:?})",
        frozen.error, frozen.code
    );

    // Unfreeze and switch cxx_override back to default compiler -> snippet becomes Stale and blocks strict freeze.
    let unfrozen = state.unfreeze_trd("custom-trd");
    assert!(unfrozen.ok);
    let switched = state.set_cxx_override(Some(compiler_a.path.clone()));
    assert!(switched.error.is_none());

    let stale_detail = state.load_snippet("add-one");
    assert!(
        stale_detail.ok,
        "stale load_snippet error: {:?}",
        stale_detail.error
    );
    assert_eq!(stale_detail.data.expect("stale data").status, "stale");

    let blocked = state.freeze_trd("custom-trd", true);
    assert!(
        !blocked.ok,
        "strict freeze_trd must be blocked after switching cxx_override"
    );
    assert_eq!(blocked.code.as_deref(), Some("trd_freeze_blocked"));
}

#[test]
fn contest_preview_baseline_cache_skips_package_freshness_and_invalidates_on_save() {
    let (dir, app) = init_temp_preview("contest-baseline-cache");
    for (pid, title) in [("p1", "One"), ("p2", "Two"), ("p3", "Three")] {
        let pdir = dir.0.join("problems").join(pid);
        std::fs::create_dir_all(pdir.join("samples")).unwrap();
        std::fs::create_dir_all(pdir.join("solutions")).unwrap();
        std::fs::write(
            pdir.join("problem.toml"),
            format!("title = \"{title}\"\n\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n"),
        )
        .unwrap();
        std::fs::write(
            pdir.join("statement.md"),
            "## 题目描述\n\n初始题面。\n\n## 输入\n\n输入。\n\n## 输出\n\n输出。\n",
        )
        .unwrap();
        std::fs::write(pdir.join("samples/01.in"), "1\n").unwrap();
        std::fs::write(pdir.join("samples/01.ans"), "1\n").unwrap();
        std::fs::write(pdir.join("solutions/std.cpp"), "int main() { return 0; }\n").unwrap();
    }
    let cdir = dir.0.join("contests/c1");
    std::fs::create_dir_all(&cdir).unwrap();
    std::fs::write(
        cdir.join("contest.toml"),
        "name = \"Baseline Cache\"\nlanguage = \"chinese\"\n\n[[problem]]\nlabel = \"A\"\nid = \"p1\"\n\n[[problem]]\nlabel = \"B\"\nid = \"p2\"\n\n[[problem]]\nlabel = \"C\"\nid = \"p3\"\n",
    )
    .unwrap();
    let reopen = app.open_workspace(dir.0.display().to_string(), false);
    assert!(reopen.error.is_none(), "{:?}", reopen.error);

    let view = [page_view(0)];
    let latest = AtomicU64::new(1);
    let cancel = CancelToken {
        generation: 1,
        latest: &latest,
    };

    // 1. First contest preview builds the baseline (3 freshness checks, one per problem).
    let req0 = PreviewRequest {
        target: "contest".into(),
        id: "c1".into(),
        book: "statements".into(),
        path: String::new(),
        text: String::new(),
    };
    let c0 = xcpc_judge::package_freshness_call_count();
    let res0 = app.state.run(&req0, 1.5, &view, cancel);
    let c1 = xcpc_judge::package_freshness_call_count();
    assert!(res0.error.is_none(), "{:?}", res0.error);
    assert_eq!(c1 - c0, 3);

    // 2. Live unsaved edits at the same workspace revision reuse the cached baseline (0 freshness checks).
    let edited_p1 = "## 题目描述\n\n已编辑第一题。\n\n## 输入\n\n输入。\n\n## 输出\n\n输出。\n";
    let req1 = PreviewRequest {
        target: "contest".into(),
        id: "c1".into(),
        book: "statements".into(),
        path: "problems/p1/statement.md".into(),
        text: edited_p1.into(),
    };
    let res1 = app.state.run(&req1, 1.5, &view, cancel);
    let c2 = xcpc_judge::package_freshness_call_count();
    assert!(res1.error.is_none(), "{:?}", res1.error);
    assert_eq!(c2 - c1, 0, "live edit must skip package freshness hashing");

    // 3. Saving p1 to disk preserves the compiled preview snapshot, but invalidates the
    //    contest baseline so a subsequent edit to p2 picks up p1's saved text and re-runs
    //    package freshness checks cleanly.
    let saved = app.save("problems/p1/statement.md".into(), edited_p1.into(), None);
    assert!(saved.ok, "{:?}", saved.error);

    let req2 = PreviewRequest {
        target: "contest".into(),
        id: "c1".into(),
        book: "statements".into(),
        path: "problems/p2/statement.md".into(),
        text: "## 题目描述\n\n已编辑第二题。\n\n## 输入\n\n输入。\n\n## 输出\n\n输出。\n".into(),
    };
    let res2 = app.state.run(&req2, 1.5, &view, cancel);
    let c3 = xcpc_judge::package_freshness_call_count();
    assert!(res2.error.is_none(), "{:?}", res2.error);
    assert_eq!(
        c3 - c2,
        3,
        "disk save must invalidate contest baseline and re-run package freshness checks"
    );

    // Confirm p1's saved edit is present in the newly compiled contest document alongside p2's edit.
    let compiler = app.state.render.compiler.lock().unwrap();
    let doc_src = &compiler.cached.as_ref().unwrap().doc.source;
    assert!(doc_src.contains("已编辑第一题"));
    assert!(doc_src.contains("已编辑第二题"));
}

#[test]
fn workspace_transition_token_prevents_stale_install_and_close_overwrites() {
    let data = TempDir::new("ws-transition-token-data");
    let ws_a_dir = TempDir::new("ws-transition-token-a");
    let ws_b_dir = TempDir::new("ws-transition-token-b");
    let ws_a = xcpc_storage::init_workspace_with_template(&ws_a_dir.0, None).unwrap();
    let ws_b = xcpc_storage::init_workspace_with_template(&ws_b_dir.0, None).unwrap();
    let root_a = ws_a.root().to_path_buf();
    let root_b = ws_b.root().to_path_buf();

    let app = Preview::new(Some(data.0.display().to_string()));

    // Allocate token 1 (ws_a) then token 2 (ws_b) before either installs.
    let token_a = app.state.begin_workspace_transition();
    let token_b = app.state.begin_workspace_transition();
    assert!(token_b > token_a);

    // Token 2 (ws_b) installs first.
    let old_b = app.state.install_workspace_with_token(ws_b, token_b);
    drop(old_b);
    assert_eq!(
        app.state.workspace_root().as_deref(),
        Some(root_b.as_path())
    );
    let session_b = app.state.watch_session().expect("ws_b watch session");

    // Stale token 1 (ws_a) arrives late: must NOT overwrite ws_b or its watch session,
    // and must return None (dropping any newly created watcher cleanly outside the lock).
    let old_a = app.state.install_workspace_with_token(ws_a, token_a);
    assert!(
        old_a.is_none(),
        "stale install must not displace active watcher"
    );
    assert_eq!(
        app.state.workspace_root().as_deref(),
        Some(root_b.as_path())
    );
    let session_after_stale = app
        .state
        .watch_session()
        .expect("ws_b watch session preserved");
    assert_eq!(session_after_stale.id, session_b.id);
    assert_eq!(
        app.state.recent_workspaces().first().map(String::as_str),
        Some(root_b.to_string_lossy().as_ref())
    );

    // Stale close with token_a must NOT close ws_b.
    let stale_close = app.state.close_workspace_with_token(token_a);
    assert!(stale_close.is_none());
    assert_eq!(
        app.state.workspace_root().as_deref(),
        Some(root_b.as_path())
    );

    // Newer close with token 3 closes ws_b cleanly.
    let token_close = app.state.begin_workspace_transition();
    let closed_watcher = app.state.close_workspace_with_token(token_close);
    assert!(closed_watcher.is_some());
    drop(closed_watcher);
    assert!(app.state.workspace_root().is_none());
    assert!(app.state.watch_session().is_none());

    // Opening ws_a with a newer token 4 succeeds even after a close.
    let token_a2 = app.state.begin_workspace_transition();
    let info_a2 = Preview::open_workspace_with_token(
        &app.state,
        &app.generation,
        root_a.display().to_string(),
        false,
        token_a2,
    );
    assert!(info_a2.error.is_none());
    assert_eq!(
        app.state.workspace_root().as_deref(),
        Some(root_a.as_path())
    );
}

#[test]
fn concurrent_workspace_transitions_always_converge_to_latest_token() {
    use std::sync::Arc;
    let data = TempDir::new("ws-transition-race-data");
    let ws_a_dir = TempDir::new("ws-transition-race-a");
    let ws_b_dir = TempDir::new("ws-transition-race-b");
    let ws_a = xcpc_storage::init_workspace_with_template(&ws_a_dir.0, None).unwrap();
    let ws_b = xcpc_storage::init_workspace_with_template(&ws_b_dir.0, None).unwrap();
    let root_a = ws_a.root().to_path_buf();
    let root_b = ws_b.root().to_path_buf();
    drop(ws_a);
    drop(ws_b);

    let app = Preview::new(Some(data.0.display().to_string()));

    // Run multiple overlapping open/open and open/close races across worker threads.
    for round in 0..8 {
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let token_first = app.state.begin_workspace_transition();
        let token_second = app.state.begin_workspace_transition();

        let state1 = Arc::clone(&app.state);
        let gen1 = Arc::clone(&app.generation);
        let b1 = Arc::clone(&barrier);
        let path_a = root_a.display().to_string();

        let state2 = Arc::clone(&app.state);
        let gen2 = Arc::clone(&app.generation);
        let b2 = Arc::clone(&barrier);
        let path_b = root_b.display().to_string();

        let expect_close = round % 2 == 1;
        let t1 = std::thread::spawn(move || {
            b1.wait();
            Preview::open_workspace_with_token(&state1, &gen1, path_a, false, token_first)
        });
        let t2 = std::thread::spawn(move || {
            b2.wait();
            if expect_close {
                Preview::close_workspace_with_token(&state2, &gen2, token_second)
            } else {
                Preview::open_workspace_with_token(&state2, &gen2, path_b, false, token_second)
            }
        });

        let _ = t1.join().unwrap();
        let _ = t2.join().unwrap();

        if expect_close {
            assert!(
                app.state.workspace_root().is_none(),
                "round {round}: latest close must win"
            );
            assert!(
                app.state.watch_session().is_none(),
                "round {round}: no watcher session should remain after close"
            );
        } else {
            assert_eq!(
                app.state.workspace_root().as_deref(),
                Some(root_b.as_path()),
                "round {round}: latest open (ws_b) must win"
            );
            assert!(
                app.state.watch_session().is_some(),
                "round {round}: winning open must have an active watcher session"
            );
        }
    }
}
