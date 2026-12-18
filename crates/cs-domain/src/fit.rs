//! The "fit" rule (owner decision, ADR-0013): everything must fit in the frame and chord labels
//! must not overlap. The editor prevents violating edits; this module lets every other path
//! (import, sync, stage load) enforce the same rule.
//!
//! Callers supply a [`TextMetrics`] implementation: [`crate::metrics::ArimoMetrics`] (the bundled
//! stage font, generated from the font files) in production, deterministic fakes in tests. All
//! geometry is in canvas pixels with the layout model of the renderer (`@cs/renderer`):
//!
//! - a line is as wide as the sum of its spans' widths (no wrapping, no padding, no kerning);
//! - flow (lyrics) lines start [`FLOW_INSET_X_PX`] from the left canvas edge, so their usable
//!   width is the canvas width minus the inset; text box lines start at the element's left edge
//!   (no inset, top-aligned);
//! - a line is `line height` tall, plus one chord row above it if it has chords; the chord row is
//!   `line height × CHORD_ROW_HEIGHT_FACTOR`;
//! - a chord label starts at the width of the line text before its anchor and is
//!   `text_width(symbol, bold = true, font size × CHORD_FONT_SIZE_FACTOR)` wide;
//! - flow pages stack all lyrics blocks without gaps inside the design canvas; a text box's
//!   lines must fit inside the element.
//! - every canvas element must lie entirely inside the design canvas and be at least
//!   [`MIN_ELEMENT_SIZE_PX`] wide and tall (M3.6a: a smaller element cannot be seen or grabbed
//!   on the stage; a fit rule, not a structural one, so older repositories stay readable and
//!   such pages are only listed as not fitting).

use crate::document::{Block, ElementKind, Line};
use crate::page::Page;

/// Chord label font size relative to the page font size.
pub const CHORD_FONT_SIZE_FACTOR: f32 = 0.8;
/// Height of the chord row above a line, relative to the line height.
pub const CHORD_ROW_HEIGHT_FACTOR: f32 = 0.8;
/// Left inset of flow (lyrics) content in canvas px: the legacy stage layout starts text a few
/// pixels from the left edge. Must equal `legacyTheme.flowInsetXPx` in
/// `packages/renderer/src/theme.ts`.
pub const FLOW_INSET_X_PX: f32 = 3.0;
/// Floating-point tolerance in canvas pixels for all comparisons (absorbs rounding noise, far
/// below one device pixel).
pub const FIT_TOLERANCE_PX: f32 = 0.01;
/// Smallest width and height of a canvas element in canvas pixels (M3.6a).
pub const MIN_ELEMENT_SIZE_PX: u32 = 8;

/// Font measurement supplied by the caller. Must be deterministic for the same input.
pub trait TextMetrics {
    /// Advance width of `text` in canvas pixels.
    fn text_width(&self, text: &str, bold: bool, font_size_px: f32) -> f32;
    /// Natural line height in canvas pixels.
    fn line_height(&self, font_size_px: f32) -> f32;
}

/// One fit violation, located like a validation error (`page.document.blocks[0].lines[3]`).
#[derive(Debug, Clone, PartialEq)]
pub struct FitViolation {
    pub path: String,
    pub kind: FitViolationKind,
}

/// What does not fit.
#[derive(Debug, Clone, PartialEq)]
pub enum FitViolationKind {
    /// Line text wider than the available width.
    LineTooWide { width: f32, available: f32 },
    /// Lines (plus chord rows) taller than the available height.
    TooTall { height: f32, available: f32 },
    /// This chord's label overlaps the label of chord `other_chord` (index in the same line).
    ChordsOverlap { other_chord: usize },
    /// Chord label extends past the right edge.
    ChordPastRightEdge { right: f32, available: f32 },
    /// Canvas element (any kind) not fully inside the display frame; values in canvas px.
    OutsideFrame {
        right: u64,
        bottom: u64,
        width: u32,
        height: u32,
    },
    /// Canvas element narrower or lower than [`MIN_ELEMENT_SIZE_PX`]; values in canvas px.
    ElementTooSmall { w: u32, h: u32, min: u32 },
}

/// Checks the fit rule for a page; an empty result means the page fits.
#[must_use]
pub fn check_fit(page: &Page, metrics: &dyn TextMetrics) -> Vec<FitViolation> {
    // Font sizes are validated to 1..=1080 px, exactly representable as f32.
    #[allow(clippy::cast_precision_loss)]
    let font_size = page.style.font_size_px as f32;
    #[allow(clippy::cast_precision_loss)]
    let line_height = page
        .style
        .line_height_px
        .map_or_else(|| metrics.line_height(font_size), |lh| lh as f32);
    let ctx = Ctx {
        metrics,
        font_size,
        line_height,
    };
    #[allow(clippy::cast_precision_loss)]
    let (canvas_w, canvas_h) = (page.design.width as f32, page.design.height as f32);

    let flow_w = (canvas_w - FLOW_INSET_X_PX).max(0.0);
    let mut out = Vec::new();
    let mut flow_height = 0.0_f32;
    for (i, block) in page.document.blocks.iter().enumerate() {
        let bp = format!("page.document.blocks[{i}]");
        match block {
            Block::Lyrics { lines } => {
                for (j, line) in lines.iter().enumerate() {
                    ctx.check_line(line, flow_w, &format!("{bp}.lines[{j}]"), &mut out);
                }
                flow_height += ctx.lines_height(lines);
            }
            Block::Canvas { elements } => {
                for (k, el) in elements.iter().enumerate() {
                    let ep = format!("{bp}.elements[{k}]");
                    let right = u64::from(el.x) + u64::from(el.w);
                    let bottom = u64::from(el.y) + u64::from(el.h);
                    if right > u64::from(page.design.width)
                        || bottom > u64::from(page.design.height)
                    {
                        out.push(FitViolation {
                            path: ep.clone(),
                            kind: FitViolationKind::OutsideFrame {
                                right,
                                bottom,
                                width: page.design.width,
                                height: page.design.height,
                            },
                        });
                    }
                    if el.w < MIN_ELEMENT_SIZE_PX || el.h < MIN_ELEMENT_SIZE_PX {
                        out.push(FitViolation {
                            path: ep.clone(),
                            kind: FitViolationKind::ElementTooSmall {
                                w: el.w,
                                h: el.h,
                                min: MIN_ELEMENT_SIZE_PX,
                            },
                        });
                    }
                    let ElementKind::TextBox { lines } = &el.kind else {
                        continue;
                    };
                    #[allow(clippy::cast_precision_loss)]
                    let (w, h) = (el.w as f32, el.h as f32);
                    for (j, line) in lines.iter().enumerate() {
                        ctx.check_line(line, w, &format!("{ep}.kind.lines[{j}]"), &mut out);
                    }
                    let height = ctx.lines_height(lines);
                    if height > h + FIT_TOLERANCE_PX {
                        out.push(FitViolation {
                            path: ep,
                            kind: FitViolationKind::TooTall {
                                height,
                                available: h,
                            },
                        });
                    }
                }
            }
        }
    }
    if flow_height > canvas_h + FIT_TOLERANCE_PX {
        out.push(FitViolation {
            path: "page.document".into(),
            kind: FitViolationKind::TooTall {
                height: flow_height,
                available: canvas_h,
            },
        });
    }
    out
}

struct Ctx<'a> {
    metrics: &'a dyn TextMetrics,
    font_size: f32,
    line_height: f32,
}

impl Ctx<'_> {
    fn lines_height(&self, lines: &[Line]) -> f32 {
        lines
            .iter()
            .map(|l| {
                if l.chords.is_empty() {
                    self.line_height
                } else {
                    self.line_height * (1.0 + CHORD_ROW_HEIGHT_FACTOR)
                }
            })
            .sum()
    }

    /// Width of the line text before UTF-16 offset `at` (clamped to the line; an offset inside
    /// a surrogate pair rounds down).
    fn prefix_width(&self, line: &Line, at: usize) -> f32 {
        let mut remaining = at;
        let mut width = 0.0;
        for span in &line.spans {
            let prefix = utf16_prefix(&span.text, remaining);
            width += self.metrics.text_width(prefix, span.bold, self.font_size);
            if prefix.len() < span.text.len() {
                break;
            }
            remaining -= prefix.encode_utf16().count();
        }
        width
    }

    fn check_line(&self, line: &Line, available: f32, path: &str, out: &mut Vec<FitViolation>) {
        let width: f32 = line
            .spans
            .iter()
            .map(|s| self.metrics.text_width(&s.text, s.bold, self.font_size))
            .sum();
        if width > available + FIT_TOLERANCE_PX {
            out.push(FitViolation {
                path: path.to_owned(),
                kind: FitViolationKind::LineTooWide { width, available },
            });
        }

        let chord_size = self.font_size * CHORD_FONT_SIZE_FACTOR;
        let mut labels: Vec<(usize, f32, f32)> = line
            .chords
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let x = self.prefix_width(line, c.at as usize);
                let w = self.metrics.text_width(&c.symbol, true, chord_size);
                (k, x, x + w)
            })
            .collect();
        for &(k, _, right) in &labels {
            if right > available + FIT_TOLERANCE_PX {
                out.push(FitViolation {
                    path: format!("{path}.chords[{k}]"),
                    kind: FitViolationKind::ChordPastRightEdge { right, available },
                });
            }
        }
        // Sweep left to right; a label overlaps if it starts before the furthest right edge so
        // far. Touching labels are fine.
        labels.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let mut furthest: Option<(usize, f32)> = None;
        for &(k, x, right) in &labels {
            if let Some((other, edge)) = furthest {
                if x < edge - FIT_TOLERANCE_PX {
                    out.push(FitViolation {
                        path: format!("{path}.chords[{k}]"),
                        kind: FitViolationKind::ChordsOverlap { other_chord: other },
                    });
                }
                if right > edge {
                    furthest = Some((k, right));
                }
            } else {
                furthest = Some((k, right));
            }
        }
    }
}

/// Longest prefix of `text` with at most `units` UTF-16 code units.
fn utf16_prefix(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (byte, ch) in text.char_indices() {
        if used + ch.len_utf16() > units {
            return &text[..byte];
        }
        used += ch.len_utf16();
    }
    text
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::document::tests::{line, span};
    use crate::document::{Chord, ElementKind};
    use crate::page::tests::{canvas_page, element, flow_page};

    /// Deterministic monospace metrics: regular glyphs 0.5 × size, bold 0.6 × size; line height
    /// 1.2 × size.
    pub(crate) struct Mono;

    impl TextMetrics for Mono {
        fn text_width(&self, text: &str, bold: bool, font_size_px: f32) -> f32 {
            #[allow(clippy::cast_precision_loss)]
            let n = text.chars().count() as f32;
            n * font_size_px * if bold { 0.6 } else { 0.5 }
        }
        fn line_height(&self, font_size_px: f32) -> f32 {
            font_size_px * 1.2
        }
    }

    // At 42 px: text glyph 21 px; chord glyph (bold, 33.6 px) 20.16 px; line 50.4 px; chord row
    // 40.32 px.

    fn kinds(page: &Page) -> Vec<(String, FitViolationKind)> {
        check_fit(page, &Mono)
            .into_iter()
            .map(|v| (v.path, v.kind))
            .collect()
    }

    #[test]
    fn short_page_fits() {
        let p = flow_page(vec![line("Line one of song A", &[(0, "Am"), (5, "G")])]);
        assert!(check_fit(&p, &Mono).is_empty());
    }

    #[test]
    fn line_width_limit() {
        assert!(check_fit(&flow_page(vec![line(&"x".repeat(71), &[])]), &Mono).is_empty());
        let k = kinds(&flow_page(vec![line(&"x".repeat(72), &[])]));
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].0, "page.document.blocks[0].lines[0]");
        assert!(matches!(k[0].1, FitViolationKind::LineTooWide { .. }));
    }

    /// Every character 1 px wide, line height 10 px (for exact inset limits).
    struct OnePx;

    impl TextMetrics for OnePx {
        fn text_width(&self, text: &str, _bold: bool, _font_size_px: f32) -> f32 {
            #[allow(clippy::cast_precision_loss)]
            let n = text.chars().count() as f32;
            n
        }
        fn line_height(&self, _font_size_px: f32) -> f32 {
            10.0
        }
    }

    #[test]
    fn flow_lines_lose_the_left_inset_text_boxes_do_not() {
        let flow = |n| flow_page(vec![line(&"x".repeat(n), &[])]);
        assert!(check_fit(&flow(1497), &OnePx).is_empty());
        let v = check_fit(&flow(1498), &OnePx);
        assert_eq!(v.len(), 1);
        assert_eq!(
            v[0].kind,
            FitViolationKind::LineTooWide {
                width: 1498.0,
                available: 1500.0 - FLOW_INSET_X_PX
            }
        );
        // A chord label ending at 1497 fits, at 1498 it does not.
        assert!(
            check_fit(
                &flow_page(vec![line(&"x".repeat(1495), &[(1495, "Am")])]),
                &OnePx
            )
            .is_empty()
        );
        assert!(matches!(
            check_fit(
                &flow_page(vec![line(&"x".repeat(1496), &[(1496, "Am")])]),
                &OnePx
            )[0]
            .kind,
            FitViolationKind::ChordPastRightEdge { .. }
        ));
        let tb = |n| {
            canvas_page(vec![element(
                0,
                0,
                1500,
                10,
                ElementKind::TextBox {
                    lines: vec![line(&"x".repeat(n), &[])],
                },
            )])
        };
        assert!(check_fit(&tb(1500), &OnePx).is_empty());
        assert_eq!(check_fit(&tb(1501), &OnePx).len(), 1);
    }

    #[test]
    fn bold_spans_are_measured_bold() {
        // 60 bold chars = 60 × 25.2 = 1512 px > 1500, although 60 regular chars would fit.
        let mut l = line("", &[]);
        l.spans = vec![crate::document::Span {
            bold: true,
            ..span(&"x".repeat(60))
        }];
        assert_eq!(kinds(&flow_page(vec![l])).len(), 1);
    }

    #[test]
    fn page_height_limit_without_chords() {
        let lines = |n| (0..n).map(|_| line("Line", &[])).collect::<Vec<_>>();
        assert!(check_fit(&flow_page(lines(21)), &Mono).is_empty()); // 1058.4 px
        let k = kinds(&flow_page(lines(22))); // 1108.8 px
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].0, "page.document");
        assert!(matches!(k[0].1, FitViolationKind::TooTall { .. }));
    }

    #[test]
    fn chord_rows_add_height() {
        let lines = |n| {
            (0..n)
                .map(|_| line("Line", &[(0, "C")]))
                .collect::<Vec<_>>()
        };
        assert!(check_fit(&flow_page(lines(11)), &Mono).is_empty()); // 997.92 px
        assert_eq!(kinds(&flow_page(lines(12))).len(), 1); // 1088.64 px
    }

    #[test]
    fn explicit_line_height_is_used() {
        let mut p = flow_page((0..10).map(|_| line("Line", &[])).collect());
        p.style.line_height_px = Some(108);
        assert!(check_fit(&p, &Mono).is_empty()); // exactly 1080
        p.style.line_height_px = Some(109);
        assert_eq!(kinds(&p).len(), 1);
    }

    #[test]
    fn multiple_lyrics_blocks_share_the_canvas_height() {
        let mut p = flow_page((0..11).map(|_| line("Line", &[])).collect());
        p.document.blocks.push(crate::document::Block::Lyrics {
            lines: (0..11).map(|_| line("Line", &[])).collect(),
        });
        assert_eq!(kinds(&p)[0].0, "page.document");
    }

    #[test]
    fn overlapping_chord_labels() {
        // "Am" label = 40.32 px. Anchors 0 and 1 → x 0 and 21: overlap.
        let k = kinds(&flow_page(vec![line("abcdef", &[(0, "Am"), (1, "G")])]));
        assert_eq!(
            k,
            [(
                "page.document.blocks[0].lines[0].chords[1]".into(),
                FitViolationKind::ChordsOverlap { other_chord: 0 }
            )]
        );
        // Anchors 0 and 2 → x 0 and 42 ≥ 40.32: fine.
        assert!(
            check_fit(
                &flow_page(vec![line("abcdef", &[(0, "Am"), (2, "G")])]),
                &Mono
            )
            .is_empty()
        );
    }

    #[test]
    fn overlap_detected_against_any_earlier_label() {
        // A long label at 0 covers the anchors at 2 and 4.
        let k = kinds(&flow_page(vec![line(
            "abcdefgh",
            &[(0, "Cmaj7/G"), (2, "D"), (4, "E")],
        )]));
        assert_eq!(k.len(), 2);
        assert!(
            k.iter()
                .all(|(_, v)| *v == FitViolationKind::ChordsOverlap { other_chord: 0 })
        );
    }

    #[test]
    fn overlap_check_does_not_rely_on_sorted_input() {
        let mut l = line("abcdef", &[]);
        l.chords = vec![
            Chord {
                at: 1,
                symbol: "G".into(),
            },
            Chord {
                at: 0,
                symbol: "Am".into(),
            },
        ];
        let k = kinds(&flow_page(vec![l]));
        assert_eq!(k[0].1, FitViolationKind::ChordsOverlap { other_chord: 1 });
    }

    #[test]
    fn chord_label_past_right_edge() {
        let text = "x".repeat(71); // 1491 px
        assert!(check_fit(&flow_page(vec![line(&text, &[(70, "C")])]), &Mono).is_empty());
        let k = kinds(&flow_page(vec![line(&text, &[(71, "C")])])); // 1491 + 20.16
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].0, "page.document.blocks[0].lines[0].chords[0]");
        assert!(matches!(
            k[0].1,
            FitViolationKind::ChordPastRightEdge { .. }
        ));
    }

    #[test]
    fn chord_position_uses_span_styles_and_utf16() {
        let mut l = line("", &[]);
        l.spans = vec![
            crate::document::Span {
                bold: true,
                ..span("ab")
            },
            span("😀d"),
        ];
        let ctx = Ctx {
            metrics: &Mono,
            font_size: 42.0,
            line_height: 50.4,
        };
        // 2 bold (25.2 each) + emoji (2 UTF-16 units, one char = 21 px).
        assert!((ctx.prefix_width(&l, 4) - 71.4).abs() < 1e-3);
        // Inside the surrogate pair rounds down.
        assert!((ctx.prefix_width(&l, 3) - 50.4).abs() < 1e-3);
        // Beyond the end is clamped to the full line.
        assert!((ctx.prefix_width(&l, 99) - 92.4).abs() < 1e-3);
    }

    #[test]
    fn text_boxes_use_element_bounds() {
        let tb = |lines| ElementKind::TextBox { lines };
        // 200 px wide box: 9 chars = 189 px fit, 10 = 210 px do not.
        let p = canvas_page(vec![element(
            0,
            0,
            200,
            51,
            tb(vec![line(&"x".repeat(9), &[])]),
        )]);
        assert!(check_fit(&p, &Mono).is_empty());
        let p = canvas_page(vec![element(
            0,
            0,
            200,
            100,
            tb(vec![line(&"x".repeat(10), &[]), line("y", &[(0, "C")])]),
        )]);
        let k = kinds(&p);
        assert_eq!(k.len(), 2);
        assert_eq!(k[0].0, "page.document.blocks[0].elements[0].kind.lines[0]");
        assert!(matches!(k[0].1, FitViolationKind::LineTooWide { .. }));
        // 50.4 + 90.72 = 141.12 > 100
        assert_eq!(k[1].0, "page.document.blocks[0].elements[0]");
        assert!(matches!(k[1].1, FitViolationKind::TooTall { .. }));
    }

    #[test]
    fn elements_below_the_minimum_size() {
        let img = || ElementKind::Image {
            asset: crate::asset::tests::hash('a'),
        };
        let m = MIN_ELEMENT_SIZE_PX;
        assert!(check_fit(&canvas_page(vec![element(0, 0, m, m, img())]), &Mono).is_empty());
        let p = canvas_page(vec![
            element(0, 0, m - 1, 100, img()),
            element(0, 0, 100, m - 1, img()),
            element(1499, 0, 2, 2, img()),
        ]);
        let k = kinds(&p);
        assert_eq!(
            k[0],
            (
                "page.document.blocks[0].elements[0]".into(),
                FitViolationKind::ElementTooSmall {
                    w: m - 1,
                    h: 100,
                    min: m
                }
            )
        );
        assert!(matches!(
            k[1].1,
            FitViolationKind::ElementTooSmall { h: 7, .. }
        ));
        // Outside the frame and too small: both reported.
        assert_eq!(k.len(), 4);
        assert!(matches!(k[2].1, FitViolationKind::OutsideFrame { .. }));
        assert!(matches!(k[3].1, FitViolationKind::ElementTooSmall { .. }));
    }

    #[test]
    fn elements_outside_the_frame() {
        let img = || ElementKind::Image {
            asset: crate::asset::tests::hash('a'),
        };
        // Exactly touching the right/bottom edge fits.
        let p = canvas_page(vec![element(1000, 500, 500, 580, img())]);
        assert!(check_fit(&p, &Mono).is_empty());
        let p = canvas_page(vec![
            element(1001, 0, 500, 10, img()),
            element(0, 1000, 10, 81, img()),
            element(u32::MAX, 0, 10, 10, img()),
        ]);
        let k = kinds(&p);
        assert_eq!(k.len(), 3);
        assert_eq!(k[0].0, "page.document.blocks[0].elements[0]");
        assert_eq!(
            k[0].1,
            FitViolationKind::OutsideFrame {
                right: 1501,
                bottom: 10,
                width: 1500,
                height: 1080
            }
        );
        assert!(matches!(
            k[1].1,
            FitViolationKind::OutsideFrame { bottom: 1081, .. }
        ));
        assert!(matches!(k[2].1, FitViolationKind::OutsideFrame { .. }));
    }
}
