//! Recursive workspace file watching (`notify`) with ignore rules, debouncing,
//! and SHA-256 self-write filtering (docs/architecture.md §5, §7.1).

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::{Error, FileStamp, Result, content_hash, io};

/// Default debounce window for coalescing filesystem bursts.
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(80);

/// How long a self-write hash or stamp stays eligible for suppressing duplicate OS events.
const SELF_WRITE_TTL: Duration = Duration::from_secs(3);

/// Idle poll interval in `debounce_loop` so `Drop` wakes and joins the worker promptly.
const STOP_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Sentinel hash passed to [`SelfWriteTracker::record`] when the application itself
/// deletes or renames away a file, so the watcher suppresses the resulting NotFound event.
pub(crate) const SELF_DELETE_SENTINEL: &str = "<deleted>";

/// Debounced external filesystem event inside a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    /// One or more workspace-relative (`/`-separated) paths changed externally.
    Changed(Vec<String>),
    /// The underlying OS watcher requested a rescan (e.g. queue overflow or error).
    Rescan,
}

#[derive(Debug, Default)]
struct SelfWriteState {
    hashes: HashMap<String, (String, Instant)>,
    stamps: HashMap<String, (FileStamp, Instant)>,
}

/// Shared tracker of recent writes performed by this process so the watcher does
/// not echo our own atomic saves or appends back as external modifications.
#[derive(Debug, Clone, Default)]
pub struct SelfWriteTracker {
    inner: Arc<Mutex<SelfWriteState>>,
}

impl SelfWriteTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that this process is writing `hash` (lowercase SHA-256 hex) to `rel`.
    /// Call this *before* renaming the temporary file into place to avoid racing with
    /// asynchronous OS watch delivery.
    pub fn record(&self, rel: &str, hash: &str) {
        let key = normalize_rel(rel);
        let now = Instant::now();
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_expired(&mut state, now);
        state.stamps.remove(&key);
        state.hashes.insert(key, (hash.to_owned(), now));
    }

    /// Records a lightweight `(mtime, len)` file stamp for an append-only self-write so
    /// the watcher can suppress the resulting event without hashing the full file.
    pub(crate) fn record_stamp(&self, rel: &str, stamp: FileStamp) {
        let key = normalize_rel(rel);
        let now = Instant::now();
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_expired(&mut state, now);
        state.hashes.remove(&key);
        state.stamps.insert(key, (stamp, now));
    }

    /// Removes a recorded entry (e.g. when a write fails before committing).
    pub fn unrecord(&self, rel: &str) {
        let key = normalize_rel(rel);
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.hashes.remove(&key);
        state.stamps.remove(&key);
    }

    /// Returns `true` if `actual_stamp` matches a recent append-only self-write for `rel`.
    /// If the file on disk now has a different stamp, evicts the stale entry and returns
    /// `false` so external edits fall through to hash checks / event delivery.
    pub(crate) fn is_self_write_stamp(&self, rel: &str, actual_stamp: FileStamp) -> bool {
        let key = normalize_rel(rel);
        let now = Instant::now();
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_expired(&mut state, now);
        match state.stamps.get(&key) {
            Some((recorded, _)) if *recorded == actual_stamp => true,
            Some(_) => {
                state.stamps.remove(&key);
                false
            }
            None => false,
        }
    }

    /// Returns `true` if `actual_hash` matches a recent self-write for `rel`.
    /// If the file on disk now has a different hash, evicts the stale entry and
    /// returns `false` so external edits are always surfaced.
    pub fn is_self_write(&self, rel: &str, actual_hash: &str) -> bool {
        let key = normalize_rel(rel);
        let now = Instant::now();
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_expired(&mut state, now);
        match state.hashes.get(&key) {
            Some((recorded, _)) if recorded == actual_hash => true,
            Some(_) => {
                state.hashes.remove(&key);
                false
            }
            None => false,
        }
    }
}

fn prune_expired(state: &mut SelfWriteState, now: Instant) {
    state
        .hashes
        .retain(|_, (_, at)| now.saturating_duration_since(*at) <= SELF_WRITE_TTL);
    state
        .stamps
        .retain(|_, (_, at)| now.saturating_duration_since(*at) <= SELF_WRITE_TTL);
}

/// Returns `true` for workspace-relative paths that should never trigger refresh events:
/// `build/`, `.xcpc/cache/`, `.git/`, `.jj/`, and atomic temp files containing `.tmp-`.
/// Portable workspace configs under `.xcpc/` (such as `.xcpc/profile.toml`, `.xcpc/info.toml`,
/// `.xcpc/theme.toml`) and `training/vp/*.json` are watched.
pub fn should_ignore(rel: &str) -> bool {
    let norm = normalize_rel(rel);
    if norm.is_empty() {
        return true;
    }
    let mut parts = norm.split('/');
    let Some(first) = parts.next() else {
        return true;
    };
    if matches!(first, "build" | ".git" | ".jj") {
        return true;
    }
    if first == ".xcpc" {
        return matches!(parts.next(), Some("cache") | Some("thumbs"));
    }
    norm.split('/')
        .any(|part| matches!(part, ".git" | ".jj") || part.contains(".tmp-"))
}

fn normalize_rel(rel: &str) -> String {
    let replaced = rel.replace('\\', "/");
    let trimmed = replaced.trim_start_matches("./").trim_start_matches('/');
    trimmed.to_owned()
}

fn path_to_rel(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Active watcher for a workspace directory. Dropping it sets the stop flag,
/// drops the underlying OS watch, and cleanly joins the debouncer thread.
pub struct WorkspaceWatcher {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    tracker: SelfWriteTracker,
}

impl std::fmt::Debug for WorkspaceWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceWatcher")
            .field("active", &self.thread.is_some())
            .finish()
    }
}

impl WorkspaceWatcher {
    /// Starts watching `root` synchronously with [`DEFAULT_DEBOUNCE`].
    pub fn start(root: impl AsRef<Path>) -> Result<(Self, mpsc::Receiver<WatchEvent>)> {
        Self::start_with(root, DEFAULT_DEBOUNCE, SelfWriteTracker::new())
    }

    /// Starts watching `root` synchronously with a custom debounce duration and shared
    /// [`SelfWriteTracker`]. Preserved for tests that modify files immediately after startup.
    pub fn start_with(
        root: impl AsRef<Path>,
        debounce: Duration,
        tracker: SelfWriteTracker,
    ) -> Result<(Self, mpsc::Receiver<WatchEvent>)> {
        let root_ref = root.as_ref();
        let root = crate::canonicalize_clean(root_ref).map_err(|e| io(root_ref.display(), e))?;
        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<notify::Event>>();
        let (out_tx, out_rx) = mpsc::channel::<WatchEvent>();
        let stop = Arc::new(AtomicBool::new(false));

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let _ = raw_tx.send(res);
        })
        .map_err(|e| Error::Invalid {
            path: root.display().to_string(),
            message: format!("failed to create file watcher: {e}"),
        })?;

        register_initial_watches(&mut watcher, &root, &stop).map_err(|e| Error::Invalid {
            path: root.display().to_string(),
            message: format!("failed to watch directory: {e}"),
        })?;

        let worker_tracker = tracker.clone();
        let worker_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("xcpc-watcher".into())
            .spawn(move || {
                debounce_loop(
                    root,
                    debounce,
                    worker_tracker,
                    worker_stop,
                    watcher,
                    raw_rx,
                    out_tx,
                    false,
                );
            })
            .map_err(|e| io("xcpc-watcher", e))?;

        Ok((
            Self {
                stop,
                thread: Some(thread),
                tracker,
            },
            out_rx,
        ))
    }

    /// Starts watching `root` with OS watch registration deferred onto the background
    /// `xcpc-watcher` thread using [`DEFAULT_DEBOUNCE`].
    pub fn start_deferred(root: impl AsRef<Path>) -> Result<(Self, mpsc::Receiver<WatchEvent>)> {
        Self::start_deferred_with(root, DEFAULT_DEBOUNCE, SelfWriteTracker::new())
    }

    /// Starts watching `root` with OS watch registration deferred onto the background
    /// `xcpc-watcher` thread, returning immediately with an active [`SelfWriteTracker`]
    /// and [`WatchEvent`] channel.
    pub fn start_deferred_with(
        root: impl AsRef<Path>,
        debounce: Duration,
        tracker: SelfWriteTracker,
    ) -> Result<(Self, mpsc::Receiver<WatchEvent>)> {
        let root_ref = root.as_ref();
        let root = crate::canonicalize_clean(root_ref).map_err(|e| io(root_ref.display(), e))?;
        let (out_tx, out_rx) = mpsc::channel::<WatchEvent>();
        let stop = Arc::new(AtomicBool::new(false));

        let worker_tracker = tracker.clone();
        let worker_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("xcpc-watcher".into())
            .spawn(move || {
                if worker_stop.load(Ordering::Acquire) {
                    return;
                }
                let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<notify::Event>>();
                let Ok(mut watcher) =
                    notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                        let _ = raw_tx.send(res);
                    })
                else {
                    if !worker_stop.load(Ordering::Acquire) {
                        let _ = out_tx.send(WatchEvent::Rescan);
                    }
                    return;
                };

                let initial_rescan =
                    match register_initial_watches(&mut watcher, &root, &worker_stop) {
                        Ok(()) => false,
                        Err(_) => {
                            if worker_stop.load(Ordering::Acquire) {
                                return;
                            }
                            let _ = out_tx.send(WatchEvent::Rescan);
                            return;
                        }
                    };

                if worker_stop.load(Ordering::Acquire) {
                    return;
                }
                debounce_loop(
                    root,
                    debounce,
                    worker_tracker,
                    worker_stop,
                    watcher,
                    raw_rx,
                    out_tx,
                    initial_rescan,
                );
            })
            .map_err(|e| io("xcpc-watcher", e))?;

        Ok((
            Self {
                stop,
                thread: Some(thread),
                tracker,
            },
            out_rx,
        ))
    }

    /// Returns a cloneable handle to the self-write tracker.
    pub fn tracker(&self) -> SelfWriteTracker {
        self.tracker.clone()
    }

    /// Records a self-written file `(rel, sha256_hex)` so its OS event is suppressed.
    pub fn record_self_write(&self, rel: &str, hash: &str) {
        self.tracker.record(rel, hash);
    }
}

impl Drop for WorkspaceWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Registers initial OS watches for `root`.
///
/// - On Linux (`inotify`), walks the directory tree with `RecursiveMode::NonRecursive`,
///   pruning subtrees rejected by [`should_ignore`] before issuing `inotify_add_watch`.
/// - On macOS (`FSEvents`) and Windows (`ReadDirectoryChangesW`), registers a single
///   O(1) `RecursiveMode::Recursive` watch on `root`.
fn register_initial_watches(
    watcher: &mut RecommendedWatcher,
    root: &Path,
    stop: &AtomicBool,
) -> notify::Result<()> {
    #[cfg(target_os = "linux")]
    {
        watch_tree_linux(watcher, root, root, stop, None)
    }
    #[cfg(not(target_os = "linux"))]
    {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        watcher.watch(root, RecursiveMode::Recursive)
    }
}

#[cfg(target_os = "linux")]
fn watch_tree_linux(
    watcher: &mut RecommendedWatcher,
    root: &Path,
    start_dir: &Path,
    stop: &AtomicBool,
    mut pending_files: Option<&mut BTreeSet<String>>,
) -> notify::Result<()> {
    let mut stack = vec![start_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let rel = dir
            .strip_prefix(root)
            .ok()
            .map(path_to_rel)
            .unwrap_or_default();
        if !rel.is_empty() && should_ignore(&rel) {
            continue;
        }
        if let Err(err) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
            if dir == root {
                return Err(err);
            }
            // Subdirectory may have been deleted concurrently or hit ENOSPC; propagate
            // ENOSPC-like errors so callers can degrade to `WatchEvent::Rescan`, and ignore
            // transient NotFound races on disappearing subdirectories.
            if !matches!(
                err.kind,
                notify::ErrorKind::PathNotFound | notify::ErrorKind::Io(_)
            ) {
                return Err(err);
            }
            if let notify::ErrorKind::Io(ref io_err) = err.kind
                && io_err.kind() != std::io::ErrorKind::NotFound
            {
                return Err(err);
            }
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            // Never follow symlinks during watch walks.
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            let Ok(child_rel_path) = path.strip_prefix(root) else {
                continue;
            };
            let child_rel = path_to_rel(child_rel_path);
            if should_ignore(&child_rel) {
                continue;
            }
            if ft.is_dir() {
                stack.push(path);
            } else if let Some(pending) = pending_files.as_deref_mut() {
                pending.insert(child_rel);
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn debounce_loop(
    root: PathBuf,
    debounce: Duration,
    tracker: SelfWriteTracker,
    stop: Arc<AtomicBool>,
    mut watcher: RecommendedWatcher,
    raw_rx: mpsc::Receiver<notify::Result<notify::Event>>,
    out_tx: mpsc::Sender<WatchEvent>,
    mut needs_rescan: bool,
) {
    let max_wait = debounce.saturating_mul(5).max(Duration::from_millis(50));
    let mut pending: BTreeSet<String> = BTreeSet::new();
    let mut first_event_at: Option<Instant> = None;
    let mut deadline: Option<Instant> = None;

    loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let received = if let Some(dl) = deadline {
            let now = Instant::now();
            let capped_dl = first_event_at
                .map(|first| dl.min(first + max_wait))
                .unwrap_or(dl);
            let remaining = capped_dl.saturating_duration_since(now);
            let wait = remaining.min(STOP_POLL_INTERVAL);
            match raw_rx.recv_timeout(wait) {
                Ok(ev) => Some(ev),
                Err(RecvTimeoutError::Timeout) => {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    if Instant::now() >= capped_dl {
                        if !flush(&root, &tracker, &mut pending, &mut needs_rescan, &out_tx) {
                            return;
                        }
                        first_event_at = None;
                        deadline = None;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    if !stop.load(Ordering::Acquire) {
                        let _ = flush(&root, &tracker, &mut pending, &mut needs_rescan, &out_tx);
                    }
                    return;
                }
            }
        } else {
            match raw_rx.recv_timeout(STOP_POLL_INTERVAL) {
                Ok(ev) => Some(ev),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };

        if let Some(event_result) = received {
            let had_activity = collect_event(
                &root,
                &mut watcher,
                &stop,
                event_result,
                &mut pending,
                &mut needs_rescan,
            );
            if had_activity {
                let now = Instant::now();
                first_event_at.get_or_insert(now);
                deadline = Some(now + debounce);
            }
        }
    }
}

fn collect_event(
    root: &Path,
    #[allow(unused_variables)] watcher: &mut RecommendedWatcher,
    #[allow(unused_variables)] stop: &AtomicBool,
    result: notify::Result<notify::Event>,
    pending: &mut BTreeSet<String>,
    needs_rescan: &mut bool,
) -> bool {
    match result {
        Err(_) => {
            *needs_rescan = true;
            true
        }
        Ok(ev) => {
            let mut changed = false;
            if ev.need_rescan() {
                *needs_rescan = true;
                changed = true;
            }
            if matches!(ev.kind, EventKind::Access(_)) {
                return changed;
            }
            for path in ev.paths {
                let clean_path = crate::strip_verbatim_prefix(&path);
                let Ok(rel_path) = clean_path.strip_prefix(root) else {
                    continue;
                };
                let rel = path_to_rel(rel_path);
                if should_ignore(&rel) {
                    continue;
                }
                #[cfg(target_os = "linux")]
                if matches!(
                    ev.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any
                ) && fs::symlink_metadata(&clean_path).is_ok_and(|m| m.is_dir())
                    && watch_tree_linux(watcher, root, &clean_path, stop, Some(pending)).is_err()
                {
                    *needs_rescan = true;
                }
                pending.insert(rel);
                changed = true;
            }
            changed
        }
    }
}

fn flush(
    root: &Path,
    tracker: &SelfWriteTracker,
    pending: &mut BTreeSet<String>,
    needs_rescan: &mut bool,
    out_tx: &mpsc::Sender<WatchEvent>,
) -> bool {
    let mut paths = Vec::new();
    for rel in std::mem::take(pending) {
        let abs = root.join(&rel);
        match fs::metadata(&abs) {
            Ok(meta) if meta.is_dir() => {
                // Skip pure directory mtime/create events; file changes and removals drive refreshes.
                continue;
            }
            Ok(meta) => {
                let actual_stamp = (meta.modified().ok(), meta.len());
                if tracker.is_self_write_stamp(&rel, actual_stamp) {
                    continue;
                }
                if let Ok(bytes) = fs::read(&abs) {
                    let hash = content_hash(&bytes);
                    if tracker.is_self_write(&rel, &hash) {
                        continue;
                    }
                }
                paths.push(rel);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if tracker.is_self_write(&rel, SELF_DELETE_SENTINEL) {
                    continue;
                }
                // External deletion (file or directory removed).
                paths.push(rel);
            }
            Err(_) => {
                paths.push(rel);
            }
        }
    }

    if !paths.is_empty() && out_tx.send(WatchEvent::Changed(paths)).is_err() {
        return false;
    }
    if std::mem::take(needs_rescan) && out_tx.send(WatchEvent::Rescan).is_err() {
        return false;
    }
    true
}
