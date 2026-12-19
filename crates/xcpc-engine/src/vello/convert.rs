//! Conversion from Typst 0.15 `Page` / `Frame` trees into resolution-independent [`PageScene`].

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Cap, Circle, Dashes, Join, PathEl, Point as KPoint, Rect as KRect, Shape as _,
    Stroke,
};
use peniko::color::{AlphaColor, DynamicColor, Srgb};
use peniko::{
    Blob, ColorStop, ColorStops, Extend, Fill, FontData, Gradient, GradientKind, ImageQuality,
    LinearGradientPosition, RadialGradientPosition, SweepGradientPosition,
};
use siphasher::sip::SipHasher13;
use ttf_parser::GlyphId;
use typst::foundations::Smart;
use typst::layout::{Abs, Frame, FrameItem, Point, Size, Transform};
use typst::text::color::should_outline;
use typst::text::{Font, TextItem};
use typst::visualize::{
    Color, Curve, CurveItem, DashPattern, FillRule, FixedStroke, Geometry,
    Gradient as TypstGradient, Image, ImageKind, ImageScaling, LineCap, LineJoin, Paint,
    RelativeTo, Shape, Tiling,
};
use typst_layout::Page;

use super::{DecodedImage, PageBrush, PageGlyph, PageOp, PageScene};

/// Reason a page could not be converted to pure Vello primitives and must fall back
/// to `typst-render` for that single page.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnsupportedPrimitive {
    #[error("non-outline glyph (COLR/SVG/bitmap emoji)")]
    ColorGlyph,
    #[error("embedded PDF image")]
    PdfImage,
    #[error("image decode failure")]
    ImageDecode,
    #[error("unhandled paint on text")]
    ComplexTextPaint,
}

/// Reusable font blob & decoded image caches shared across conversions.
#[derive(Default)]
pub struct ConvertCache {
    fonts: HashMap<(usize, u32), FontData>,
    images: HashMap<u64, Arc<DecodedImage>>,
}

impl ConvertCache {
    pub fn clear(&mut self) {
        self.fonts.clear();
        self.images.clear();
    }

    fn font_data(&mut self, font: &Font) -> FontData {
        let bytes = font.data();
        let key = (bytes.as_ptr() as usize, font.index());
        if let Some(existing) = self.fonts.get(&key) {
            return existing.clone();
        }
        // `typst::foundations::Bytes` is `Arc`-backed (`AsRef<[u8]> + Send + Sync + 'static`).
        let blob = Blob::new(Arc::new(bytes.clone()));
        let data = FontData::new(blob, font.index());
        self.fonts.insert(key, data.clone());
        data
    }

    fn decode_image(
        &mut self,
        image: &Image,
        size_pt: Size,
    ) -> Result<Arc<DecodedImage>, UnsupportedPrimitive> {
        let mut h = SipHasher13::new();
        image.hash(&mut h);
        // For SVGs include a quantized target resolution bucket so rasterized SVGs stay crisp.
        let svg_target = match image.kind() {
            ImageKind::Svg(_) => {
                let target_w = ((size_pt.x.to_pt() * 2.5).ceil() as u32).clamp(64, 2048);
                let target_h = ((size_pt.y.to_pt() * 2.5).ceil() as u32).clamp(64, 2048);
                (target_w, target_h).hash(&mut h);
                Some((target_w, target_h))
            }
            _ => None,
        };
        let key = h.finish();
        if let Some(existing) = self.images.get(&key) {
            return Ok(existing.clone());
        }

        let decoded = match image.kind() {
            ImageKind::Raster(raster) => {
                let rgba = raster.dynamic().to_rgba8();
                let (w, h) = rgba.dimensions();
                let mut premul = rgba.into_raw();
                premultiply_rgba_in_place(&mut premul);
                DecodedImage {
                    key,
                    width: w.max(1),
                    height: h.max(1),
                    rgba_premul: Arc::new(premul),
                }
            }
            ImageKind::Svg(svg) => {
                let (target_w, target_h) = svg_target.unwrap_or((512, 512));
                let tree = svg.tree();
                let tree_w = tree.size().width().max(1.0);
                let tree_h = tree.size().height().max(1.0);
                let scale = (target_w as f32 / tree_w)
                    .min(target_h as f32 / tree_h)
                    .max(0.1);
                let w = ((tree_w * scale).ceil() as u32).max(1);
                let h = ((tree_h * scale).ceil() as u32).max(1);
                let mut pixmap =
                    tiny_skia::Pixmap::new(w, h).ok_or(UnsupportedPrimitive::ImageDecode)?;
                let ts = tiny_skia::Transform::from_scale(w as f32 / tree_w, h as f32 / tree_h);
                resvg::render(tree, ts, &mut pixmap.as_mut());
                // `tiny_skia::Pixmap` already stores premultiplied RGBA8 bytes.
                DecodedImage {
                    key,
                    width: w,
                    height: h,
                    rgba_premul: Arc::new(pixmap.take()),
                }
            }
            ImageKind::Pdf(_) => return Err(UnsupportedPrimitive::PdfImage),
        };

        let arc = Arc::new(decoded);
        self.images.insert(key, arc.clone());
        Ok(arc)
    }
}

/// Converts a Typst [`Page`] into a resolution-independent [`PageScene`].
pub fn convert_page(
    fingerprint: u128,
    page: &Page,
    cache: &mut ConvertCache,
) -> Result<PageScene, UnsupportedPrimitive> {
    let size = page.frame.size();
    let background = match page.fill_or_white() {
        Some(Paint::Solid(c)) => to_alpha_color(&c),
        _ => AlphaColor::WHITE,
    };

    let mut ops = Vec::with_capacity(256);
    let root_ctx = FrameContext {
        transform: Affine::IDENTITY,
        container_transform: Affine::IDENTITY,
        container_size: size,
    };
    walk_frame(&page.frame, root_ctx, cache, &mut ops)?;

    Ok(PageScene {
        fingerprint,
        width_pt: size.x.to_pt(),
        height_pt: size.y.to_pt(),
        background,
        ops,
    })
}

#[derive(Clone, Copy)]
struct FrameContext {
    transform: Affine,
    container_transform: Affine,
    container_size: Size,
}

fn walk_frame(
    frame: &Frame,
    ctx: FrameContext,
    cache: &mut ConvertCache,
    ops: &mut Vec<PageOp>,
) -> Result<(), UnsupportedPrimitive> {
    for (pos, item) in frame.items() {
        let item_tf = ctx.transform * Affine::translate((pos.x.to_pt(), pos.y.to_pt()));
        match item {
            FrameItem::Group(group) => {
                let group_tf = item_tf * to_affine(group.transform);
                let has_clip = if let Some(clip_curve) = &group.clip {
                    let clip_path = convert_curve(clip_curve);
                    ops.push(PageOp::PushClip {
                        transform: group_tf,
                        path: clip_path,
                    });
                    true
                } else {
                    false
                };
                let child_ctx = FrameContext {
                    transform: group_tf,
                    container_transform: group_tf,
                    container_size: group.frame.size(),
                };
                walk_frame(&group.frame, child_ctx, cache, ops)?;
                if has_clip {
                    ops.push(PageOp::PopClip);
                }
            }
            FrameItem::Text(text) => {
                convert_text(text, item_tf, ctx, cache, ops)?;
            }
            FrameItem::Shape(shape, _) => {
                convert_shape(shape, item_tf, ctx, cache, ops)?;
            }
            FrameItem::Image(image, size, _) => {
                let decoded = cache.decode_image(image, *size)?;
                let quality = match image.scaling() {
                    Smart::Custom(ImageScaling::Pixelated) => ImageQuality::Low,
                    _ => ImageQuality::Medium,
                };
                ops.push(PageOp::DrawImage {
                    transform: item_tf,
                    width: size.x.to_pt(),
                    height: size.y.to_pt(),
                    quality,
                    image: decoded,
                });
            }
            FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
    Ok(())
}

fn convert_text(
    text: &TextItem,
    transform: Affine,
    ctx: FrameContext,
    cache: &mut ConvertCache,
    ops: &mut Vec<PageOp>,
) -> Result<(), UnsupportedPrimitive> {
    if text.glyphs.is_empty() {
        return Ok(());
    }

    // Verify all glyphs are standard outline glyphs; fall back to `typst-render` on COLR/SVG/bitmap emoji.
    let mut glyphs = Vec::with_capacity(text.glyphs.len());
    let mut x = Abs::zero();
    let mut y = Abs::zero();
    for g in &text.glyphs {
        if !should_outline(&text.font, GlyphId(g.id)) {
            return Err(UnsupportedPrimitive::ColorGlyph);
        }
        let gx = (x + g.x_offset.at(text.size)).to_pt() as f32;
        let gy = -(y + g.y_offset.at(text.size)).to_pt() as f32;
        glyphs.push(PageGlyph {
            id: u32::from(g.id),
            x: gx,
            y: gy,
        });
        x += g.x_advance.at(text.size);
        y += g.y_advance.at(text.size);
    }

    let item_size = Size::new(x.abs().max(text.size), text.size);
    let fill = convert_paint_brush(&text.fill, transform, ctx, item_size, None, true)?;
    let stroke = match &text.stroke {
        Some(st) if st.thickness.to_pt() > 0.0 => {
            let brush = convert_paint_brush(&st.paint, transform, ctx, item_size, None, true)?;
            Some(Box::new((to_kurbo_stroke(st), brush)))
        }
        _ => None,
    };

    let font = cache.font_data(&text.font);
    ops.push(PageOp::GlyphRun {
        transform,
        font,
        font_size: text.size.to_pt() as f32,
        fill,
        stroke,
        glyphs,
    });
    Ok(())
}

fn convert_shape(
    shape: &Shape,
    transform: Affine,
    ctx: FrameContext,
    cache: &mut ConvertCache,
    ops: &mut Vec<PageOp>,
) -> Result<(), UnsupportedPrimitive> {
    let path = match &shape.geometry {
        Geometry::Line(target) => {
            let mut p = BezPath::new();
            p.move_to(KPoint::ORIGIN);
            p.line_to(KPoint::new(target.x.to_pt(), target.y.to_pt()));
            p
        }
        Geometry::Rect(size) => {
            let w = size.x.to_pt();
            let h = size.y.to_pt();
            let rect = KRect::new(0.0, 0.0, w, h).abs();
            rect.to_path(0.1)
        }
        Geometry::Curve(curve) => convert_curve(curve),
    };

    if let Some(fill_paint) = &shape.fill {
        let fill_rule = match shape.fill_rule {
            FillRule::NonZero => Fill::NonZero,
            FillRule::EvenOdd => Fill::EvenOdd,
        };
        match fill_paint {
            Paint::Tiling(tiling) => {
                emit_tiling_fill(&path, transform, ctx, shape, tiling, cache, ops)?;
            }
            _ => {
                let bbox = shape.bbox(false);
                let item_size = bbox.size();
                let brush = convert_paint_brush(
                    fill_paint,
                    transform,
                    ctx,
                    item_size,
                    Some(bbox.min),
                    false,
                )?;
                ops.push(PageOp::FillPath {
                    transform,
                    fill_rule,
                    brush,
                    path: path.clone(),
                });
            }
        }
    }

    if let Some(st) = &shape.stroke
        && st.thickness.to_pt() > 0.0
    {
        let stroke = to_kurbo_stroke(st);
        match &st.paint {
            Paint::Tiling(_) => {
                // Rare tiling on stroke: fall back cleanly per-page rather than misrender.
                return Err(UnsupportedPrimitive::ComplexTextPaint);
            }
            paint => {
                let bbox = shape.bbox(matches!(paint, Paint::Gradient(_)));
                let item_size = bbox.size();
                let brush =
                    convert_paint_brush(paint, transform, ctx, item_size, Some(bbox.min), false)?;
                emit_stroke_path(transform, stroke, brush, path, ops);
            }
        }
    }

    Ok(())
}

/// Renders a Typst `Paint::Tiling` by clipping to `path` and tiling the pattern frame across `shape`'s bbox.
fn emit_tiling_fill(
    path: &BezPath,
    transform: Affine,
    ctx: FrameContext,
    shape: &Shape,
    tiling: &Tiling,
    cache: &mut ConvertCache,
    ops: &mut Vec<PageOp>,
) -> Result<(), UnsupportedPrimitive> {
    let step_x = (tiling.size().x + tiling.spacing().x).to_pt();
    let step_y = (tiling.size().y + tiling.spacing().y).to_pt();
    if step_x <= 0.01 || step_y <= 0.01 {
        return Ok(());
    }

    let bbox = shape.bbox(false);
    let min_x = bbox.min.x.to_pt();
    let min_y = bbox.min.y.to_pt();
    let max_x = bbox.max.x.to_pt();
    let max_y = bbox.max.y.to_pt();

    let cols = ((max_x - min_x) / step_x).ceil() as i32 + 2;
    let rows = ((max_y - min_y) / step_y).ceil() as i32 + 2;
    if cols.saturating_mul(rows) > 4096 {
        return Err(UnsupportedPrimitive::ComplexTextPaint);
    }

    let offset_x = tiling.offset().x.to_pt();
    let offset_y = tiling.offset().y.to_pt();
    let start_x = min_x + offset_x - step_x;
    let start_y = min_y + offset_y - step_y;

    ops.push(PageOp::PushClip {
        transform,
        path: path.clone(),
    });
    for row in 0..rows {
        let ty = start_y + f64::from(row) * step_y;
        if ty > max_y + step_y {
            break;
        }
        for col in 0..cols {
            let tx = start_x + f64::from(col) * step_x;
            if tx > max_x + step_x {
                break;
            }
            let tile_tf = transform * Affine::translate((tx, ty));
            let tile_ctx = FrameContext {
                transform: tile_tf,
                container_transform: tile_tf,
                container_size: tiling.size(),
            };
            walk_frame(tiling.frame(), tile_ctx, cache, ops)?;
        }
    }
    ops.push(PageOp::PopClip);
    let _ = ctx;
    Ok(())
}

fn convert_paint_brush(
    paint: &Paint,
    item_transform: Affine,
    ctx: FrameContext,
    item_size: Size,
    bbox_origin: Option<Point>,
    on_text: bool,
) -> Result<PageBrush, UnsupportedPrimitive> {
    match paint {
        Paint::Solid(color) => Ok(PageBrush::Solid(to_alpha_color(color))),
        Paint::Gradient(grad) => {
            let relative = grad.unwrap_relative(on_text);
            let (ref_size, brush_tf) = match relative {
                RelativeTo::Self_ => {
                    let origin = bbox_origin.unwrap_or_else(Point::zero);
                    (
                        item_size,
                        Affine::translate((origin.x.to_pt(), origin.y.to_pt())),
                    )
                }
                RelativeTo::Parent => {
                    let inv = item_transform.inverse();
                    (ctx.container_size, inv * ctx.container_transform)
                }
            };
            let w = ref_size.x.to_pt().abs().max(1e-3);
            let h = ref_size.y.to_pt().abs().max(1e-3);
            let gradient = convert_gradient(grad, w, h);
            Ok(PageBrush::Gradient {
                gradient: Box::new(gradient),
                transform: brush_tf,
            })
        }
        Paint::Tiling(_) => Err(UnsupportedPrimitive::ComplexTextPaint),
    }
}

fn convert_gradient(grad: &TypstGradient, w: f64, h: f64) -> Gradient {
    let raw_stops = grad.stops_ref();
    let mut stop_vec = Vec::with_capacity(raw_stops.len());
    for (color, offset) in raw_stops {
        stop_vec.push(ColorStop {
            offset: offset.get() as f32,
            color: DynamicColor::from_alpha_color(to_alpha_color(color)),
        });
    }
    let stops = ColorStops::from(stop_vec.as_slice());

    let kind = match grad {
        TypstGradient::Linear(linear) => {
            let angle =
                TypstGradient::correct_aspect_ratio(linear.angle, typst::layout::Ratio::new(w / h))
                    .to_rad();
            let (sin, cos) = angle.sin_cos();
            let len = (w * cos.abs() + h * sin.abs()) * 0.5;
            let cx = w * 0.5;
            let cy = h * 0.5;
            let start = KPoint::new(cx - cos * len, cy - sin * len);
            let end = KPoint::new(cx + cos * len, cy + sin * len);
            GradientKind::Linear(LinearGradientPosition::new(start, end))
        }
        TypstGradient::Radial(radial) => {
            let max_dim = w.max(h);
            let end_center = KPoint::new(radial.center.x.get() * w, radial.center.y.get() * h);
            let start_center = KPoint::new(
                radial.focal_center.x.get() * w,
                radial.focal_center.y.get() * h,
            );
            let end_radius = (radial.radius.get() * max_dim) as f32;
            let start_radius = (radial.focal_radius.get() * max_dim) as f32;
            GradientKind::Radial(RadialGradientPosition::new_two_point(
                start_center,
                start_radius.max(0.0),
                end_center,
                end_radius.max(1e-3),
            ))
        }
        TypstGradient::Conic(conic) => {
            let center = KPoint::new(conic.center.x.get() * w, conic.center.y.get() * h);
            let start_angle = conic.angle.to_rad() as f32;
            let end_angle = start_angle + std::f32::consts::TAU;
            GradientKind::Sweep(SweepGradientPosition::new(center, start_angle, end_angle))
        }
    };

    Gradient {
        kind,
        extend: Extend::Pad,
        stops,
        ..Default::default()
    }
}

fn convert_curve(curve: &Curve) -> BezPath {
    let mut path = BezPath::new();
    for item in &curve.0 {
        match item {
            CurveItem::Move(p) => path.move_to(KPoint::new(p.x.to_pt(), p.y.to_pt())),
            CurveItem::Line(p) => path.line_to(KPoint::new(p.x.to_pt(), p.y.to_pt())),
            CurveItem::Cubic(p1, p2, p3) => path.curve_to(
                KPoint::new(p1.x.to_pt(), p1.y.to_pt()),
                KPoint::new(p2.x.to_pt(), p2.y.to_pt()),
                KPoint::new(p3.x.to_pt(), p3.y.to_pt()),
            ),
            CurveItem::Close => path.close_path(),
        }
    }
    path
}

fn to_affine(t: Transform) -> Affine {
    Affine::new([
        t.sx.get(),
        t.ky.get(),
        t.kx.get(),
        t.sy.get(),
        t.tx.to_pt(),
        t.ty.to_pt(),
    ])
}

fn to_alpha_color(color: &Color) -> AlphaColor<Srgb> {
    let (r, g, b, a) = color.to_rgb().into_components();
    AlphaColor::new([r, g, b, a])
}

const ZERO_SEG_EPS: f64 = 1e-5;

/// Emits stroke operations for `path`, expanding zero-length dashed dashes and zero-length
/// subpaths with round/square caps into explicit filled geometry.
///
/// `vello 0.12.1`'s `PathEncoder` drops zero-length line segments (such as those produced by
/// `kurbo::dash` for CJK emphasis dots: `dash: (array: (0em, 1em), phase: 0.5em), cap: "round"`),
/// causing dotted underlines and zero-length capped dots to disappear on the GPU path.
fn emit_stroke_path(
    transform: Affine,
    mut stroke: Stroke,
    brush: PageBrush,
    path: BezPath,
    ops: &mut Vec<PageOp>,
) {
    let has_cap_geometry = stroke.start_cap != Cap::Butt || stroke.end_cap != Cap::Butt;
    let has_zero_dash = !stroke.dash_pattern.is_empty()
        && stroke
            .dash_pattern
            .iter()
            .step_by(2)
            .any(|&d| d <= ZERO_SEG_EPS);
    let needs_split = has_cap_geometry
        && (has_zero_dash
            || (stroke.dash_pattern.is_empty() && path_has_zero_length_subpath(&path)));

    if !needs_split {
        ops.push(PageOp::StrokePath {
            transform,
            stroke,
            brush,
            path,
        });
        return;
    }

    let (normal_path, caps_fill_path) = if stroke.dash_pattern.is_empty() {
        split_degenerate_subpaths(path.elements().iter().copied(), &stroke)
    } else {
        let dashed = kurbo::dash(
            path.elements().iter().copied(),
            stroke.dash_offset,
            &stroke.dash_pattern,
        );
        let split = split_degenerate_subpaths(dashed, &stroke);
        stroke.dash_pattern.clear();
        stroke.dash_offset = 0.0;
        split
    };

    if !normal_path.is_empty() && !caps_fill_path.is_empty() {
        ops.push(PageOp::StrokePath {
            transform,
            stroke,
            brush: brush.clone(),
            path: normal_path,
        });
        ops.push(PageOp::FillPath {
            transform,
            fill_rule: Fill::NonZero,
            brush,
            path: caps_fill_path,
        });
    } else if !normal_path.is_empty() {
        ops.push(PageOp::StrokePath {
            transform,
            stroke,
            brush,
            path: normal_path,
        });
    } else if !caps_fill_path.is_empty() {
        ops.push(PageOp::FillPath {
            transform,
            fill_rule: Fill::NonZero,
            brush,
            path: caps_fill_path,
        });
    }
}

fn seg_is_nonzero(p0: KPoint, pts: &[KPoint]) -> bool {
    pts.iter()
        .any(|p| (p.x - p0.x).abs() > ZERO_SEG_EPS || (p.y - p0.y).abs() > ZERO_SEG_EPS)
}

fn path_has_zero_length_subpath(path: &BezPath) -> bool {
    let mut start: Option<KPoint> = None;
    let mut cur = KPoint::ORIGIN;
    let mut has_draw = false;
    let mut has_nonzero = false;

    for &el in path.elements() {
        match el {
            PathEl::MoveTo(p) => {
                if has_draw && !has_nonzero {
                    return true;
                }
                start = Some(p);
                cur = p;
                has_draw = false;
                has_nonzero = false;
            }
            PathEl::LineTo(p1) => {
                has_draw = true;
                if seg_is_nonzero(cur, &[p1]) {
                    has_nonzero = true;
                }
                cur = p1;
            }
            PathEl::QuadTo(p1, p2) => {
                has_draw = true;
                if seg_is_nonzero(cur, &[p1, p2]) {
                    has_nonzero = true;
                }
                cur = p2;
            }
            PathEl::CurveTo(p1, p2, p3) => {
                has_draw = true;
                if seg_is_nonzero(cur, &[p1, p2, p3]) {
                    has_nonzero = true;
                }
                cur = p3;
            }
            PathEl::ClosePath => {
                if let Some(s) = start {
                    has_draw = true;
                    if seg_is_nonzero(cur, &[s]) {
                        has_nonzero = true;
                    }
                    if has_draw && !has_nonzero {
                        return true;
                    }
                    cur = s;
                }
                has_draw = false;
                has_nonzero = false;
            }
        }
    }
    has_draw && !has_nonzero
}

fn append_degenerate_cap(caps_fill_path: &mut BezPath, center: KPoint, stroke: &Stroke) {
    let radius = stroke.width * 0.5;
    if radius <= 0.0 || !radius.is_finite() {
        return;
    }
    // Typst `FixedStroke` uses a single `cap` for both ends; handle asymmetric caps defensively.
    let cap = if stroke.start_cap != Cap::Butt {
        stroke.start_cap
    } else {
        stroke.end_cap
    };
    match cap {
        Cap::Round => {
            for el in Circle::new(center, radius).path_elements(0.001) {
                caps_fill_path.push(el);
            }
        }
        Cap::Square => {
            let rect = KRect::from_center_size(center, (stroke.width, stroke.width));
            for el in rect.path_elements(0.01) {
                caps_fill_path.push(el);
            }
        }
        Cap::Butt => {}
    }
}

fn split_degenerate_subpaths(
    elements: impl IntoIterator<Item = PathEl>,
    stroke: &Stroke,
) -> (BezPath, BezPath) {
    let mut normal_path = BezPath::new();
    let mut caps_fill_path = BezPath::new();
    let mut subpath: Vec<PathEl> = Vec::new();
    let mut start: Option<KPoint> = None;
    let mut cur = KPoint::ORIGIN;
    let mut has_draw = false;
    let mut has_nonzero = false;

    let flush = |subpath: &mut Vec<PathEl>,
                 start: Option<KPoint>,
                 has_draw: &mut bool,
                 has_nonzero: &mut bool,
                 normal_path: &mut BezPath,
                 caps_fill_path: &mut BezPath| {
        if *has_nonzero {
            for &el in subpath.iter() {
                normal_path.push(el);
            }
        } else if *has_draw && let Some(center) = start {
            append_degenerate_cap(caps_fill_path, center, stroke);
        }
        subpath.clear();
        *has_draw = false;
        *has_nonzero = false;
    };

    for el in elements {
        match el {
            PathEl::MoveTo(p) => {
                flush(
                    &mut subpath,
                    start,
                    &mut has_draw,
                    &mut has_nonzero,
                    &mut normal_path,
                    &mut caps_fill_path,
                );
                start = Some(p);
                cur = p;
                subpath.push(el);
            }
            PathEl::LineTo(p1) => {
                if start.is_none() {
                    start = Some(cur);
                    subpath.push(PathEl::MoveTo(cur));
                }
                has_draw = true;
                if seg_is_nonzero(cur, &[p1]) {
                    has_nonzero = true;
                }
                cur = p1;
                subpath.push(el);
            }
            PathEl::QuadTo(p1, p2) => {
                if start.is_none() {
                    start = Some(cur);
                    subpath.push(PathEl::MoveTo(cur));
                }
                has_draw = true;
                if seg_is_nonzero(cur, &[p1, p2]) {
                    has_nonzero = true;
                }
                cur = p2;
                subpath.push(el);
            }
            PathEl::CurveTo(p1, p2, p3) => {
                if start.is_none() {
                    start = Some(cur);
                    subpath.push(PathEl::MoveTo(cur));
                }
                has_draw = true;
                if seg_is_nonzero(cur, &[p1, p2, p3]) {
                    has_nonzero = true;
                }
                cur = p3;
                subpath.push(el);
            }
            PathEl::ClosePath => {
                if let Some(s) = start {
                    has_draw = true;
                    if seg_is_nonzero(cur, &[s]) {
                        has_nonzero = true;
                    }
                    subpath.push(el);
                    flush(
                        &mut subpath,
                        Some(s),
                        &mut has_draw,
                        &mut has_nonzero,
                        &mut normal_path,
                        &mut caps_fill_path,
                    );
                    cur = s;
                }
            }
        }
    }

    flush(
        &mut subpath,
        start,
        &mut has_draw,
        &mut has_nonzero,
        &mut normal_path,
        &mut caps_fill_path,
    );

    (normal_path, caps_fill_path)
}

fn to_kurbo_stroke(st: &FixedStroke) -> Stroke {
    let cap = match st.cap {
        LineCap::Butt => Cap::Butt,
        LineCap::Round => Cap::Round,
        LineCap::Square => Cap::Square,
    };
    let join = match st.join {
        LineJoin::Miter => Join::Miter,
        LineJoin::Round => Join::Round,
        LineJoin::Bevel => Join::Bevel,
    };
    let mut stroke = Stroke::new(st.thickness.to_pt())
        .with_caps(cap)
        .with_join(join)
        .with_miter_limit(st.miter_limit.get());
    if let Some(DashPattern { array, phase }) = &st.dash
        && !array.is_empty()
    {
        let len = if array.len() % 2 == 1 {
            array.len() * 2
        } else {
            array.len()
        };
        let pattern: Dashes = array
            .iter()
            .map(|d| d.to_pt().max(0.0))
            .cycle()
            .take(len)
            .collect();
        let period: f64 = pattern.iter().sum();
        let phase_pt = phase.to_pt();
        if period > 0.0 && period.is_finite() && phase_pt.is_finite() {
            stroke = stroke.with_dashes(phase_pt, pattern);
        }
    }
    stroke
}

fn premultiply_rgba_in_place(bytes: &mut [u8]) {
    for px in bytes.chunks_exact_mut(4) {
        let a = u16::from(px[3]);
        if a == 255 {
            continue;
        }
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else {
            px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
            px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
            px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, FontOptions};

    #[test]
    fn zero_length_dotted_dash_emits_filled_circles_for_each_dot() {
        // Mirrors `cnoi-classic.typ`'s CJK emphasis underline:
        // 4 Chinese chars (4 * 12pt = 48pt), dash = (0pt, 12pt), phase = 6pt, round cap.
        let mut line = BezPath::new();
        line.move_to(KPoint::new(0.0, 0.0));
        line.line_to(KPoint::new(48.0, 0.0));

        let stroke = Stroke::new(1.2)
            .with_caps(Cap::Round)
            .with_dashes(6.0, [0.0, 12.0]);
        let brush = PageBrush::Solid(AlphaColor::BLACK);
        let mut ops = Vec::new();
        emit_stroke_path(Affine::IDENTITY, stroke, brush, line, &mut ops);

        assert_eq!(ops.len(), 1, "expected single batched FillPath for dots");
        let PageOp::FillPath { path, .. } = &ops[0] else {
            panic!("expected FillPath, got {:?}", ops[0]);
        };

        let mut centers = Vec::new();
        let mut subpaths = 0usize;
        for el in path.elements() {
            if matches!(el, PathEl::MoveTo(_)) {
                subpaths += 1;
            }
        }
        assert_eq!(subpaths, 4, "expected 4 circular dot subpaths");

        // Compute bbox of each circle subpath by splitting on MoveTo.
        let mut cur = BezPath::new();
        for &el in path.elements() {
            if matches!(el, PathEl::MoveTo(_)) && !cur.is_empty() {
                centers.push(cur.bounding_box().center());
                cur = BezPath::new();
            }
            cur.push(el);
        }
        if !cur.is_empty() {
            centers.push(cur.bounding_box().center());
        }

        let expected_x = [6.0, 18.0, 30.0, 42.0];
        assert_eq!(centers.len(), expected_x.len());
        for (c, &ex) in centers.iter().zip(&expected_x) {
            assert!((c.x - ex).abs() < 1e-3, "dot x {} != {}", c.x, ex);
            assert!(c.y.abs() < 1e-3, "dot y {} != 0", c.y);
        }

        // Verify Vello actually encodes path segments for these dots (unlike raw `scene.stroke`,
        // which drops zero-length dash segments to 0 encoded segments).
        let dot_scene = PageScene {
            fingerprint: 0,
            width_pt: 60.0,
            height_pt: 20.0,
            background: AlphaColor::WHITE,
            ops,
        };
        let vello_scene = crate::vello::build_vello_scene(&dot_scene);
        // Background fill + clip rect = 2 paths; dots add the 3rd path with 4*4 cubic segments.
        assert!(
            vello_scene.encoding().n_paths >= 3,
            "expected dots encoded as a Vello path, got n_paths={}",
            vello_scene.encoding().n_paths
        );
        assert!(
            vello_scene.encoding().n_path_segments >= 16,
            "expected >= 16 cubic segments for 4 circular dots, got {}",
            vello_scene.encoding().n_path_segments
        );
    }

    #[test]
    fn mixed_dash_and_dot_splits_stroke_and_dot_fill() {
        // Dash-dot pattern: 8pt dash, 4pt gap, 0pt dot, 4pt gap (period = 16pt).
        let mut line = BezPath::new();
        line.move_to(KPoint::new(0.0, 0.0));
        line.line_to(KPoint::new(32.0, 0.0));

        let stroke = Stroke::new(1.0)
            .with_caps(Cap::Round)
            .with_dashes(0.0, [8.0, 4.0, 0.0, 4.0]);
        let brush = PageBrush::Solid(AlphaColor::BLACK);
        let mut ops = Vec::new();
        emit_stroke_path(Affine::IDENTITY, stroke, brush, line, &mut ops);

        assert_eq!(ops.len(), 2, "expected normal StrokePath + dot FillPath");
        assert!(matches!(
            &ops[0],
            PageOp::StrokePath { stroke, .. } if stroke.dash_pattern.is_empty()
        ));
        assert!(matches!(&ops[1], PageOp::FillPath { .. }));
    }

    #[test]
    fn cnoi_classic_dotted_emphasis_converts_dots_to_vello_fill_ops() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut engine = Engine::new(&FontOptions::from_env(), Some(root));
        engine.set_main(
            r##"#import "/xcpc/defaults.typ": section, samples, subsection, runin
#import "/templates/cnoi-classic.typ" as __xcpc_tpl
#import "/templates/cnoi-classic.typ": *
#__xcpc_tpl.render((
  name: "NOI 模拟赛",
  language: "chinese",
  book: "statements",
  single: true,
  options: (
    "cover": "off",
    "dotted-emphasis": true,
  ),
  problems: ((
    id: "a",
    label: "A",
    title: "测试题",
    body: [其子树内的*不同颜色的个数*位于区间 $[l_i, r_i]$ 内。],
  ),),
))
"##,
        );
        let compiled = engine.compile().expect("cnoi-classic compile failed");
        let page = compiled.document.pages().first().expect("expected 1 page");
        let mut cache = ConvertCache::default();
        let scene = convert_page(1, page, &mut cache).expect("page must convert to Vello vector");

        // "不同颜色的个数" = 7 CJK characters -> 7 filled circular emphasis dots.
        let dot_fill_subpaths: usize = scene
            .ops
            .iter()
            .filter_map(|op| match op {
                PageOp::FillPath { path, .. } => {
                    let count = path
                        .elements()
                        .iter()
                        .filter(|el| matches!(el, PathEl::MoveTo(_)))
                        .count();
                    (count == 7).then_some(count)
                }
                _ => None,
            })
            .sum();
        assert_eq!(
            dot_fill_subpaths, 7,
            "expected 7 emphasis dots converted to FillPath, ops: {:?}",
            scene.ops
        );
    }

    #[test]
    fn zero_length_undashed_subpath_with_square_cap_emits_square_fill() {
        let mut path = BezPath::new();
        path.move_to(KPoint::new(10.0, 20.0));
        path.line_to(KPoint::new(10.0, 20.0));

        let stroke = Stroke::new(2.0).with_caps(Cap::Square);
        let brush = PageBrush::Solid(AlphaColor::BLACK);
        let mut ops = Vec::new();
        emit_stroke_path(Affine::IDENTITY, stroke, brush, path, &mut ops);

        assert_eq!(ops.len(), 1);
        let PageOp::FillPath { path, .. } = &ops[0] else {
            panic!("expected FillPath, got {:?}", ops[0]);
        };
        let bbox = path.bounding_box();
        assert!((bbox.x0 - 9.0).abs() < 1e-6);
        assert!((bbox.y0 - 19.0).abs() < 1e-6);
        assert!((bbox.x1 - 11.0).abs() < 1e-6);
        assert!((bbox.y1 - 21.0).abs() < 1e-6);
    }
}
