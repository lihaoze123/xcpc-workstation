use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use crate::board_model::{BoardContestData, BoardRun, BoardTeam};
use crate::error::Result;
use crate::security::{MAX_BOARD_BYTES, sha256_hex};

pub const BOARD_CACHE_DIRNAME: &str = "board_cache";

/// Default maximum number of parsed contests kept in the shared in-memory board cache.
pub const DEFAULT_BOARD_MEM_CACHE_MAX_ENTRIES: usize = 16;

/// Default maximum estimated byte footprint for the shared in-memory board cache (64 MiB),
/// aligned with [`MAX_BOARD_BYTES`] (16 MiB per contest payload).
pub const DEFAULT_BOARD_MEM_CACHE_MAX_BYTES: usize = 4 * MAX_BOARD_BYTES;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Freshness fingerprint for a disk-backed `.json.gz` board cache blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardBlobFingerprint {
    pub path: PathBuf,
    pub len: u64,
    pub mtime: Option<SystemTime>,
}

impl BoardBlobFingerprint {
    /// Inspect on-disk metadata for `path`, returning `Ok(None)` if it is missing or not a file.
    pub fn from_path(path: &Path) -> std::io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(meta) if meta.is_file() => Ok(Some(Self {
                path: path.to_path_buf(),
                len: meta.len(),
                mtime: meta.modified().ok(),
            })),
            Ok(_) => Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Estimate the in-memory footprint (bytes) of a parsed [`BoardContestData`] payload.
pub fn estimate_board_contest_bytes(data: &BoardContestData) -> usize {
    let mut bytes = size_of::<BoardContestData>();
    bytes += data.meta.id.capacity()
        + data.meta.source_id.capacity()
        + data.meta.title.capacity()
        + data.meta.short_title.as_ref().map_or(0, String::capacity)
        + data.meta.data_url.as_ref().map_or(0, String::capacity);
    for g in &data.meta.group {
        bytes += size_of::<String>() + g.capacity();
    }
    for label in &data.meta.problem_labels {
        bytes += size_of::<String>() + label.capacity();
    }
    for (k, v) in &data.meta.groups {
        bytes += size_of::<String>() * 2 + k.capacity() + v.capacity();
    }
    for (k, v) in &data.meta.extra {
        bytes += size_of::<String>() + k.capacity() + estimate_json_value_bytes(v);
    }

    bytes += data.teams.capacity() * size_of::<BoardTeam>();
    for team in &data.teams {
        bytes += team.team_id.capacity()
            + team.name.capacity()
            + team.organization.as_ref().map_or(0, String::capacity);
        for m in &team.members {
            bytes += size_of::<String>() + m.capacity();
        }
        for g in &team.groups {
            bytes += size_of::<String>() + g.capacity();
        }
    }

    bytes += data.runs.capacity() * size_of::<BoardRun>();
    for run in &data.runs {
        bytes += run.run_id.capacity() + run.team_id.capacity();
    }
    bytes
}

fn estimate_json_value_bytes(val: &serde_json::Value) -> usize {
    let base = size_of::<serde_json::Value>();
    match val {
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => base,
        serde_json::Value::String(s) => base + s.capacity(),
        serde_json::Value::Array(arr) => {
            base + arr.iter().map(estimate_json_value_bytes).sum::<usize>()
        }
        serde_json::Value::Object(map) => {
            base + map
                .iter()
                .map(|(k, v)| size_of::<String>() + k.capacity() + estimate_json_value_bytes(v))
                .sum::<usize>()
        }
    }
}

struct BoardMemoryCacheEntry {
    data: Arc<BoardContestData>,
    estimated_bytes: usize,
    fingerprint: Option<BoardBlobFingerprint>,
    blob_path: String,
    last_used: u64,
}

struct BoardMemoryCacheInner {
    entries: HashMap<String, BoardMemoryCacheEntry>,
    total_bytes: usize,
    clock: u64,
    max_entries: usize,
    max_bytes: usize,
}

impl BoardMemoryCacheInner {
    fn next_tick(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    fn remove_key(&mut self, contest_id: &str) -> bool {
        if let Some(removed) = self.entries.remove(contest_id) {
            self.total_bytes = self.total_bytes.saturating_sub(removed.estimated_bytes);
            true
        } else {
            false
        }
    }

    fn evict_lru_one(&mut self) -> bool {
        let Some(oldest_key) = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(k, _)| k.clone())
        else {
            return false;
        };
        self.remove_key(&oldest_key)
    }
}

/// Thread-safe, bounded LRU in-memory cache of parsed `Arc<BoardContestData>` payloads.
///
/// Lock discipline: all methods perform only short in-memory map lookups and updates;
/// callers must never hold this lock across disk I/O, gzip decompression, or HTTP fetches.
pub struct BoardMemoryCache {
    inner: Mutex<BoardMemoryCacheInner>,
    disk_reads: AtomicU64,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl Default for BoardMemoryCache {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for BoardMemoryCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardMemoryCache")
            .field("len", &self.len())
            .field("total_bytes", &self.total_bytes())
            .field("disk_reads", &self.disk_read_count())
            .field("hits", &self.hit_count())
            .field("misses", &self.miss_count())
            .finish()
    }
}

impl BoardMemoryCache {
    pub fn new() -> Self {
        Self::with_limits(
            DEFAULT_BOARD_MEM_CACHE_MAX_ENTRIES,
            DEFAULT_BOARD_MEM_CACHE_MAX_BYTES,
        )
    }

    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(BoardMemoryCacheInner {
                entries: HashMap::new(),
                total_bytes: 0,
                clock: 0,
                max_entries,
                max_bytes,
            }),
            disk_reads: AtomicU64::new(0),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }

    /// Look up an in-memory-only (`mem://`) contest entry and mark it recently used.
    pub fn get_mem(&self, contest_id: &str) -> Option<Arc<BoardContestData>> {
        let Ok(mut guard) = self.inner.lock() else {
            return None;
        };
        let tick = guard.next_tick();
        if let Some(entry) = guard.entries.get_mut(contest_id)
            && entry.fingerprint.is_none()
        {
            entry.last_used = tick;
            let data = Arc::clone(&entry.data);
            drop(guard);
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Some(data);
        }
        drop(guard);
        self.misses.fetch_add(1, Ordering::Relaxed);
        None
    }

    /// Look up a disk-backed contest entry, verifying that its on-disk freshness fingerprint
    /// matches. Automatically evicts stale entries whose fingerprint changed.
    pub fn get_disk(
        &self,
        contest_id: &str,
        fingerprint: &BoardBlobFingerprint,
    ) -> Option<Arc<BoardContestData>> {
        let Ok(mut guard) = self.inner.lock() else {
            return None;
        };
        let matches = guard
            .entries
            .get(contest_id)
            .and_then(|e| e.fingerprint.as_ref())
            .is_some_and(|fp| fp == fingerprint);
        if matches {
            let tick = guard.next_tick();
            if let Some(entry) = guard.entries.get_mut(contest_id) {
                entry.last_used = tick;
                let data = Arc::clone(&entry.data);
                drop(guard);
                self.hits.fetch_add(1, Ordering::Relaxed);
                return Some(data);
            }
        } else if guard.entries.contains_key(contest_id) {
            guard.remove_key(contest_id);
        }
        drop(guard);
        self.misses.fetch_add(1, Ordering::Relaxed);
        None
    }

    /// Insert or replace a contest entry, evicting least-recently-used entries to stay within
    /// both entry-count and estimated byte-size caps.
    pub fn insert(
        &self,
        contest_id: String,
        blob_path: String,
        data: Arc<BoardContestData>,
        fingerprint: Option<BoardBlobFingerprint>,
    ) {
        let estimated_bytes = estimate_board_contest_bytes(&data);
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        guard.remove_key(&contest_id);

        if guard.max_entries == 0 {
            return;
        }
        // Disk-backed entries larger than the entire cache byte budget are skipped so memory
        // usage stays strictly bounded.
        if fingerprint.is_some() && estimated_bytes > guard.max_bytes {
            return;
        }

        while guard.entries.len() >= guard.max_entries
            || (guard.total_bytes.saturating_add(estimated_bytes) > guard.max_bytes
                && !guard.entries.is_empty())
        {
            if !guard.evict_lru_one() {
                break;
            }
        }

        let tick = guard.next_tick();
        guard.total_bytes = guard.total_bytes.saturating_add(estimated_bytes);
        guard.entries.insert(
            contest_id,
            BoardMemoryCacheEntry {
                data,
                estimated_bytes,
                fingerprint,
                blob_path,
                last_used: tick,
            },
        );
    }

    /// Remove a single cached contest by `contest_id`.
    pub fn remove(&self, contest_id: &str) -> bool {
        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        guard.remove_key(contest_id)
    }

    /// Remove all cached entries whose recorded `blob_path` appears in `blob_paths`.
    pub fn remove_by_blob_paths(&self, blob_paths: &[String]) -> usize {
        if blob_paths.is_empty() {
            return 0;
        }
        let Ok(mut guard) = self.inner.lock() else {
            return 0;
        };
        let keys: Vec<String> = guard
            .entries
            .iter()
            .filter(|(_, entry)| blob_paths.iter().any(|bp| bp == &entry.blob_path))
            .map(|(k, _)| k.clone())
            .collect();
        let mut removed = 0usize;
        for key in keys {
            if guard.remove_key(&key) {
                removed += 1;
            }
        }
        removed
    }

    /// Evict all entries from the in-memory cache, returning how many were removed.
    pub fn clear(&self) -> usize {
        let Ok(mut guard) = self.inner.lock() else {
            return 0;
        };
        let removed = guard.entries.len();
        guard.entries.clear();
        guard.total_bytes = 0;
        removed
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map_or(0, |g| g.entries.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn total_bytes(&self) -> usize {
        self.inner.lock().map_or(0, |g| g.total_bytes)
    }

    pub fn record_disk_read(&self) {
        self.disk_reads.fetch_add(1, Ordering::Relaxed);
    }

    pub fn disk_read_count(&self) -> u64 {
        self.disk_reads.load(Ordering::Relaxed)
    }

    pub fn hit_count(&self) -> u64 {
        self.hits.load(Ordering::Relaxed)
    }

    pub fn miss_count(&self) -> u64 {
        self.misses.load(Ordering::Relaxed)
    }
}

/// Disk-backed gzip-compressed JSON cache for full contest `teams + runs` payloads.
///
/// Files are stored at `<dir>/<sha256(contest_id)>.json.gz` using atomic write-then-rename.
#[derive(Debug, Clone)]
pub struct BoardCache {
    dir: PathBuf,
}

impl BoardCache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Compute the deterministic cache file path for a contest ID.
    pub fn path_for(&self, contest_id: &str) -> PathBuf {
        let hash = sha256_hex(contest_id.as_bytes());
        self.dir.join(format!("{hash}.json.gz"))
    }

    /// Atomically write compressed contest data to `<dir>/<sha256>.json.gz`.
    pub fn write(&self, contest_id: &str, data: &BoardContestData) -> Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let final_path = self.path_for(contest_id);
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".{}.{}.{}.tmp",
            sha256_hex(contest_id.as_bytes()),
            std::process::id(),
            seq
        );
        let tmp_path = self.dir.join(tmp_name);

        let write_result = (|| -> Result<()> {
            let file = File::create(&tmp_path)?;
            let mut encoder = GzEncoder::new(BufWriter::new(file), Compression::fast());
            serde_json::to_writer(&mut encoder, data)?;
            let mut inner = encoder.finish()?;
            inner.flush()?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        fs::rename(&tmp_path, &final_path)?;
        Ok(final_path)
    }

    /// Read and decompress cached contest data from a cache blob path.
    pub fn read(&self, path: &Path) -> Result<BoardContestData> {
        let file = File::open(path)?;
        let decoder = GzDecoder::new(BufReader::new(file));
        let data: BoardContestData = serde_json::from_reader(decoder)?;
        Ok(data)
    }

    /// Remove a single cache file if it exists.
    pub fn remove_file(&self, path: &Path) -> Result<bool> {
        match fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Remove all `.json.gz` files under the cache directory.
    pub fn clear_all(&self) -> Result<usize> {
        if !self.dir.exists() {
            return Ok(0);
        }
        let mut removed = 0usize;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| name.ends_with(".json.gz") || name.ends_with(".tmp"))
                && fs::remove_file(&path).is_ok()
            {
                removed += 1;
            }
        }
        Ok(removed)
    }
}
