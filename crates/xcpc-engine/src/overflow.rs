//! Content past the text area: what the template declares as `<xcpc-text-area>`
//! (left, top, width, height) against where each page's text, shapes and pictures
//! draw. Running heads and feet sit above and below the area and are not checked
//! downwards; nothing may stick out sideways or run off the bottom.

use std::collections::HashSet;

use typst::foundations::{Label, Selector, Value};
use typst::introspection::Introspector;
use typst::layout::{Abs, Frame, FrameItem, Point, Transform};
use typst::syntax::Span;
use typst::utils::PicoStr;
use typst_layout::{Page, PagedDocument};

/// How far past an edge counts (points): rules meet the edge exactly.
const SLACK: f64 = 0.5;

/// Typst hangs punctuation and hyphens into the margin (`text.overhang`), by part of
/// an em: text counts as past an edge beyond half an em.
const OVERHANG: f64 = 0.5;

pub struct Overflow {
    /// The page, 1-based.
    pub page: usize,
    pub message: String,
    /// What overflows first on it.
    pub span: Span,
}

/// Revision-local cache of zero-overflow page fingerprints under a given `<xcpc-text-area>`.
///
/// Only pages with zero overflows are cached; pages with any overflow warning are never
/// cached so their reported spans and 1-based page numbers are always recomputed accurately
/// after byte-offset or pagination shifts.
#[derive(Default)]
pub(crate) struct OverflowCache {
    text_area: [u64; 4],
    clean_pages: HashSet<u128>,
    #[cfg(test)]
    walked_pages: usize,
}

impl OverflowCache {
    pub(crate) fn clear(&mut self) {
        self.text_area = [0; 4];
        self.clean_pages.clear();
        #[cfg(test)]
        {
            self.walked_pages = 0;
        }
    }
}

#[cfg(test)]
pub fn check(document: &PagedDocument) -> Vec<Overflow> {
    let mut cache = OverflowCache::default();
    check_cached(document, &mut cache).0
}

/// Checks `document` for overflows, skipping frame walks on pages whose visual fingerprint
/// matched a zero-overflow page from the previous compile under the same text area.
///
/// Also returns the computed per-page visual fingerprints when `<xcpc-text-area>` is present
/// so [`crate::Compiled::page_fingerprint`] can reuse them without walking frames again.
pub(crate) fn check_cached(
    document: &PagedDocument,
    cache: &mut OverflowCache,
) -> (Vec<Overflow>, Option<Vec<u128>>) {
    #[cfg(test)]
    {
        cache.walked_pages = 0;
    }
    let Some(area) = text_area(document) else {
        cache.clear();
        return (Vec::new(), None);
    };
    let area_bits = area.map(f64::to_bits);
    if cache.text_area != area_bits {
        cache.clean_pages.clear();
        cache.text_area = area_bits;
    }

    let pages = document.pages();
    let mut out = Vec::new();
    let mut fingerprints = Vec::with_capacity(pages.len());
    let mut next_clean = HashSet::with_capacity(pages.len());
    for (i, page) in pages.iter().enumerate() {
        let fp = crate::fingerprint::page(page);
        fingerprints.push(fp);
        if cache.clean_pages.contains(&fp) {
            next_clean.insert(fp);
            continue;
        }
        #[cfg(test)]
        {
            cache.walked_pages += 1;
        }
        let before = out.len();
        check_page(page, i + 1, area, &mut out);
        if out.len() == before {
            next_clean.insert(fp);
        }
    }
    cache.clean_pages = next_clean;
    (out, Some(fingerprints))
}

fn check_page(page: &Page, page_number: usize, area: [f64; 4], out: &mut Vec<Overflow>) {
    let [left, top, width, height] = area;
    let (right, bottom) = (left + width, top + height);
    let mut leaves = Vec::new();
    walk(&page.frame, Transform::identity(), &mut leaves);
    let mut worst: [(f64, Span); 3] = [(0.0, Span::detached()); 3];
    for (b, span, em) in leaves {
        let over = [
            left - b[0],
            b[2] - right,
            if b[1] < bottom { b[3] - bottom } else { 0.0 },
        ];
        let slack = SLACK.max(OVERHANG * em);
        for (w, o) in worst.iter_mut().zip(over) {
            if o > slack && o > w.0 {
                *w = (o, span);
            }
        }
    }
    for (side, (by, span)) in ["left", "right", "bottom"].iter().zip(worst) {
        if by > 0.0 {
            out.push(Overflow {
                page: page_number,
                message: format!(
                    "content runs {by:.1}pt past the {side} edge of the text on page {page_number}"
                ),
                span,
            });
        }
    }
}

/// `[left, top, width, height]` in points, from the template's metadata.
fn text_area(document: &PagedDocument) -> Option<[f64; 4]> {
    let label = Label::new(PicoStr::intern("xcpc-text-area"))?;
    let found = document.introspector().query(&Selector::Label(label));
    let Value::Dict(dict) = found.first()?.get_by_name("value").ok()? else {
        return None;
    };
    let get = |key: &str| match dict.get(key).ok()? {
        Value::Length(l) => Some(l.abs.to_pt()),
        _ => None,
    };
    Some([get("left")?, get("top")?, get("width")?, get("height")?])
}

/// The boxes (`[x0, y0, x1, y1]` in points) of what `frame` draws, with their spans
/// and, for text, its size (else zero).
fn walk(frame: &Frame, ts: Transform, out: &mut Vec<([f64; 4], Span, f64)>) {
    for (pos, item) in frame.items() {
        let at = ts.pre_concat(Transform::translate(pos.x, pos.y));
        let mut em = 0.0;
        let (local, span) = match item {
            FrameItem::Group(group) => {
                walk(&group.frame, at.pre_concat(group.transform), out);
                continue;
            }
            FrameItem::Text(text) => {
                let size = text.size;
                let width: Abs = text.glyphs.iter().map(|g| g.x_advance.at(size)).sum();
                let (ascent, descent) =
                    (text.font.metrics().ascender, text.font.metrics().descender);
                let r = [
                    0.0,
                    -ascent.at(size).to_pt(),
                    width.to_pt(),
                    -descent.at(size).to_pt(),
                ];
                let span = text.glyphs.first().map_or(Span::detached(), |g| g.span.0);
                em = size.to_pt();
                (r, span)
            }
            FrameItem::Shape(shape, span) => {
                let b = shape.bbox(false);
                (
                    [
                        b.min.x.to_pt(),
                        b.min.y.to_pt(),
                        b.max.x.to_pt(),
                        b.max.y.to_pt(),
                    ],
                    *span,
                )
            }
            FrameItem::Image(_, size, span) => ([0.0, 0.0, size.x.to_pt(), size.y.to_pt()], *span),
            FrameItem::Link(..) | FrameItem::Tag(_) => continue,
        };
        out.push((transformed(local, at), span, em));
    }
}

fn transformed(r: [f64; 4], ts: Transform) -> [f64; 4] {
    let mut out = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (x, y) in [(r[0], r[1]), (r[2], r[1]), (r[0], r[3]), (r[2], r[3])] {
        let p = Point::new(Abs::pt(x), Abs::pt(y)).transform_inf(ts);
        out = [
            out[0].min(p.x.to_pt()),
            out[1].min(p.y.to_pt()),
            out[2].max(p.x.to_pt()),
            out[3].max(p.y.to_pt()),
        ];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, FontOptions};

    fn compile_doc(source: &str) -> PagedDocument {
        let mut engine = Engine::new(&FontOptions::default(), None);
        engine.set_main(source);
        engine
            .compile()
            .expect("valid typst test document")
            .document
    }

    #[test]
    fn no_text_area_metadata_returns_no_overflows() {
        let doc = compile_doc(
            "#set page(width: 100pt, height: 100pt, margin: 10pt)\n#rect(width: 200pt, height: 10pt)",
        );
        assert!(check(&doc).is_empty());
    }

    #[test]
    fn in_bounds_content_reports_no_overflow() {
        let doc = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 160pt)) <xcpc-text-area>
#rect(width: 120pt, height: 40pt)
"#,
        );
        assert!(check(&doc).is_empty());
    }

    #[test]
    fn detects_right_left_and_bottom_overflows() {
        let right = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 160pt)) <xcpc-text-area>
#rect(width: 180pt, height: 10pt)
"#,
        );
        let right_over = check(&right);
        assert_eq!(right_over.len(), 1);
        assert_eq!(right_over[0].page, 1);
        assert!(right_over[0].message.contains("right"));

        let left = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 160pt)) <xcpc-text-area>
#move(dx: -15pt, rect(width: 40pt, height: 10pt))
"#,
        );
        let left_over = check(&left);
        assert_eq!(left_over.len(), 1);
        assert_eq!(left_over[0].page, 1);
        assert!(left_over[0].message.contains("left"));

        let bottom = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 100pt)) <xcpc-text-area>
#place(top + left, dy: 90pt, rect(width: 40pt, height: 30pt))
"#,
        );
        let bottom_over = check(&bottom);
        assert_eq!(bottom_over.len(), 1);
        assert_eq!(bottom_over[0].page, 1);
        assert!(bottom_over[0].message.contains("bottom"));
    }

    #[test]
    fn ignores_footer_starting_below_text_area_bottom() {
        let doc = compile_doc(
            r#"
#set page(
  width: 200pt,
  height: 200pt,
  margin: (x: 20pt, top: 20pt, bottom: 40pt),
  footer: rect(width: 80pt, height: 6pt),
)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 140pt)) <xcpc-text-area>
#rect(width: 80pt, height: 20pt)
"#,
        );
        assert!(check(&doc).is_empty());
    }

    #[test]
    fn reports_overflow_on_second_page() {
        let doc = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 160pt)) <xcpc-text-area>
#rect(width: 100pt, height: 20pt)
#pagebreak()
#rect(width: 185pt, height: 20pt)
"#,
        );
        let overs = check(&doc);
        assert_eq!(overs.len(), 1);
        assert_eq!(overs[0].page, 2);
        assert!(overs[0].message.contains("page 2"));
    }

    #[test]
    fn transformed_applies_translation_to_bounds() {
        let bounds = transformed(
            [1.0, 2.0, 11.0, 22.0],
            Transform::translate(Abs::pt(5.0), Abs::pt(-3.0)),
        );
        assert!((bounds[0] - 6.0).abs() < 1e-6);
        assert!((bounds[1] - (-1.0)).abs() < 1e-6);
        assert!((bounds[2] - 16.0).abs() < 1e-6);
        assert!((bounds[3] - 19.0).abs() < 1e-6);
    }

    #[test]
    fn check_cached_skips_unchanged_clean_pages_and_rewalks_overflowing_pages() {
        let mut cache = OverflowCache::default();
        let doc1 = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 160pt)) <xcpc-text-area>
#rect(width: 80pt, height: 20pt)
#pagebreak()
#rect(width: 100pt, height: 20pt)
#pagebreak()
#rect(width: 185pt, height: 20pt)
"#,
        );
        let (overs1, fps1) = check_cached(&doc1, &mut cache);
        assert_eq!(cache.walked_pages, 3);
        assert_eq!(overs1.len(), 1);
        assert_eq!(overs1[0].page, 3);
        assert_eq!(fps1.as_ref().map(Vec::len), Some(3));

        // Edit only page 1 (inserting comments/text shifts spans of pages 2 and 3,
        // while page 2 remains visually identical and page 3 still overflows).
        let doc2 = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 160pt, height: 160pt)) <xcpc-text-area>
// extra comment to shift byte offsets
#rect(width: 90pt, height: 20pt)
#pagebreak()
#rect(width: 100pt, height: 20pt)
#pagebreak()
#rect(width: 185pt, height: 20pt)
"#,
        );
        let (overs2, _) = check_cached(&doc2, &mut cache);
        // Page 1 changed (walked), page 2 was clean & unchanged (skipped!),
        // page 3 had an overflow previously (always re-walked!).
        assert_eq!(cache.walked_pages, 2);
        assert_eq!(overs2.len(), 1);
        assert_eq!(overs2[0].page, 3);
        // Span must reflect the shifted byte offset in doc2, not stale doc1.
        assert_ne!(overs2[0].span, Span::detached());

        // Changing text area invalidates all cached clean pages.
        let doc3 = compile_doc(
            r#"
#set page(width: 200pt, height: 200pt, margin: 20pt)
#metadata((left: 20pt, top: 20pt, width: 95pt, height: 160pt)) <xcpc-text-area>
// extra comment to shift byte offsets
#rect(width: 90pt, height: 20pt)
#pagebreak()
#rect(width: 100pt, height: 20pt)
#pagebreak()
#rect(width: 185pt, height: 20pt)
"#,
        );
        let (overs3, _) = check_cached(&doc3, &mut cache);
        assert_eq!(cache.walked_pages, 3);
        assert_eq!(overs3.len(), 2);
        assert_eq!(overs3[0].page, 2);
        assert_eq!(overs3[1].page, 3);
    }
}
