use std::path::{Path, PathBuf};
use std::sync::Arc;

use xcpc_plugin::PluginManager;

use crate::state::State;
use crate::types::{ActionResult, PluginKvResultJs, PluginWatchEventJs};

// ---- Phase 4D: Synchronous Plugin KV Bridge & `notify` Hot Reload Watcher --------------

impl State {
    pub fn plugin_kv_get(&self, plugin_id: &str, key: &str) -> PluginKvResultJs {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => {
                return PluginKvResultJs {
                    ok: false,
                    found: false,
                    value_json: None,
                    error: Some(err),
                };
            }
        };
        let pm = PluginManager::new(dir);
        let store = match pm.kv_store(plugin_id) {
            Ok(s) => s,
            Err(e) => {
                return PluginKvResultJs {
                    ok: false,
                    found: false,
                    value_json: None,
                    error: Some(e.to_string()),
                };
            }
        };
        match store.get(key) {
            Ok(Some(val)) => PluginKvResultJs {
                ok: true,
                found: true,
                value_json: serde_json::to_string(&val).ok(),
                error: None,
            },
            Ok(None) => PluginKvResultJs {
                ok: true,
                found: false,
                value_json: None,
                error: None,
            },
            Err(e) => PluginKvResultJs {
                ok: false,
                found: false,
                value_json: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub fn plugin_kv_set(&self, plugin_id: &str, key: &str, value_json: &str) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let val: serde_json::Value = match serde_json::from_str(value_json) {
            Ok(v) => v,
            Err(e) => return ActionResult::err("invalid_json", e.to_string()),
        };
        let pm = PluginManager::new(dir);
        let store = match pm.kv_store(plugin_id) {
            Ok(s) => s,
            Err(e) => return ActionResult::err("plugin_error", e.to_string()),
        };
        match store.set(key, val) {
            Ok(()) => ActionResult::ok(),
            Err(e) => ActionResult::err("plugin_error", e.to_string()),
        }
    }

    pub fn plugin_kv_remove(&self, plugin_id: &str, key: &str) -> ActionResult {
        let dir = match self.effective_data_dir() {
            Ok(d) => d,
            Err(err) => return ActionResult::err("data_dir", err),
        };
        let pm = PluginManager::new(dir);
        let store = match pm.kv_store(plugin_id) {
            Ok(s) => s,
            Err(e) => return ActionResult::err("plugin_error", e.to_string()),
        };
        match store.delete(key) {
            Ok(_) => ActionResult::ok(),
            Err(e) => ActionResult::err("plugin_error", e.to_string()),
        }
    }
}

/// Returns `true` only for filesystem mutation events that can actually change plugin
/// files or directory entries. Explicitly ignores `Access` (OPEN/READ/CLOSE_NOWRITE)
/// and `Modify(Metadata)` events to prevent self-triggering reload loops on Linux inotify,
/// while accepting `Modify(Any)` so Windows `FILE_ACTION_MODIFIED` triggers hot reload.
pub(crate) fn is_relevant_plugin_watch_event(kind: &notify::EventKind) -> bool {
    use notify::EventKind;
    use notify::event::ModifyKind;

    matches!(
        kind,
        EventKind::Create(_)
            | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Name(_) | ModifyKind::Any)
            | EventKind::Remove(_)
    )
}

/// Extracts affected plugin IDs from watcher `changed_paths` by matching `<dataDir>/plugins/<id>/...`
/// and registered dev-link target roots.
pub(crate) fn extract_changed_plugin_ids(
    data_dir: &Path,
    links: &[(String, PathBuf)],
    changed_paths: &[String],
) -> Vec<String> {
    use std::collections::BTreeSet;
    use std::path::Component;

    let plugins_dir = data_dir.join("plugins");
    let canon_plugins_dir = std::fs::canonicalize(&plugins_dir).ok();
    let link_roots: Vec<(&str, &Path, Option<PathBuf>)> = links
        .iter()
        .map(|(id, target)| {
            (
                id.as_str(),
                target.as_path(),
                std::fs::canonicalize(target).ok(),
            )
        })
        .collect();

    let mut ids = BTreeSet::new();
    for raw in changed_paths {
        let path = Path::new(raw);
        let canon_path = std::fs::canonicalize(path).ok();

        let rel_under_plugins = path.strip_prefix(&plugins_dir).ok().or_else(|| {
            canon_plugins_dir.as_deref().and_then(|cp| {
                path.strip_prefix(cp)
                    .ok()
                    .or_else(|| canon_path.as_deref().and_then(|p| p.strip_prefix(cp).ok()))
            })
        });
        if let Some(rel) = rel_under_plugins
            && let Some(Component::Normal(first)) = rel.components().next()
        {
            let name = first.to_string_lossy();
            if !name.is_empty() {
                ids.insert(name.into_owned());
            }
        }

        for (id, root, canon_root) in &link_roots {
            let matched = path.starts_with(root)
                || canon_root.as_deref().is_some_and(|cr| {
                    path.starts_with(cr)
                        || canon_path.as_deref().is_some_and(|cp| cp.starts_with(cr))
                });
            if matched {
                ids.insert((*id).to_owned());
            }
        }
    }

    ids.into_iter().collect()
}

enum PluginWatchControl {
    Refresh,
    Stop,
}

/// Watches `<dataDir>/plugins/`, `<dataDir>/plugin_links.json`, and all registered symlinked
/// development plugin target directories for `manifest.toml` / `index.js` / `ui.html` / `ui.js` changes.
pub(crate) struct PluginFileWatcher {
    ctrl_tx: std::sync::mpsc::Sender<PluginWatchControl>,
    event_rx: Arc<std::sync::Mutex<std::sync::mpsc::Receiver<PluginWatchEventJs>>>,
}

impl PluginFileWatcher {
    pub fn start(data_dir: PathBuf) -> Option<Self> {
        use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
        use std::collections::BTreeSet;
        use std::sync::mpsc;
        use std::time::Duration;

        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
        let mut watcher: RecommendedWatcher = notify::recommended_watcher(move |res| {
            let _ = raw_tx.send(res);
        })
        .ok()?;

        let (ctrl_tx, ctrl_rx) = mpsc::channel::<PluginWatchControl>();
        let (event_tx, event_rx) = mpsc::channel::<PluginWatchEventJs>();

        let sync_watches = |w: &mut RecommendedWatcher,
                            watched: &mut BTreeSet<PathBuf>,
                            active_links: &mut Vec<(String, PathBuf)>,
                            data_dir: &Path| {
            let mut desired: BTreeSet<PathBuf> = BTreeSet::new();
            if data_dir.is_dir() {
                desired.insert(data_dir.to_path_buf());
            }
            let plugins_dir = data_dir.join("plugins");
            if plugins_dir.is_dir() {
                desired.insert(plugins_dir.clone());
            }
            active_links.clear();
            let pm = PluginManager::new(data_dir);
            if let Ok(links) = pm.list_links() {
                for link in links {
                    let p = PathBuf::from(&link.target);
                    active_links.push((link.id, p.clone()));
                    if p.is_dir() {
                        desired.insert(p);
                    }
                }
            }
            // Unwatch removed targets.
            for old in watched.difference(&desired) {
                let _ = w.unwatch(old);
            }
            // Watch newly added targets.
            for new_path in desired.difference(watched) {
                let mode = if new_path == data_dir {
                    RecursiveMode::NonRecursive
                } else {
                    RecursiveMode::Recursive
                };
                let _ = w.watch(new_path, mode);
            }
            *watched = desired;
        };

        std::thread::Builder::new()
            .name("xcpc-plugin-watcher".into())
            .spawn(move || {
                let mut watched = BTreeSet::new();
                let mut active_links: Vec<(String, PathBuf)> = Vec::new();
                sync_watches(&mut watcher, &mut watched, &mut active_links, &data_dir);

                let is_relevant_path = |p: &Path| -> bool {
                    let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                        return false;
                    };
                    if matches!(
                        name,
                        "manifest.toml" | "index.js" | "ui.html" | "ui.js" | "plugin_links.json"
                    ) {
                        return true;
                    }
                    let lower = name.to_ascii_lowercase();
                    lower.ends_with(".typ")
                        || lower.ends_with(".ttf")
                        || lower.ends_with(".otf")
                        || lower.ends_with(".ttc")
                        || lower.ends_with(".svg")
                        || lower.ends_with(".png")
                };

                loop {
                    // Check control messages non-blockingly.
                    while let Ok(cmd) = ctrl_rx.try_recv() {
                        match cmd {
                            PluginWatchControl::Refresh => {
                                sync_watches(
                                    &mut watcher,
                                    &mut watched,
                                    &mut active_links,
                                    &data_dir,
                                );
                            }
                            PluginWatchControl::Stop => {
                                return;
                            }
                        }
                    }

                    match raw_rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(Ok(ev)) => {
                            if !is_relevant_plugin_watch_event(&ev.kind) {
                                continue;
                            }
                            let mut changed_paths: BTreeSet<String> = BTreeSet::new();
                            let mut links_changed = false;
                            for p in &ev.paths {
                                if is_relevant_path(p) {
                                    if p.file_name().and_then(|n| n.to_str())
                                        == Some("plugin_links.json")
                                    {
                                        links_changed = true;
                                    }
                                    changed_paths.insert(p.to_string_lossy().into_owned());
                                } else if p.parent() == Some(data_dir.join("plugins").as_path()) {
                                    // New plugin directory or symlink created/removed directly in plugins/
                                    links_changed = true;
                                    changed_paths.insert(p.to_string_lossy().into_owned());
                                }
                            }
                            if changed_paths.is_empty() {
                                continue;
                            }
                            // 150ms debounce window to coalesce `vite build --watch` multi-file writes.
                            let debounce = Duration::from_millis(150);
                            while let Ok(next_res) = raw_rx.recv_timeout(debounce) {
                                if let Ok(next_ev) = next_res
                                    && is_relevant_plugin_watch_event(&next_ev.kind)
                                {
                                    for p in &next_ev.paths {
                                        if is_relevant_path(p) {
                                            if p.file_name().and_then(|n| n.to_str())
                                                == Some("plugin_links.json")
                                            {
                                                links_changed = true;
                                            }
                                            changed_paths.insert(p.to_string_lossy().into_owned());
                                        } else if p.parent()
                                            == Some(data_dir.join("plugins").as_path())
                                        {
                                            links_changed = true;
                                            changed_paths.insert(p.to_string_lossy().into_owned());
                                        }
                                    }
                                }
                            }
                            if links_changed {
                                sync_watches(
                                    &mut watcher,
                                    &mut watched,
                                    &mut active_links,
                                    &data_dir,
                                );
                            }
                            let paths: Vec<String> = changed_paths.into_iter().collect();
                            let changed_plugin_ids =
                                extract_changed_plugin_ids(&data_dir, &active_links, &paths);
                            if event_tx
                                .send(PluginWatchEventJs {
                                    kind: "changed".to_owned(),
                                    paths,
                                    changed_plugin_ids,
                                })
                                .is_err()
                            {
                                return;
                            }
                        }
                        Ok(Err(_)) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
            .ok()?;

        Some(Self {
            ctrl_tx,
            event_rx: Arc::new(std::sync::Mutex::new(event_rx)),
        })
    }

    pub fn refresh(&self) {
        let _ = self.ctrl_tx.send(PluginWatchControl::Refresh);
    }

    pub fn receiver(&self) -> Arc<std::sync::Mutex<std::sync::mpsc::Receiver<PluginWatchEventJs>>> {
        Arc::clone(&self.event_rx)
    }

    pub fn stop(&self) {
        let _ = self.ctrl_tx.send(PluginWatchControl::Stop);
    }
}

impl Drop for PluginFileWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_watch_event_filter_ignores_reads_and_metadata_and_accepts_mutations() {
        use notify::EventKind;
        use notify::event::{
            AccessKind, AccessMode, CreateKind, DataChange, MetadataKind, ModifyKind, RemoveKind,
            RenameMode,
        };

        // Access events (Linux inotify OPEN / ACCESS / CLOSE_NOWRITE) MUST be ignored
        assert!(!is_relevant_plugin_watch_event(&EventKind::Access(
            AccessKind::Any
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Access(
            AccessKind::Read
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Access(
            AccessKind::Open(AccessMode::Any)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Access(
            AccessKind::Open(AccessMode::Read)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Access(
            AccessKind::Close(AccessMode::Read)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Access(
            AccessKind::Close(AccessMode::Write)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Access(
            AccessKind::Close(AccessMode::Any)
        )));

        // Metadata-only and non-mutation events MUST be ignored
        assert!(!is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Metadata(MetadataKind::Any)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Metadata(MetadataKind::AccessTime)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Metadata(MetadataKind::WriteTime)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Metadata(MetadataKind::Permissions)
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Other
        )));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Any));
        assert!(!is_relevant_plugin_watch_event(&EventKind::Other));

        // Real mutations MUST be accepted (including ModifyKind::Any for Windows FILE_ACTION_MODIFIED)
        assert!(is_relevant_plugin_watch_event(&EventKind::Create(
            CreateKind::File
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Create(
            CreateKind::Folder
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Create(
            CreateKind::Any
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Any
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Data(DataChange::Content)
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Data(DataChange::Size)
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Data(DataChange::Any)
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Name(RenameMode::Any)
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Name(RenameMode::To)
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Name(RenameMode::From)
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Modify(
            ModifyKind::Name(RenameMode::Both)
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Remove(
            RemoveKind::File
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Remove(
            RemoveKind::Folder
        )));
        assert!(is_relevant_plugin_watch_event(&EventKind::Remove(
            RemoveKind::Any
        )));
    }

    #[test]
    fn extract_changed_plugin_ids_matches_plugins_dir_and_dev_links() {
        let data_dir = PathBuf::from("/tmp/xcpc-data-test");
        let links = vec![(
            "dev-tool".to_owned(),
            PathBuf::from("/home/dev/my-plugin/dist"),
        )];
        let changed_paths = vec![
            "/tmp/xcpc-data-test/plugins/math-bitwise/ui.html".to_owned(),
            "/tmp/xcpc-data-test/plugins/graph-editor".to_owned(),
            "/home/dev/my-plugin/dist/ui.html".to_owned(),
            "/tmp/xcpc-data-test/plugin_links.json".to_owned(),
        ];

        let ids = extract_changed_plugin_ids(&data_dir, &links, &changed_paths);
        assert_eq!(ids, vec!["dev-tool", "graph-editor", "math-bitwise"]);
    }
}
