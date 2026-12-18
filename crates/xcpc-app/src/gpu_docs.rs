//! Global shared GPU vector document registry & wake bridge for single-viewport `nsh-gpu` preview.
//!
//! Stores per-document [`GpuDocumentSnapshot`]s backed by a bounded LRU [`VelloSceneCache`]
//! (32 pages max, keyed by `page_fingerprint`). Active `<GpuView>` renderers register their
//! `GpuWaker` callbacks here so background Typst compiles wake only the visible GPU views
//! on demand without continuous display-link polling.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use xcpc_engine::Compiled;
use xcpc_engine::vello::{CachedVelloPage, DecodedImage, VelloSceneCache};

/// User/developer override via `XCPC_PREVIEW_RENDERER=auto|gpu|cpu` (default `auto`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewRendererMode {
    Auto,
    Gpu,
    Cpu,
}

/// Parses `XCPC_PREVIEW_RENDERER` (cached once per process).
pub fn renderer_mode() -> PreviewRendererMode {
    static MODE: LazyLock<PreviewRendererMode> = LazyLock::new(|| {
        match std::env::var("XCPC_PREVIEW_RENDERER")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "cpu" | "typst" | "typst-render" => PreviewRendererMode::Cpu,
            "gpu" | "vello" | "vello-gpu" => PreviewRendererMode::Gpu,
            _ => PreviewRendererMode::Auto,
        }
    });
    *MODE
}

/// String representation for JS / diagnostics (`"auto" | "gpu" | "cpu"`).
pub fn renderer_mode_str() -> &'static str {
    match renderer_mode() {
        PreviewRendererMode::Auto => "auto",
        PreviewRendererMode::Gpu => "gpu",
        PreviewRendererMode::Cpu => "cpu",
    }
}

/// Set to `true` once any `PreviewGpuRenderer` successfully initializes a `wgpu::Device`.
static GPU_AVAILABLE: AtomicBool = AtomicBool::new(false);

/// Bumped whenever `reclaim_memory(true)` runs so active GPU renderers drop intermediate buffers.
static RECLAIM_EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn mark_gpu_available() {
    GPU_AVAILABLE.store(true, Ordering::Release);
}

pub fn is_gpu_available() -> bool {
    GPU_AVAILABLE.load(Ordering::Acquire)
}

pub fn reclaim_epoch() -> u64 {
    RECLAIM_EPOCH.load(Ordering::Acquire)
}

/// One page inside a [`GpuDocumentSnapshot`].
#[derive(Clone)]
pub struct GpuPageEntry {
    pub width_pt: f64,
    pub height_pt: f64,
    pub fingerprint: u128,
    pub content: Option<CachedVelloPage>,
}

/// Immutable snapshot of a compiled (or cold-start) document for the GPU render thread.
pub struct GpuDocumentSnapshot {
    pub revision: u64,
    pub pages: Vec<GpuPageEntry>,
}

const MAX_CACHED_DOCS: usize = 8;
const MAX_CACHED_PAGES: usize = 32;

struct GpuDocRegistry {
    next_revision: u64,
    next_waker_id: u64,
    doc_order: VecDeque<String>,
    docs: HashMap<String, Arc<GpuDocumentSnapshot>>,
    scene_cache: VelloSceneCache,
    wakers: HashMap<u64, Arc<dyn Fn() + Send + Sync>>,
}

impl GpuDocRegistry {
    fn new() -> Self {
        Self {
            next_revision: 1,
            next_waker_id: 1,
            doc_order: VecDeque::new(),
            docs: HashMap::new(),
            scene_cache: VelloSceneCache::new(MAX_CACHED_PAGES),
            wakers: HashMap::new(),
        }
    }

    fn insert_doc(&mut self, key: String, snap: Arc<GpuDocumentSnapshot>) {
        if let Some(pos) = self.doc_order.iter().position(|k| k == &key) {
            self.doc_order.remove(pos);
        } else if self.doc_order.len() >= MAX_CACHED_DOCS
            && let Some(oldest) = self.doc_order.pop_front()
        {
            self.docs.remove(&oldest);
        }
        self.doc_order.push_back(key.clone());
        self.docs.insert(key, snap);
    }

    fn snapshot_wakers(&self) -> Vec<Arc<dyn Fn() + Send + Sync>> {
        self.wakers.values().cloned().collect()
    }
}

static GPU_DOCS: LazyLock<Mutex<GpuDocRegistry>> =
    LazyLock::new(|| Mutex::new(GpuDocRegistry::new()));

/// Registers a `GpuWaker::wake` callback and returns its handle ID for removal on Drop.
pub fn register_waker(wake: Arc<dyn Fn() + Send + Sync>) -> u64 {
    let mut reg = GPU_DOCS.lock().unwrap();
    let id = reg.next_waker_id;
    reg.next_waker_id = reg.next_waker_id.wrapping_add(1).max(1);
    reg.wakers.insert(id, wake);
    id
}

/// Unregisters a previously registered waker handle.
pub fn unregister_waker(id: u64) {
    if let Ok(mut reg) = GPU_DOCS.lock() {
        reg.wakers.remove(&id);
    }
}

/// Returns the latest immutable document snapshot for `doc_key` (fast Arc clone).
pub fn get_document(doc_key: &str) -> Option<Arc<GpuDocumentSnapshot>> {
    GPU_DOCS.lock().ok()?.docs.get(doc_key).cloned()
}

/// Converts and publishes a newly compiled Typst document into the shared GPU registry,
/// waking active `<GpuView>` renderers immediately.
pub fn publish_compiled(doc_key: &str, compiled: &Compiled) -> u64 {
    if renderer_mode() == PreviewRendererMode::Cpu {
        return 0;
    }

    let t0 = Instant::now();
    let page_count = compiled.page_count();
    let mut pages = Vec::with_capacity(page_count);
    let mut fallbacks = 0u64;

    let (revision, wakers) = {
        let mut reg = GPU_DOCS.lock().unwrap();
        for idx in 0..page_count {
            let Some(page) = compiled.page(idx) else {
                continue;
            };
            let (width_pt, height_pt) = compiled.page_size(idx).unwrap_or((595.28, 841.89));
            let fp = compiled.page_fingerprint(idx).unwrap_or(0);
            let (content, fell_back) = reg.scene_cache.get_or_build(fp, page);
            if fell_back {
                fallbacks += 1;
            }
            pages.push(GpuPageEntry {
                width_pt,
                height_pt,
                fingerprint: fp,
                content: Some(content),
            });
        }
        let rev = reg.next_revision;
        reg.next_revision = reg.next_revision.wrapping_add(1).max(1);
        reg.insert_doc(
            doc_key.to_string(),
            Arc::new(GpuDocumentSnapshot {
                revision: rev,
                pages,
            }),
        );
        (rev, reg.snapshot_wakers())
    };

    let convert_ms = t0.elapsed().as_secs_f64() * 1000.0;
    xcpc_trace::instant("vello", "publish_compiled", || {
        serde_json::json!({
            "doc_key": doc_key,
            "pages": page_count,
            "convert_ms": (convert_ms * 100.0).round() / 100.0,
            "fallbacks": fallbacks,
            "backend": "vello",
        })
    });

    for w in wakers {
        w();
    }
    revision
}

/// Publishes cold-start raster snapshot pages into the GPU registry if `doc_key` is not
/// already populated by a live vector compile.
pub fn publish_cold_snapshot(
    doc_key: &str,
    page_sizes: &[(f64, f64)],
    rendered_pages: &[(usize, u32, u32, Vec<u8>)],
) {
    if renderer_mode() == PreviewRendererMode::Cpu || page_sizes.is_empty() {
        return;
    }

    let mut entries: Vec<GpuPageEntry> = page_sizes
        .iter()
        .map(|&(width_pt, height_pt)| GpuPageEntry {
            width_pt,
            height_pt,
            fingerprint: 0,
            content: None,
        })
        .collect();

    for (idx, w, h, rgba) in rendered_pages {
        if let Some(slot) = entries.get_mut(*idx) {
            let mut premul = rgba.clone();
            for px in premul.chunks_exact_mut(4) {
                let a = u16::from(px[3]);
                if a < 255 {
                    px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
                    px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
                    px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
                }
            }
            let decoded = DecodedImage {
                key: (*idx as u64).wrapping_add(0xC01D_50A9),
                width: (*w).max(1),
                height: (*h).max(1),
                rgba_premul: Arc::new(premul),
            };
            slot.content = Some(CachedVelloPage::Raster(Arc::new(decoded)));
        }
    }

    let wakers = {
        let mut reg = GPU_DOCS.lock().unwrap();
        if reg.docs.contains_key(doc_key) {
            return;
        }
        let rev = reg.next_revision;
        reg.next_revision = reg.next_revision.wrapping_add(1).max(1);
        reg.insert_doc(
            doc_key.to_string(),
            Arc::new(GpuDocumentSnapshot {
                revision: rev,
                pages: entries,
            }),
        );
        reg.snapshot_wakers()
    };

    for w in wakers {
        w();
    }
}

/// Drops all cached vector scenes, document snapshots, and signals active renderers
/// to release transient intermediate GPU textures (called from `State::reclaim_memory`).
pub fn reclaim_all() {
    RECLAIM_EPOCH.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut reg) = GPU_DOCS.lock() {
        reg.docs.clear();
        reg.doc_order.clear();
        reg.scene_cache.clear();
    }
}
