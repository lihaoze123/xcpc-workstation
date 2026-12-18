//! Classic compute-shader `vello 0.12.1` viewport renderer and `vello::Scene` builder.
//!
//! Renders cached, resolution-independent per-page `vello::Scene`s (plus paper shadows,
//! borders, and single-page raster fallbacks) into an internal `Rgba8Unorm` storage texture,
//! then blits directly into `nsh-gpu`'s `GpuFrame::target` (supporting both `Rgba8Unorm`
//! on Linux and `Bgra8Unorm` on Windows/macOS).

use std::num::NonZeroUsize;
use std::sync::Arc;

use kurbo::{Affine, Rect, RoundedRect, Stroke};
use peniko::color::{AlphaColor, Srgb};
use peniko::{BrushRef, Extend, Fill, ImageBrush, ImageSampler};
use vello::{AaConfig, AaSupport, Glyph, RenderParams, Renderer, RendererOptions, Scene};

use super::{DecodedImage, PageBrush, PageOp, PageScene};

pub use vello::Scene as VelloScene;

/// A single rendered page entry stored in the shared LRU cache: either a resolution-independent
/// vector `vello::Scene`, or a 2× raster fallback image (used for rare unsupported primitives
/// such as COLR emoji / embedded PDFs, or cold-start disk snapshots).
#[derive(Clone)]
pub enum CachedVelloPage {
    Vector(Arc<Scene>),
    Raster(Arc<DecodedImage>),
}

/// Compiles a resolution-independent [`PageScene`] into a reusable `vello::Scene`.
pub fn build_vello_scene(page: &PageScene) -> Scene {
    let mut scene = Scene::new();
    let page_rect = Rect::new(0.0, 0.0, page.width_pt, page.height_pt);
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        page.background,
        None,
        &page_rect,
    );
    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &page_rect);

    for op in &page.ops {
        match op {
            PageOp::PushClip { transform, path } => {
                scene.push_clip_layer(Fill::NonZero, *transform, path);
            }
            PageOp::PopClip => {
                scene.pop_layer();
            }
            PageOp::FillPath {
                transform,
                fill_rule,
                brush,
                path,
            } => {
                let (bref, btf) = brush_ref(brush);
                scene.fill(*fill_rule, *transform, bref, btf, path);
            }
            PageOp::StrokePath {
                transform,
                stroke,
                brush,
                path,
            } => {
                let (bref, btf) = brush_ref(brush);
                scene.stroke(stroke, *transform, bref, btf, path);
            }
            PageOp::GlyphRun {
                transform,
                font,
                font_size,
                fill,
                stroke,
                glyphs,
            } => {
                let (bref, btf) = brush_ref(fill);
                let builder = scene
                    .draw_glyphs(font)
                    .font_size(*font_size)
                    .transform(*transform)
                    .hint(true)
                    .brush(bref)
                    .brush_transform(btf);
                builder.draw(
                    Fill::NonZero,
                    glyphs.iter().map(|g| Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    }),
                );

                if let Some(boxed) = stroke {
                    let (st, st_brush) = boxed.as_ref();
                    let (sbref, sbtf) = brush_ref(st_brush);
                    let sbuilder = scene
                        .draw_glyphs(font)
                        .font_size(*font_size)
                        .transform(*transform)
                        .hint(true)
                        .brush(sbref)
                        .brush_transform(sbtf);
                    sbuilder.draw(
                        st,
                        glyphs.iter().map(|g| Glyph {
                            id: g.id,
                            x: g.x,
                            y: g.y,
                        }),
                    );
                }
            }
            PageOp::DrawImage {
                transform,
                width,
                height,
                quality,
                image,
            } => {
                let brush = ImageBrush {
                    image: image.to_peniko_image_data(),
                    sampler: ImageSampler {
                        x_extend: Extend::Pad,
                        y_extend: Extend::Pad,
                        quality: *quality,
                        alpha: 1.0,
                    },
                };
                let sx = *width / f64::from(image.width);
                let sy = *height / f64::from(image.height);
                scene.draw_image(&brush, *transform * Affine::scale_non_uniform(sx, sy));
            }
        }
    }

    scene.pop_layer();
    scene
}

/// Stateful single-viewport `vello 0.12.1` renderer with reusable storage target and blitter.
pub struct VelloViewportRenderer {
    renderer: Renderer,
    frame_scene: Scene,
    intermediate: Option<(u32, u32, wgpu::Texture, wgpu::TextureView)>,
    blitter: Option<(wgpu::TextureFormat, wgpu::util::TextureBlitter)>,
}

impl VelloViewportRenderer {
    pub fn new(device: &wgpu::Device) -> Result<Self, vello::Error> {
        let renderer = Renderer::new(
            device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::area_only(),
                num_init_threads: NonZeroUsize::new(1),
                pipeline_cache: None,
            },
        )?;
        Ok(Self {
            renderer,
            frame_scene: Scene::new(),
            intermediate: None,
            blitter: None,
        })
    }

    /// Clears the frame command buffer before recording visible pages.
    pub fn reset_frame(&mut self) {
        self.frame_scene.reset();
    }

    /// Draws paper drop shadow, subtle border, and page content (vector or raster fallback)
    /// into the viewport scene in physical pixels (`scale = dpi * zoom`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_paper_page(
        &mut self,
        page: &CachedVelloPage,
        x_px: f64,
        y_px: f64,
        width_pt: f64,
        height_pt: f64,
        scale: f64,
        dpi: f64,
        dark: bool,
        viewport_w_px: f64,
        viewport_h_px: f64,
    ) {
        let w_px = width_pt * scale;
        let h_px = height_pt * scale;
        let paper_rect = Rect::new(x_px, y_px, x_px + w_px, y_px + h_px);
        let covers_viewport = x_px <= 0.0
            && y_px <= 0.0
            && x_px + w_px >= viewport_w_px
            && y_px + h_px >= viewport_h_px;

        let border_color = if dark {
            AlphaColor::<Srgb>::new([0.0, 0.0, 0.0, 0.45])
        } else {
            AlphaColor::<Srgb>::new([0.0, 0.0, 0.0, 0.07])
        };

        // Only pay for paper elevation shadow when at least one paper edge is visible.
        if !covers_viewport {
            let (shadow_color, shadow_dy, shadow_blur) = if dark {
                (
                    AlphaColor::<Srgb>::new([0.0, 0.0, 0.0, 0.48]),
                    4.0 * dpi,
                    10.0 * dpi,
                )
            } else {
                (
                    AlphaColor::<Srgb>::new([0.0, 0.0, 0.0, 0.085]),
                    2.0 * dpi,
                    5.0 * dpi,
                )
            };
            let shadow_rect =
                Rect::new(x_px, y_px + shadow_dy, x_px + w_px, y_px + h_px + shadow_dy);
            self.frame_scene.draw_blurred_rounded_rect(
                Affine::IDENTITY,
                shadow_rect,
                shadow_color,
                0.0,
                shadow_blur,
            );
        }

        match page {
            CachedVelloPage::Vector(scene) => {
                // `build_vello_scene` already paints `page.background` across `page_rect`.
                let tf = Affine::translate((x_px, y_px)) * Affine::scale(scale);
                self.frame_scene.append(scene, Some(tf));
            }
            CachedVelloPage::Raster(img) => {
                // White paper base behind raster fallback in case of transparent pixels.
                self.frame_scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    AlphaColor::<Srgb>::WHITE,
                    None,
                    &paper_rect,
                );
                let brush = ImageBrush {
                    image: img.to_peniko_image_data(),
                    sampler: ImageSampler {
                        x_extend: Extend::Pad,
                        y_extend: Extend::Pad,
                        quality: peniko::ImageQuality::Medium,
                        alpha: 1.0,
                    },
                };
                let sx = w_px / f64::from(img.width.max(1));
                let sy = h_px / f64::from(img.height.max(1));
                self.frame_scene.draw_image(
                    &brush,
                    Affine::translate((x_px, y_px)) * Affine::scale_non_uniform(sx, sy),
                );
            }
        }

        // Crisp 1px physical border around the paper sheet when any edge is visible.
        if !covers_viewport {
            let border_stroke = Stroke::new(dpi.max(1.0));
            self.frame_scene.stroke(
                &border_stroke,
                Affine::IDENTITY,
                border_color,
                None,
                &RoundedRect::from_rect(paper_rect, 0.0),
            );
        }
    }

    /// Appends a raw vector page scene at `transform` (used by benchmarks and direct tests).
    pub fn append_scene(&mut self, scene: &Scene, transform: Affine) {
        self.frame_scene.append(scene, Some(transform));
    }

    /// Renders the recorded frame via Vello compute shaders and blits into `target_view`
    /// using `encoder` (compatible with `nsh-gpu`'s `GpuFrame`).
    #[allow(clippy::too_many_arguments)]
    pub fn render_into_target(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        base_color: AlphaColor<Srgb>,
    ) -> Result<(), vello::Error> {
        let width = width.max(1);
        let height = height.max(1);

        let needs_alloc = self
            .intermediate
            .as_ref()
            .is_none_or(|(w, h, _, _)| *w != width || *h != height);
        if needs_alloc {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("xcpc-vello-storage-target"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.intermediate = Some((width, height, tex, view));
        }

        let needs_blitter = self
            .blitter
            .as_ref()
            .is_none_or(|(fmt, _)| *fmt != target_format);
        if needs_blitter {
            self.blitter = Some((
                target_format,
                wgpu::util::TextureBlitter::new(device, target_format),
            ));
        }

        let (_, _, _, src_view) = self.intermediate.as_ref().expect("allocated above");
        let params = RenderParams {
            base_color,
            width,
            height,
            antialiasing_method: AaConfig::Area,
        };
        self.renderer
            .render_to_texture(device, queue, &self.frame_scene, src_view, &params)?;

        let (_, blitter) = self.blitter.as_ref().expect("allocated above");
        blitter.copy(device, encoder, src_view, target_view);
        Ok(())
    }

    /// Releases transient intermediate GPU textures (called on idle memory reclaim).
    pub fn release_intermediate(&mut self) {
        self.intermediate = None;
    }
}

fn brush_ref(brush: &PageBrush) -> (BrushRef<'_>, Option<Affine>) {
    match brush {
        PageBrush::Solid(color) => (BrushRef::Solid(*color), None),
        PageBrush::Gradient {
            gradient,
            transform,
        } => (BrushRef::Gradient(gradient.as_ref()), Some(*transform)),
    }
}
