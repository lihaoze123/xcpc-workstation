//! Workspace lifecycle, watcher, file I/O, Cmd+K fuzzy jump, preferences, and image assets.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use xcpc_domain::{FuzzyMatchKind, check_id};
use xcpc_storage::{WatchEvent, Workspace, WorkspaceIndex, WorkspaceWatcher};

use super::export::normalize_ws_rel;
use super::render::is_overlayable_markdown_path;
use super::{PackageBuildSlot, State, WatchSession};
use crate::prefs::{mcp_config_snippet, now_epoch_secs};
use crate::types::{
    ActionResult, AppPrefsJs, AssetReferenceJs, CleanUnusedAssetsResultJs, FuzzyHitJs,
    ProblemAssetJs, SaveResult, WatchEventJs, WorkspaceAssetJs, WorkspaceAssetResultJs,
    WorkspaceContest, WorkspaceFile, WorkspaceInfo, WorkspaceItem, WorkspaceProblem,
};

impl State {
    pub fn revision(&self) -> u64 {
        self.session.revision.load(Ordering::Acquire)
    }

    /// Number of `.json.gz` disk reads performed through this `State`'s shared board cache.
    pub fn board_cache_disk_read_count(&self) -> u64 {
        self.services.board_mem_cache.disk_read_count()
    }

    pub fn ensure_plugin_watcher(
        &self,
    ) -> Option<Arc<Mutex<std::sync::mpsc::Receiver<crate::types::PluginWatchEventJs>>>> {
        let mut slot = self.services.plugin_watcher.lock().ok()?;
        if slot.is_none() {
            let dir = self.effective_data_dir().ok()?;
            *slot = crate::plugins::PluginFileWatcher::start(dir);
        }
        slot.as_ref().map(|w| w.receiver())
    }

    pub fn refresh_plugin_watcher(&self) {
        self.invalidate_difficulty_resolver();
        if let Ok(slot) = self.services.plugin_watcher.lock()
            && let Some(ref w) = *slot
        {
            w.refresh();
        }
    }

    pub fn stop_plugin_watcher(&self) {
        if let Ok(mut slot) = self.services.plugin_watcher.lock() {
            drop(slot.take());
        }
    }

    /// Snapshots the open workspace and its in-memory [`WorkspaceIndex`] in O(1) without
    /// holding `session.core` across disk or SQLite I/O.
    pub(crate) fn workspace_and_index(&self) -> (Option<Workspace>, Option<Arc<WorkspaceIndex>>) {
        let core = self.session.core.lock().unwrap();
        match core.workspace.clone() {
            Some(ws) => (Some(ws), Some(Arc::clone(&core.index))),
            None => (None, None),
        }
    }

    /// Returns a cached plugin-derived [`xcpc_sync::DifficultyResolver`] for `dir`, building it
    /// once and reusing it until invalidated by plugin reloads or mutations.
    pub(crate) fn difficulty_resolver(&self, dir: &Path) -> Arc<xcpc_sync::DifficultyResolver> {
        if let Ok(guard) = self.services.difficulty_resolver.lock()
            && let Some((cached_dir, resolver)) = guard.as_ref()
            && cached_dir == dir
        {
            return Arc::clone(resolver);
        }
        let resolver = Arc::new(xcpc_sync::DifficultyResolver::from_data_dir(dir));
        if let Ok(mut guard) = self.services.difficulty_resolver.lock() {
            *guard = Some((dir.to_path_buf(), Arc::clone(&resolver)));
        }
        resolver
    }

    /// Invalidates the cached [`xcpc_sync::DifficultyResolver`] after plugin reload/install/uninstall.
    pub(crate) fn invalidate_difficulty_resolver(&self) {
        if let Ok(mut guard) = self.services.difficulty_resolver.lock() {
            *guard = None;
        }
    }

    /// Checks out a reusable [`xcpc_sync::SyncDb`] handle for `dir` without holding the pool
    /// mutex across SQLite queries. Concurrent callers open a fresh WAL connection cleanly.
    pub(crate) fn with_sync_db<T, E>(
        &self,
        dir: &Path,
        map_open_err: impl FnOnce(xcpc_sync::SyncError) -> E,
        f: impl FnOnce(&xcpc_sync::SyncDb) -> Result<T, E>,
    ) -> Result<T, E> {
        let pooled = self.services.sync_db_pool.lock().ok().and_then(|mut slot| {
            if slot
                .as_ref()
                .is_some_and(|(cached_dir, _)| cached_dir == dir)
            {
                slot.take().map(|(_, db)| db)
            } else {
                None
            }
        });
        let db = match pooled {
            Some(db) => db,
            None => xcpc_sync::SyncDb::open(dir).map_err(map_open_err)?,
        };
        let res = f(&db);
        if let Ok(mut slot) = self.services.sync_db_pool.lock()
            && slot.is_none()
        {
            *slot = Some((dir.to_path_buf(), db));
        }
        res
    }

    pub fn workspace_root(&self) -> Option<PathBuf> {
        self.session
            .core
            .lock()
            .unwrap()
            .workspace
            .as_ref()
            .map(|w| w.root().to_path_buf())
    }

    pub fn recent_workspaces(&self) -> Vec<String> {
        self.session
            .core
            .lock()
            .unwrap()
            .prefs
            .app
            .recent_workspaces
            .clone()
    }

    /// Removes `path` from the persisted recent-workspace list without deleting any files.
    pub fn remove_recent_workspace(&self, path: &str) -> Vec<String> {
        let mut core = self.session.core.lock().unwrap();
        let next = core.prefs.remove_recent_workspace(path);
        core.prefs.persist(self.data_dir.as_deref());
        next
    }

    /// Allocates a new monotonic workspace transition token.
    ///
    /// Callers offloading workspace open/init/switch/close onto worker threads should call
    /// this on the initiating thread before spawning work so request ordering is deterministic
    /// regardless of worker thread scheduling.
    pub fn begin_workspace_transition(&self) -> u64 {
        self.session
            .transition_seq
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    /// Returns `true` if `token` is still the latest workspace transition.
    pub fn is_workspace_transition_current(&self, token: u64) -> bool {
        self.session.transition_seq.load(Ordering::Acquire) == token
    }

    /// Closes the currently open workspace, stopping background tasks and the file watcher,
    /// and returns the previous watcher to be dropped outside the mutex.
    pub fn close_workspace(&self) -> Option<WorkspaceWatcher> {
        let token = self.begin_workspace_transition();
        self.close_workspace_with_token(token)
    }

    /// Closes the currently open workspace only if `token` is still the latest transition.
    ///
    /// If a newer workspace transition has already started, skips mutating `core` and
    /// returns `None`.
    pub fn close_workspace_with_token(&self, token: u64) -> Option<WorkspaceWatcher> {
        if !self.is_workspace_transition_current(token) {
            return None;
        }
        if let Ok(mut build) = self.jobs.package_build.lock() {
            if let Some(ref flag) = build.cancel_flag {
                flag.store(true, Ordering::Relaxed);
            }
            *build = PackageBuildSlot {
                seq: build.seq.wrapping_add(1),
                ..Default::default()
            };
        }
        self.stop_batch_task();
        xcpc_trace::flush_if_env_configured();
        let (applied, old_watcher) = {
            let mut core = self.session.core.lock().unwrap();
            if !self.is_workspace_transition_current(token) {
                (false, None)
            } else {
                core.prefs.mark_workspace_closed();
                core.prefs.persist(self.data_dir.as_deref());
                core.index = Arc::new(WorkspaceIndex::default());
                core.workspace = None;
                core.workspace_profile_active = false;
                core.last_workspace_missing = false;
                core.watch_session = None;
                core.exports.clear();
                (true, core.watcher.take())
            }
        };
        if applied {
            self.invalidate_cache();
        }
        old_watcher
    }

    pub fn watch_session(&self) -> Option<WatchSession> {
        self.session.core.lock().unwrap().watch_session.clone()
    }

    /// Switches to `ws`, starting a fresh [`WorkspaceWatcher`] wired with [`SelfWriteTracker`]
    /// and scanning a fresh [`WorkspaceIndex`]. Returns the previous watcher so the caller
    /// can drop it outside `core`'s mutex. Never blocks on `compiler`.
    pub fn install_workspace(&self, ws: Workspace) -> Option<WorkspaceWatcher> {
        let token = self.begin_workspace_transition();
        self.install_workspace_with_token(ws, token)
    }

    /// Switches to `ws` only if `token` is still the latest workspace transition.
    ///
    /// If a newer transition started before `core` is updated, any newly created watcher is
    /// dropped outside `core`'s mutex and `core` is left untouched.
    pub fn install_workspace_with_token(
        &self,
        ws: Workspace,
        token: u64,
    ) -> Option<WorkspaceWatcher> {
        if !self.is_workspace_transition_current(token) {
            return None;
        }

        let (tracked_ws, new_watcher, new_session_rx) = match ws.watch_deferred() {
            Ok((tracked, watcher, rx)) => (tracked, Some(watcher), Some(rx)),
            Err(_) => (ws, None, None),
        };

        if !self.is_workspace_transition_current(token) {
            drop(new_watcher);
            drop(new_session_rx);
            return None;
        }

        let root = tracked_ws.root().to_path_buf();
        let new_index = WorkspaceIndex::scan(&tracked_ws).unwrap_or_default();

        if !self.is_workspace_transition_current(token) {
            drop(new_watcher);
            drop(new_session_rx);
            return None;
        }

        if let Ok(mut build) = self.jobs.package_build.lock() {
            if let Some(ref flag) = build.cancel_flag {
                flag.store(true, Ordering::Relaxed);
            }
            *build = PackageBuildSlot {
                seq: build.seq.wrapping_add(1),
                ..Default::default()
            };
        }
        self.stop_batch_task();
        xcpc_trace::flush_if_env_configured();

        let install_result = {
            let mut core = self.session.core.lock().unwrap();
            if !self.is_workspace_transition_current(token) {
                Err((new_watcher, new_session_rx))
            } else {
                let new_session = new_session_rx.map(|rx| {
                    core.watch_seq = core.watch_seq.wrapping_add(1);
                    WatchSession {
                        id: core.watch_seq,
                        rx: Arc::new(Mutex::new(rx)),
                    }
                });
                core.prefs.remember_workspace(&root);
                core.prefs.persist(self.data_dir.as_deref());
                core.index = Arc::new(new_index);
                let installed_ws = tracked_ws.clone();
                core.workspace = Some(tracked_ws);
                core.last_workspace_missing = false;
                core.watch_session = new_session;
                core.exports.clear();
                let prev = std::mem::replace(&mut core.watcher, new_watcher);
                Ok((prev, installed_ws))
            }
        };

        let (old_watcher, installed_ws) = match install_result {
            Ok(installed) => installed,
            Err((stale_watcher, stale_rx)) => {
                drop(stale_watcher);
                drop(stale_rx);
                return None;
            }
        };

        if self.is_workspace_transition_current(token) {
            self.sync_workspace_on_open(&installed_ws);
        }
        self.invalidate_cache();
        old_watcher
    }

    /// Stops the active watcher (if any) and returns it to be dropped outside the lock.
    pub fn stop_watcher(&self) -> Option<WorkspaceWatcher> {
        let mut core = self.session.core.lock().ok()?;
        core.watch_session = None;
        core.watcher.take()
    }

    /// Applies an external [`WatchEvent`] if it still belongs to `session_id`: updates
    /// [`WorkspaceIndex`] incrementally (or rescans on overflow) and invalidates the
    /// compiled cache. Never blocks on `compiler`.
    pub fn apply_watch_event(&self, session_id: u64, event: WatchEvent) -> WatchEventJs {
        let out = match event {
            WatchEvent::Changed(paths) => {
                let mut core = self.session.core.lock().unwrap();
                if core
                    .watch_session
                    .as_ref()
                    .is_none_or(|s| s.id != session_id)
                {
                    return WatchEventJs {
                        kind: "closed".into(),
                        paths: Vec::new(),
                    };
                }
                let Some(ws) = core.workspace.clone() else {
                    return WatchEventJs {
                        kind: "closed".into(),
                        paths: Vec::new(),
                    };
                };
                for p in &paths {
                    let _ = core.index_mut().refresh_path(&ws, p);
                }
                WatchEventJs {
                    kind: "changed".into(),
                    paths,
                }
            }
            WatchEvent::Rescan => {
                let ws = {
                    let core = self.session.core.lock().unwrap();
                    if core
                        .watch_session
                        .as_ref()
                        .is_none_or(|s| s.id != session_id)
                    {
                        return WatchEventJs {
                            kind: "closed".into(),
                            paths: Vec::new(),
                        };
                    }
                    let Some(ws) = core.workspace.clone() else {
                        return WatchEventJs {
                            kind: "closed".into(),
                            paths: Vec::new(),
                        };
                    };
                    ws
                };
                let scanned = WorkspaceIndex::scan(&ws).ok();
                {
                    let mut core = self.session.core.lock().unwrap();
                    if core
                        .watch_session
                        .as_ref()
                        .is_none_or(|s| s.id != session_id)
                    {
                        return WatchEventJs {
                            kind: "closed".into(),
                            paths: Vec::new(),
                        };
                    }
                    if let Some(idx) = scanned
                        && core
                            .workspace
                            .as_ref()
                            .is_some_and(|cur| cur.root() == ws.root())
                    {
                        core.index = Arc::new(idx);
                    }
                }
                WatchEventJs {
                    kind: "rescan".into(),
                    paths: Vec::new(),
                }
            }
        };
        self.invalidate_cache();
        out
    }

    // ---- Workspace info & file I/O -----------------------------------------------------

    pub fn info(&self) -> WorkspaceInfo {
        let _span = xcpc_trace::span("desktop", "state_info");
        let core = self.session.core.lock().unwrap();
        let Some(ws) = core.workspace.as_ref() else {
            return WorkspaceInfo {
                last_workspace_missing: core.last_workspace_missing,
                ..Default::default()
            };
        };
        let mut info = WorkspaceInfo {
            root: ws.root().display().to_string(),
            read_only: ws.is_read_only(),
            last_workspace_missing: false,
            ..Default::default()
        };
        for p in core.index.problems() {
            info.problems.push(WorkspaceProblem {
                statement: p
                    .statement_path
                    .clone()
                    .unwrap_or_else(|| format!("problems/{}/statement.md", p.id)),
                editorial: format!("problems/{}/editorial.md", p.id),
                id: p.id.clone(),
                title: p.title.clone(),
            });
        }
        for (id, meta) in core.index.contests() {
            let items = if meta.frozen {
                core.index
                    .contest_frozen_items(id)
                    .unwrap_or(&[])
                    .iter()
                    .map(|it| WorkspaceItem {
                        title: it.title.clone(),
                        statement: it.statement.clone(),
                        editorial: it.editorial.clone(),
                        label: it.label.clone(),
                        id: it.id.clone(),
                    })
                    .collect()
            } else {
                meta.problems
                    .iter()
                    .map(|item| {
                        let title = item.title.clone().unwrap_or_else(|| {
                            core.index
                                .problem(&item.id)
                                .map(|p| p.title.clone())
                                .unwrap_or_else(|| item.id.clone())
                        });
                        WorkspaceItem {
                            title,
                            statement: core.index.statement_path_for(&item.id, meta.language),
                            editorial: format!("problems/{}/editorial.md", item.id),
                            label: item.label.clone(),
                            id: item.id.clone(),
                        }
                    })
                    .collect()
            };
            info.contests.push(WorkspaceContest {
                id: id.to_owned(),
                name: meta.name.clone(),
                frozen: meta.frozen,
                archived: meta.archived,
                items,
            });
        }
        info
    }

    pub fn read(&self, path: String) -> WorkspaceFile {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return WorkspaceFile {
                path,
                read_only: true,
                ..Default::default()
            };
        };
        let read_only = ws.check_writable(&path).is_err();
        match ws.read_text_with_hash(&path) {
            Ok((text, hash)) => WorkspaceFile {
                path,
                text,
                hash,
                read_only,
                error: None,
            },
            Err(xcpc_storage::Error::NotFound(_)) => WorkspaceFile {
                path,
                text: String::new(),
                hash: String::new(),
                read_only,
                error: None,
            },
            Err(e) => WorkspaceFile {
                path,
                text: String::new(),
                hash: String::new(),
                read_only: true,
                error: Some(e.to_string()),
            },
        }
    }

    pub fn save(&self, path: String, text: String, expected_hash: Option<String>) -> SaveResult {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return SaveResult {
                ok: false,
                hash: String::new(),
                conflict: false,
                error: Some("no workspace open".into()),
            };
        };
        // `ws` is already wired with `SelfWriteTracker` via `Workspace::watch()`, so
        // `write_checked` records the expected hash before atomically renaming into place.
        match ws.write_checked(&path, text.as_bytes(), expected_hash.as_deref()) {
            Ok(hash) => {
                {
                    let mut core = self.session.core.lock().unwrap();
                    let _ = core.index_mut().refresh_path(&ws, &path);
                }
                // Avoid redundant recompile when `save()` flushes the exact Markdown text
                // that is already compiled in `snapshot`/`cached`.
                let rev = self.revision();
                let norm_path = normalize_ws_rel(&path);
                let preserve_cache = is_overlayable_markdown_path(&norm_path) && {
                    let snap = self.render.snapshot.lock().unwrap();
                    if let Some(s) = snap.as_ref().filter(|s| {
                        s.revision == rev
                            && normalize_ws_rel(&s.request.path) == norm_path
                            && s.request.text == text
                    }) {
                        s.matches_disk.store(true, Ordering::Release);
                        true
                    } else {
                        false
                    }
                };
                if preserve_cache {
                    self.render
                        .contest_baseline_rev
                        .fetch_add(1, Ordering::AcqRel);
                } else {
                    self.invalidate_cache();
                }
                SaveResult {
                    ok: true,
                    hash,
                    conflict: false,
                    error: None,
                }
            }
            Err(err @ xcpc_storage::Error::Conflict { .. }) => SaveResult {
                ok: false,
                hash: String::new(),
                conflict: true,
                error: Some(err.to_string()),
            },
            Err(err) => SaveResult {
                ok: false,
                hash: String::new(),
                conflict: false,
                error: Some(err.to_string()),
            },
        }
    }

    pub fn cli_status(&self) -> crate::cli_install::CliStatus {
        let mut status = crate::cli_install::detect(self.data_dir.as_deref());
        let core = self.session.core.lock().unwrap();
        if let Some(ws) = &core.workspace
            && !status.path.is_empty()
        {
            status.snippet = mcp_config_snippet(Some(ws.root()), &status.path, ws.is_read_only());
        }
        status
    }

    pub fn mcp_config_snippet(&self) -> String {
        self.cli_status().snippet
    }

    /// Resolves and validates `path` (absolute or workspace-relative) for `revealInFolder`,
    /// enforcing that the target exists and stays strictly inside the open workspace.
    pub fn resolve_reveal_path(&self, path: &str) -> Result<PathBuf, ActionResult> {
        let ws = self.session.core.lock().unwrap().workspace.clone();
        let Some(ws) = ws else {
            return Err(ActionResult::err("no_workspace", "no workspace open"));
        };
        if path.is_empty() {
            return Err(ActionResult::err("not_found", "path is empty"));
        }
        let candidate = Path::new(path);
        let resolved = if candidate.is_absolute() {
            if !candidate.exists() {
                return Err(ActionResult::err("not_found", format!("{path} not found")));
            }
            candidate.to_path_buf()
        } else {
            let p = ws.resolve(path).map_err(ActionResult::from_storage_err)?;
            if !p.exists() {
                return Err(ActionResult::err("not_found", format!("{path} not found")));
            }
            p
        };
        let canonical = xcpc_storage::canonicalize_clean(&resolved)
            .map_err(|e| ActionResult::err("io", format!("{path}: {e}")))?;
        if !canonical.starts_with(ws.root()) {
            return Err(ActionResult::err(
                "path_escape",
                format!("path {path:?} is outside the workspace"),
            ));
        }
        Ok(canonical)
    }

    // ---- Cmd+K fuzzy jump, Frecency & preferences --------------------------------------

    pub fn fuzzy_jump(&self, query: &str, active_contest: Option<&str>) -> Vec<FuzzyHitJs> {
        self.fuzzy_jump_at(query, active_contest, now_epoch_secs())
    }

    pub fn fuzzy_jump_at(
        &self,
        query: &str,
        active_contest: Option<&str>,
        now_secs: u64,
    ) -> Vec<FuzzyHitJs> {
        const LIMIT: usize = 50;
        let core = self.session.core.lock().unwrap();
        let mut hits = Vec::new();

        // Core fuzzy search over all problems and contests (without double-counting
        // in-memory index frecency; persisted Frecency from `prefs.json` is applied here).
        for hit in core.index.fuzzy_search_at(query, usize::MAX, now_secs) {
            let kind = match hit.kind {
                FuzzyMatchKind::Problem => "problem",
                FuzzyMatchKind::Contest => "contest",
            };
            let archived = matches!(hit.kind, FuzzyMatchKind::Contest)
                && core.index.contest(&hit.id).is_some_and(|c| c.archived);
            let visit_key = format!("{kind}:{}", hit.id);
            let boost = core.prefs.frecency_boost(&visit_key, now_secs);
            let last_visited_secs = core.prefs.last_visited_secs(&visit_key);
            let score = if archived {
                (hit.score + boost) * 0.5 - 100.0
            } else {
                hit.score + boost
            };
            hits.push(FuzzyHitJs {
                kind: kind.to_owned(),
                id: hit.id,
                title: hit.title,
                contest_id: None,
                label: None,
                visit_key,
                archived,
                score,
                last_visited_secs,
            });
        }

        // Contextual active-contest items (match by label `A`/`B`/…, ID, or title).
        if let Some(cid) = active_contest
            && let Some(contest) = core.index.contest(cid)
        {
            let norm_q = normalize_query(query);
            let terms: Vec<&str> = norm_q.split_whitespace().collect();
            for item in &contest.problems {
                let effective_title = item
                    .title
                    .clone()
                    .or_else(|| core.index.problem(&item.id).map(|p| p.title.clone()))
                    .unwrap_or_else(|| item.id.clone());
                let Some(base_score) =
                    score_contest_item(&terms, &norm_q, &item.label, &item.id, &effective_title)
                else {
                    continue;
                };
                let visit_key = format!("contest_item:{cid}:{}", item.label);
                let boost = core.prefs.frecency_boost(&visit_key, now_secs);
                let last_visited_secs = core.prefs.last_visited_secs(&visit_key);
                hits.push(FuzzyHitJs {
                    kind: "contest_item".to_owned(),
                    id: item.id.clone(),
                    title: effective_title,
                    contest_id: Some(cid.to_owned()),
                    label: Some(item.label.clone()),
                    visit_key,
                    archived: false,
                    score: base_score + boost,
                    last_visited_secs,
                });
            }
        }

        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| hit_kind_rank(&a.kind).cmp(&hit_kind_rank(&b.kind)))
                .then_with(|| a.label.cmp(&b.label))
                .then_with(|| a.id.cmp(&b.id))
        });
        hits.truncate(LIMIT);
        hits
    }

    pub fn record_visit(&self, key: &str) {
        let mut core = self.session.core.lock().unwrap();
        core.prefs.record_visit(key);
        core.prefs.persist(self.data_dir.as_deref());
    }

    pub fn load_prefs(&self) -> AppPrefsJs {
        let base = self.session.core.lock().unwrap().prefs.app.clone();
        if let Some(profile) = self.active_workspace_profile() {
            crate::workspace_config::merge_app_prefs_with_profile(&base, &profile)
        } else {
            base
        }
    }

    pub fn save_prefs(&self, prefs: AppPrefsJs) {
        let saved = {
            let mut core = self.session.core.lock().unwrap();
            core.prefs.apply_app_prefs(prefs);
            core.prefs.persist(self.data_dir.as_deref());
            core.prefs.app.clone()
        };
        self.write_back_workspace_appearance(&saved, None);
    }

    // ---- Native image asset import -----------------------------------------------------

    /// Pre-validates that `target` / `id` / `label` resolves to an existing writable problem
    /// (not read-only workspace, not a frozen contest, valid IDs).
    pub fn validate_image_target(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
    ) -> Result<String, String> {
        self.resolve_image_target(target, id, label)
            .map(|(_, problem_id)| problem_id)
    }

    /// Reads `src_path` and atomically imports it into `problems/<problem_id>/assets/<name>`,
    /// avoiding overwrites with `-2`, `-3`, ... suffixes. Returns `"assets/<name>"`.
    pub fn import_image_file(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
        src_path: &Path,
    ) -> Result<String, String> {
        let (ws, problem_id) = self.resolve_image_target(target, id, label)?;
        let ext = src_path
            .extension()
            .and_then(|e| e.to_str())
            .ok_or_else(|| "selected file has no extension".to_owned())?;
        let ext = normalize_image_ext(ext)?;
        let raw_stem = src_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        let stem = sanitize_asset_stem(raw_stem);
        let bytes = std::fs::read(src_path)
            .map_err(|e| format!("failed to read {}: {e}", src_path.display()))?;
        if bytes.is_empty() {
            return Err("selected image file is empty".to_owned());
        }
        self.write_unique_asset(&ws, &problem_id, &stem, &ext, &bytes)
    }

    /// Atomically writes raw image `bytes` into `problems/<problem_id>/assets/paste-YYYYMMDD-HHMMSS.<ext>`
    /// (with `-2`, `-3`, ... suffix on collision). Returns `"assets/<name>"`.
    pub fn import_image_bytes(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
        ext: &str,
        bytes: &[u8],
    ) -> Result<String, String> {
        let (ws, problem_id) = self.resolve_image_target(target, id, label)?;
        if bytes.is_empty() {
            return Err("image bytes are empty".to_owned());
        }
        let ext = if ext.trim().is_empty() {
            "png".to_owned()
        } else {
            normalize_image_ext(ext)?
        };
        let stem = paste_timestamp_stem();
        self.write_unique_asset(&ws, &problem_id, &stem, &ext, bytes)
    }

    fn resolve_image_target(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
    ) -> Result<(Workspace, String), String> {
        let ws = self
            .session
            .core
            .lock()
            .unwrap()
            .workspace
            .clone()
            .ok_or_else(|| "no workspace open".to_owned())?;
        if ws.is_read_only() {
            return Err("workspace is read-only".to_owned());
        }
        match target {
            "problem" => {
                check_id(id).map_err(|e| e.to_string())?;
                ws.load_problem(id).map_err(|e| e.to_string())?;
                Ok((ws, id.to_owned()))
            }
            "contest" => {
                check_id(id).map_err(|e| e.to_string())?;
                let contest = ws.load_contest(id).map_err(|e| e.to_string())?;
                if contest.meta.frozen {
                    return Err(format!("contest '{id}' is frozen"));
                }
                let label = label
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "missing problem label for contest target".to_owned())?;
                let item = contest
                    .meta
                    .problems
                    .iter()
                    .find(|item| item.label.eq_ignore_ascii_case(label))
                    .ok_or_else(|| format!("contest '{id}' has no problem '{label}'"))?;
                check_id(&item.id).map_err(|e| e.to_string())?;
                ws.load_problem(&item.id).map_err(|e| e.to_string())?;
                Ok((ws, item.id.clone()))
            }
            other => Err(format!(
                "invalid target {other:?}: expected \"problem\" or \"contest\""
            )),
        }
    }

    fn write_unique_asset(
        &self,
        ws: &Workspace,
        problem_id: &str,
        stem: &str,
        ext: &str,
        bytes: &[u8],
    ) -> Result<String, String> {
        for n in 1u32..=10_000 {
            let filename = if n == 1 {
                format!("{stem}.{ext}")
            } else {
                format!("{stem}-{n}.{ext}")
            };
            let ws_rel = format!("problems/{problem_id}/assets/{filename}");
            let abs = ws.resolve(&ws_rel).map_err(|e| e.to_string())?;
            if abs.symlink_metadata().is_err() {
                ws.write(&ws_rel, bytes).map_err(|e| e.to_string())?;
                self.invalidate_cache();
                return Ok(format!("assets/{filename}"));
            }
        }
        Err("同名素材文件过多，无法自动分配新文件名。请先清理或重命名已有素材。".to_owned())
    }

    // ---- Problem asset library (list / rename / delete) --------------------------------

    /// Lists all files inside the target problem's `assets/` directory, sorted by filename,
    /// with byte size, image dimensions (when readable), and exact Markdown references.
    pub fn list_problem_assets(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
    ) -> Vec<ProblemAssetJs> {
        let Ok((ws, problem_dir)) = self.resolve_problem_dir_for_assets(target, id, label, false)
        else {
            return Vec::new();
        };
        let Ok(entries) = xcpc_convert::list_problem_assets(&ws, &problem_dir) else {
            return Vec::new();
        };
        entries
            .into_iter()
            .map(|entry| {
                let referenced = !entry.references.is_empty();
                let references = entry
                    .references
                    .into_iter()
                    .map(|r| AssetReferenceJs {
                        file: r.file,
                        line: r.line,
                        width_pct: r.width_pct,
                    })
                    .collect();
                ProblemAssetJs {
                    name: entry.name,
                    rel_path: entry.rel_path,
                    abs_path: entry.abs_path.display().to_string(),
                    thumb_path: entry.thumb_path.map(|p| p.display().to_string()),
                    bytes: entry.bytes as f64,
                    width: entry.width,
                    height: entry.height,
                    referenced,
                    references,
                }
            })
            .collect()
    }

    /// Reads an image/asset inside the active workspace as base64 with MIME type and
    /// optional pixel `(width, height)`. Strictly confines `rel_path` to the workspace
    /// root (rejecting `..`, absolute paths, and escaping symlinks) and enforces a 16 MiB cap.
    pub fn read_workspace_asset(&self, rel_path: &str) -> WorkspaceAssetResultJs {
        const MAX_WORKSPACE_ASSET_BYTES: u64 = 16 * 1024 * 1024;
        let ws = {
            let core = self.session.core.lock().unwrap();
            match core.workspace.clone() {
                Some(ws) => ws,
                None => return WorkspaceAssetResultJs::err("no_workspace", "no workspace open"),
            }
        };
        let normalized = rel_path.trim().replace('\\', "/");
        let rel = normalized.trim_start_matches("./");
        if rel.is_empty() || rel.starts_with('/') {
            return WorkspaceAssetResultJs::err(
                "invalid",
                format!("invalid workspace asset path: {rel_path}"),
            );
        }
        let abs = match ws.resolve(rel) {
            Ok(p) => p,
            Err(e) => return WorkspaceAssetResultJs::err(e.code(), e.to_string()),
        };
        let meta = match std::fs::metadata(&abs) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return WorkspaceAssetResultJs::err("not_found", format!("asset not found: {rel}"));
            }
            Err(e) => return WorkspaceAssetResultJs::err("io", e.to_string()),
        };
        if !meta.is_file() {
            return WorkspaceAssetResultJs::err("invalid", format!("asset is not a file: {rel}"));
        }
        if meta.len() > MAX_WORKSPACE_ASSET_BYTES {
            return WorkspaceAssetResultJs::err(
                "too_large",
                format!(
                    "asset exceeds {} MiB limit",
                    MAX_WORKSPACE_ASSET_BYTES / (1024 * 1024)
                ),
            );
        }
        let bytes = match std::fs::read(&abs) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return WorkspaceAssetResultJs::err("not_found", format!("asset not found: {rel}"));
            }
            Err(e) => return WorkspaceAssetResultJs::err("io", e.to_string()),
        };
        if bytes.len() as u64 > MAX_WORKSPACE_ASSET_BYTES {
            return WorkspaceAssetResultJs::err(
                "too_large",
                format!(
                    "asset exceeds {} MiB limit",
                    MAX_WORKSPACE_ASSET_BYTES / (1024 * 1024)
                ),
            );
        }
        let mime_type = match abs
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            Some("gif") => "image/gif",
            Some("svg") => "image/svg+xml",
            Some("bmp") => "image/bmp",
            Some("ico") => "image/x-icon",
            Some("avif") => "image/avif",
            _ => "application/octet-stream",
        };
        let dims = xcpc_storage::read_image_dimensions(&abs);
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        WorkspaceAssetResultJs::ok(WorkspaceAssetJs {
            mime_type: mime_type.to_owned(),
            base64: encoded,
            width: dims.map(|(w, _)| w),
            height: dims.map(|(_, h)| h),
        })
    }

    /// Atomically renames `assets/<old_name>` to `assets/<new_name>` inside the target
    /// problem and updates matching references in `statement*.md` / `editorial.md` via Core.
    pub fn rename_problem_asset(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
        old_name: &str,
        new_name: &str,
    ) -> ActionResult {
        let (ws, problem_dir) = match self.resolve_problem_dir_for_assets(target, id, label, true) {
            Ok(v) => v,
            Err(err) => return err,
        };
        match xcpc_convert::rename_problem_asset(&ws, &problem_dir, old_name, new_name) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    /// Deletes `assets/<name>` inside the target problem while enforcing workspace sandbox,
    /// read-only mode, and frozen-contest guards via Core.
    pub fn delete_problem_asset(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
        name: &str,
    ) -> ActionResult {
        let (ws, problem_dir) = match self.resolve_problem_dir_for_assets(target, id, label, true) {
            Ok(v) => v,
            Err(err) => return err,
        };
        match xcpc_convert::delete_problem_asset(&ws, &problem_dir, name) {
            Ok(_) => {
                self.invalidate_cache();
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    /// Batch-removes all unreferenced assets inside the target problem's `assets/` directory.
    pub fn clean_unused_assets(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
    ) -> CleanUnusedAssetsResultJs {
        let (ws, problem_dir) = match self.resolve_problem_dir_for_assets(target, id, label, true) {
            Ok(v) => v,
            Err(err) => {
                return CleanUnusedAssetsResultJs {
                    ok: false,
                    removed: Vec::new(),
                    freed_bytes: 0.0,
                    error: err.error,
                    code: err.code,
                };
            }
        };
        match xcpc_convert::clean_unused_problem_assets(&ws, &problem_dir) {
            Ok(res) => {
                if !res.removed.is_empty() {
                    self.invalidate_cache();
                }
                if res.failed.is_empty() {
                    CleanUnusedAssetsResultJs {
                        ok: true,
                        removed: res.removed,
                        freed_bytes: res.freed_bytes as f64,
                        error: None,
                        code: None,
                    }
                } else {
                    let details = res
                        .failed
                        .iter()
                        .map(|f| format!("{}（{}）", f.name, f.message))
                        .collect::<Vec<_>>()
                        .join("；");
                    CleanUnusedAssetsResultJs {
                        ok: false,
                        removed: res.removed,
                        freed_bytes: res.freed_bytes as f64,
                        error: Some(format!("部分素材未能删除：{details}")),
                        code: Some("partial_failure".to_owned()),
                    }
                }
            }
            Err(e) => {
                let err = ActionResult::from_storage_err(e);
                CleanUnusedAssetsResultJs {
                    ok: false,
                    removed: Vec::new(),
                    freed_bytes: 0.0,
                    error: err.error,
                    code: err.code,
                }
            }
        }
    }

    /// Sets or clears `{width=NN%}` on Markdown image references to `asset_name` inside the
    /// target problem (either in `doc_path` or across all `statement*.md` and `editorial.md`).
    pub fn set_asset_width(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
        asset_name: &str,
        width_pct: Option<f64>,
        doc_path: Option<&str>,
    ) -> ActionResult {
        let (ws, problem_dir) = match self.resolve_problem_dir_for_assets(target, id, label, true) {
            Ok(v) => v,
            Err(err) => return err,
        };
        if let Some(pct) = width_pct
            && (!pct.is_finite() || !(10.0..=100.0).contains(&pct))
        {
            return ActionResult::err(
                "invalid_arguments",
                "图片宽度百分比必须在 10% 到 100% 之间。",
            );
        }
        match xcpc_convert::set_problem_asset_width(
            &ws,
            &problem_dir,
            asset_name,
            width_pct,
            doc_path,
        ) {
            Ok(updated) => {
                if !updated.is_empty() {
                    self.invalidate_cache();
                }
                ActionResult::ok()
            }
            Err(e) => ActionResult::from_storage_err(e),
        }
    }

    fn resolve_problem_dir_for_assets(
        &self,
        target: &str,
        id: &str,
        label: Option<&str>,
        writable: bool,
    ) -> Result<(Workspace, String), ActionResult> {
        let ws = self
            .session
            .core
            .lock()
            .unwrap()
            .workspace
            .clone()
            .ok_or_else(|| {
                ActionResult::err(
                    "no_workspace",
                    "当前未打开工作区。请先打开或新建工作区后再操作。",
                )
            })?;
        if writable && ws.is_read_only() {
            return Err(ActionResult::from_storage_err(
                xcpc_storage::Error::ReadOnly,
            ));
        }
        match target {
            "problem" => {
                check_id(id).map_err(|e| ActionResult::from_storage_err(e.into()))?;
                ws.load_problem(id)
                    .map_err(ActionResult::from_storage_err)?;
                Ok((ws, format!("problems/{id}")))
            }
            "contest" => {
                check_id(id).map_err(|e| ActionResult::from_storage_err(e.into()))?;
                let contest = ws
                    .load_contest(id)
                    .map_err(ActionResult::from_storage_err)?;
                if writable && contest.meta.frozen {
                    return Err(ActionResult::from_storage_err(xcpc_storage::Error::Frozen(
                        id.to_owned(),
                    )));
                }
                let label = label
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        ActionResult::err(
                            "invalid_arguments",
                            "缺少比赛题目编号（label）。请先选中具体题目后再管理素材。",
                        )
                    })?;
                let item = contest
                    .meta
                    .problems
                    .iter()
                    .find(|item| item.label.eq_ignore_ascii_case(label))
                    .ok_or_else(|| {
                        ActionResult::err(
                            "not_found",
                            format!("比赛「{id}」中不存在题号「{label}」。请确认题号后重试。"),
                        )
                    })?;
                if contest.meta.frozen {
                    Ok((ws, format!("contests/{id}/snapshot/{}", item.label)))
                } else {
                    check_id(&item.id).map_err(|e| ActionResult::from_storage_err(e.into()))?;
                    ws.load_problem(&item.id)
                        .map_err(ActionResult::from_storage_err)?;
                    Ok((ws, format!("problems/{}", item.id)))
                }
            }
            other => Err(ActionResult::err(
                "invalid_arguments",
                format!("无效的目标类型「{other}」。应为 \"problem\" 或 \"contest\"。"),
            )),
        }
    }
}

fn hit_kind_rank(kind: &str) -> u8 {
    match kind {
        "contest_item" => 0,
        "problem" => 1,
        "contest" => 2,
        _ => 3,
    }
}

fn normalize_query(input: &str) -> String {
    input
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn score_contest_item(
    terms: &[&str],
    full_q: &str,
    label: &str,
    id: &str,
    title: &str,
) -> Option<f64> {
    if terms.is_empty() {
        // Surface active contest items near the top when opening Cmd+K inside a contest.
        return Some(10.0);
    }
    let label_l = label.to_lowercase();
    let label_dot = format!("{label_l}.");
    if full_q == label_l || full_q == label_dot {
        // Exact label match (`A`, `B`, `A.`) ranks ahead of exact problem IDs (`120.0`).
        return Some(150.0);
    }
    let id_l = id.to_lowercase();
    let title_l = title.to_lowercase();
    let mut total = 0.0;
    for &term in terms {
        let stripped = term.trim_end_matches('.');
        let s = if stripped == label_l && !stripped.is_empty() {
            Some(140.0)
        } else if label_l.starts_with(term) {
            Some(110.0)
        } else if id_l.contains(term) || title_l.contains(term) {
            Some(80.0)
        } else if is_subsequence(term, &id_l) || is_subsequence(term, &title_l) {
            Some(35.0)
        } else {
            None
        }?;
        total += s;
    }
    Some(total / terms.len() as f64)
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut hay = haystack.chars();
    for nc in needle.chars() {
        if !hay.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

const ALLOWED_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "svg", "webp", "pdf"];

pub(crate) fn normalize_image_ext(raw: &str) -> Result<String, String> {
    let ext = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    if ALLOWED_IMAGE_EXTS.contains(&ext.as_str()) {
        Ok(ext)
    } else {
        Err(format!(
            "unsupported image extension {raw:?}: expected one of png, jpg, jpeg, svg, webp, pdf"
        ))
    }
}

fn sanitize_asset_stem(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(80));
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
            prev_dash = false;
        } else if (ch == '-' || ch.is_whitespace() || ch == '.') && !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 80 {
            break;
        }
    }
    let trimmed = out.trim_matches(['-', '_']);
    if trimmed.is_empty() {
        "image".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(crate) fn paste_timestamp_stem() -> String {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil_from_days (UTC).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("paste-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}
