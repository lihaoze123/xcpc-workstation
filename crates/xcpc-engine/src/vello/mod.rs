//! Typst `Page` → Vello vector scene conversion, page-level LRU cache, and GPU viewport renderer.
//!
//! Gated behind the optional `vello-preview` Cargo feature so `xcpc` CLI and `xcpc-mcp`
//! remain completely free of `wgpu` and Vello dependencies.

mod convert;
pub mod renderer;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use kurbo::{Affine, BezPath, Stroke};
use peniko::color::{AlphaColor, Srgb};
use peniko::{Fill, FontData, Gradient, ImageAlphaType, ImageData, ImageFormat, ImageQuality};
use typst_layout::Page;

pub use convert::{ConvertCache, UnsupportedPrimitive, convert_page};
pub use renderer::{CachedVelloPage, VelloScene, VelloViewportRenderer, build_vello_scene};

/// Decoded premultiplied RGBA8 image shared across pages and fallbacks.
#[derive(Clone, Debug)]
pub struct DecodedImage {
    /// Content hash used to identify images.
    pub key: u64,
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8 pixels (`width * height * 4` bytes).
    pub rgba_premul: Arc<Vec<u8>>,
}

impl DecodedImage {
    /// Converts this image into a `peniko::ImageData` sharing the underlying pixel buffer.
    pub fn to_peniko_image_data(&self) -> ImageData {
        ImageData {
            data: peniko::Blob::new(self.rgba_premul.clone()),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width: self.width,
            height: self.height,
        }
    }
}

/// Paint brush for a shape or glyph run in a converted [`PageScene`].
#[derive(Clone, Debug)]
pub enum PageBrush {
    Solid(AlphaColor<Srgb>),
    Gradient {
        gradient: Box<Gradient>,
        transform: Affine,
    },
}

/// Single positioned glyph in a [`PageOp::GlyphRun`].
#[derive(Clone, Copy, Debug)]
pub struct PageGlyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// Resolution-independent vector drawing operation extracted from a Typst [`Page`].
#[derive(Clone, Debug)]
pub enum PageOp {
    PushClip {
        transform: Affine,
        path: BezPath,
    },
    PopClip,
    FillPath {
        transform: Affine,
        fill_rule: Fill,
        brush: PageBrush,
        path: BezPath,
    },
    StrokePath {
        transform: Affine,
        stroke: Stroke,
        brush: PageBrush,
        path: BezPath,
    },
    GlyphRun {
        transform: Affine,
        font: FontData,
        font_size: f32,
        fill: PageBrush,
        stroke: Option<Box<(Stroke, PageBrush)>>,
        glyphs: Vec<PageGlyph>,
    },
    DrawImage {
        transform: Affine,
        width: f64,
        height: f64,
        quality: ImageQuality,
        image: Arc<DecodedImage>,
    },
}

/// Immutable, resolution-independent vector scene for one Typst page.
#[derive(Clone, Debug)]
pub struct PageScene {
    pub fingerprint: u128,
    pub width_pt: f64,
    pub height_pt: f64,
    pub background: AlphaColor<Srgb>,
    pub ops: Vec<PageOp>,
}

/// Bounded LRU cache of compiled [`CachedVelloPage`] entries keyed by page fingerprint (`u128`).
///
/// Pages with rare unsupported primitives (e.g. COLR emoji or embedded PDFs) transparently
/// fall back to a 2× `typst-render` raster image cached under the same fingerprint.
pub struct VelloSceneCache {
    capacity: usize,
    order: VecDeque<u128>,
    entries: HashMap<u128, CachedVelloPage>,
    convert_cache: ConvertCache,
    fallback_count: u64,
}

impl VelloSceneCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            order: VecDeque::new(),
            entries: HashMap::new(),
            convert_cache: ConvertCache::default(),
            fallback_count: 0,
        }
    }

    /// Returns the cached [`CachedVelloPage`] for `fingerprint`, converting `page` on a miss.
    /// Returns `(page, fell_back_to_raster)`.
    pub fn get_or_build(&mut self, fingerprint: u128, page: &Page) -> (CachedVelloPage, bool) {
        if let Some(existing) = self.entries.get(&fingerprint).cloned() {
            self.touch(fingerprint);
            let is_raster = matches!(existing, CachedVelloPage::Raster(_));
            return (existing, is_raster);
        }

        let (entry, fell_back) = match convert_page(fingerprint, page, &mut self.convert_cache) {
            Ok(page_scene) => (
                CachedVelloPage::Vector(Arc::new(build_vello_scene(&page_scene))),
                false,
            ),
            Err(reason) => {
                self.fallback_count += 1;
                xcpc_trace::log_warn(
                    "vello",
                    format!("page fallback to typst-render: {reason}"),
                    Some(serde_json::json!({
                        "reason": reason.to_string(),
                        "fallback_count": self.fallback_count,
                    })),
                );
                let opts = typst_render::RenderOptions {
                    pixel_per_pt: 2.0_f64.into(),
                    ..Default::default()
                };
                let pixmap = typst_render::render(page, &opts);
                let decoded = DecodedImage {
                    key: fingerprint as u64,
                    width: pixmap.width().max(1),
                    height: pixmap.height().max(1),
                    rgba_premul: Arc::new(pixmap.take()),
                };
                (CachedVelloPage::Raster(Arc::new(decoded)), true)
            }
        };

        if self.entries.len() >= self.capacity
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(fingerprint);
        self.entries.insert(fingerprint, entry.clone());
        (entry, fell_back)
    }

    /// Total number of pages that fell back to `typst-render` since cache creation.
    pub fn fallback_count(&self) -> u64 {
        self.fallback_count
    }

    /// Drops all cached scenes, decoded images, and shared font blobs (called on idle reclaim).
    pub fn clear(&mut self) {
        self.order.clear();
        self.entries.clear();
        self.convert_cache.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn touch(&mut self, fingerprint: u128) {
        if let Some(pos) = self.order.iter().position(|&k| k == fingerprint) {
            self.order.remove(pos);
            self.order.push_back(fingerprint);
        }
    }
}
