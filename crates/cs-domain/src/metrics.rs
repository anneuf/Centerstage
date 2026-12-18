//! Real font metrics of the bundled stage font Arimo (ADR-0013, M2.4b): [`ArimoMetrics`] is the
//! production [`TextMetrics`] for [`crate::fit::check_fit`]. It reproduces how `@cs/renderer`
//! lays out text in the browser, so a page that passes the fit check is not clipped on stage:
//!
//! - **Width** = sum of the glyph advances (`advance × font size / unitsPerEm`), regular or bold
//!   table per span. The renderer disables kerning (`font-kerning: none`) and ligatures, so the
//!   browser width is the same sum.
//! - **Line height** = `round(ascent) + round(descent) + round(lineGap)` at the font size (hhea
//!   values, each rounded to whole px like Chromium's `line-height: normal`; 48 px at 42 px) –
//!   renderer `naturalLineHeightPx`.
//! - **Unmapped code points** (no Arimo glyph: emoji, CJK, control characters, ...): the browser
//!   would draw them with some fallback font of unknown width. They are measured as
//!   [`UNMAPPED_ADVANCE_EM`] (1.2 em, wider than any Arimo glyph and than common emoji/CJK fonts)
//!   so the check errs on the safe side; [`ArimoMetrics::missing_glyphs`] lists them so the editor
//!   can warn. A tab is measured as [`TAB_ADVANCE_SPACES`] spaces (the widest a tab stop can be).
//! - Combining marks are summed with their own advance (the browser usually positions them with
//!   zero advance): conservative.
//!
//! The advance tables are generated from the font files (`arimo_data.rs`, see its header).

#[rustfmt::skip]
mod arimo_data;

use crate::fit::TextMetrics;
use arimo_data::{
    ASCENDER, BOLD_ADVANCES, BOLD_RUNS, DESCENDER, LINE_GAP, REGULAR_ADVANCES, REGULAR_RUNS,
    UNITS_PER_EM,
};

/// Advance of a code point Arimo does not map, in em (see the module documentation).
pub const UNMAPPED_ADVANCE_EM: f32 = 1.2;
/// A tab counts as this many spaces (CSS default `tab-size: 8`; the maximum distance to the next
/// tab stop).
pub const TAB_ADVANCE_SPACES: u16 = 8;

/// Arimo regular/bold metrics, as rendered by `@cs/renderer` (see the module documentation).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ArimoMetrics;

impl ArimoMetrics {
    /// Design units per em of the font (2048).
    pub const UNITS_PER_EM: u16 = UNITS_PER_EM;

    /// Advance of `ch` in font units, or `None` if Arimo has no glyph for it (the tab is `None`
    /// too: it is a layout rule, not a glyph).
    #[must_use]
    pub fn advance_units(ch: char, bold: bool) -> Option<u16> {
        let (runs, advances) = if bold {
            (&BOLD_RUNS[..], &BOLD_ADVANCES[..])
        } else {
            (&REGULAR_RUNS[..], &REGULAR_ADVANCES[..])
        };
        let cp = u32::from(ch);
        let i = runs.partition_point(|&(first, _, _)| first <= cp);
        let &(first, len, start) = runs.get(i.checked_sub(1)?)?;
        let k = cp - first;
        (k < u32::from(len)).then(|| advances[usize::from(start) + k as usize])
    }

    /// Distinct characters of `text` without an Arimo glyph (regular or bold), in order of first
    /// occurrence; tabs are not reported. They are measured with the conservative
    /// [`UNMAPPED_ADVANCE_EM`] fallback, and the browser draws them with another font.
    #[must_use]
    pub fn missing_glyphs(&self, text: &str) -> Vec<char> {
        let mut out: Vec<char> = Vec::new();
        for ch in text.chars() {
            let mapped = ch == '\t'
                || (Self::advance_units(ch, false).is_some()
                    && Self::advance_units(ch, true).is_some());
            if !mapped && !out.contains(&ch) {
                out.push(ch);
            }
        }
        out
    }
}

impl TextMetrics for ArimoMetrics {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    fn text_width(&self, text: &str, bold: bool, font_size_px: f32) -> f32 {
        let upm = f64::from(UNITS_PER_EM);
        let space = u64::from(Self::advance_units(' ', bold).unwrap_or(UNITS_PER_EM));
        let mut units: u64 = 0;
        let mut unmapped: u64 = 0;
        for ch in text.chars() {
            match Self::advance_units(ch, bold) {
                Some(a) => units += u64::from(a),
                None if ch == '\t' => units += u64::from(TAB_ADVANCE_SPACES) * space,
                None => unmapped += 1,
            }
        }
        // Sums stay far below 2^53; computed in f64 so long lines carry no f32 rounding.
        let em = units as f64 / upm + unmapped as f64 * f64::from(UNMAPPED_ADVANCE_EM);
        (em * f64::from(font_size_px)) as f32
    }

    #[allow(clippy::cast_possible_truncation)]
    fn line_height(&self, font_size_px: f32) -> f32 {
        let s = f64::from(font_size_px) / f64::from(UNITS_PER_EM);
        let px = |units: i16| (f64::from(units).abs() * s).round();
        (px(ASCENDER) + px(DESCENDER) + px(LINE_GAP)) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_advances() {
        // Arial-compatible advances (Arimo is metric-compatible with Arial).
        assert_eq!(ArimoMetrics::advance_units(' ', false), Some(569));
        assert_eq!(ArimoMetrics::advance_units('a', false), Some(1139));
        assert_eq!(ArimoMetrics::advance_units('W', false), Some(1933));
        assert_eq!(ArimoMetrics::advance_units('a', true), Some(1139));
        assert_eq!(ArimoMetrics::advance_units('ü', false), Some(1139));
        assert_eq!(ArimoMetrics::advance_units('ß', false), Some(1251));
        assert_eq!(ArimoMetrics::advance_units('\t', false), None);
        assert_eq!(ArimoMetrics::advance_units('\u{1F3B8}', false), None);
        assert_eq!(ArimoMetrics::advance_units('\u{0}', false), None);
        assert_eq!(ArimoMetrics::advance_units(char::MAX, true), None);
    }

    #[test]
    fn line_height_rounds_each_component() {
        // 42 px: 38.02 → 38, 8.90 → 9, 1.37 → 1.
        assert!((ArimoMetrics.line_height(42.0) - 48.0).abs() < f32::EPSILON);
        // 100 px: 90.53 → 91, 21.19 → 21, 3.27 → 3.
        assert!((ArimoMetrics.line_height(100.0) - 115.0).abs() < f32::EPSILON);
    }

    #[test]
    fn unmapped_and_tab_fallbacks() {
        let m = ArimoMetrics;
        assert!((m.text_width("\u{1F3B8}", false, 10.0) - 12.0).abs() < 1e-4);
        let space = m.text_width(" ", false, 42.0);
        assert!((m.text_width("\t", false, 42.0) - 8.0 * space).abs() < 1e-3);
        assert_eq!(
            m.missing_glyphs("a\u{1F3B8}b\t\u{1F3B8}\n漢"),
            ['\u{1F3B8}', '\n', '漢']
        );
        assert!(m.missing_glyphs("Grüße, Ελλάδα, Привет, שלום").is_empty());
    }

    /// Shared vectors (`tests/fit_vectors.json`), also measured in Chrome by
    /// `packages/renderer/scripts/measure-vectors.mjs`.
    #[test]
    fn shared_fit_vectors() {
        use crate::document::{Line, Span};
        use crate::fit::check_fit;
        let json: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fit_vectors.json")).expect("valid JSON");
        let vectors = json["vectors"].as_array().expect("vectors");
        assert!(vectors.len() >= 10);
        for v in vectors {
            let name = v["name"].as_str().expect("name");
            #[allow(clippy::cast_possible_truncation)]
            let size = v["font_size_px"].as_f64().expect("size") as f32;
            let spans: Vec<Span> = v["spans"]
                .as_array()
                .expect("spans")
                .iter()
                .map(|s| Span {
                    text: s["text"].as_str().expect("text").to_owned(),
                    voice: None,
                    bold: s["bold"].as_bool().expect("bold"),
                })
                .collect();
            let width: f32 = spans
                .iter()
                .map(|s| ArimoMetrics.text_width(&s.text, s.bold, size))
                .sum();
            let expected = v["width_px"].as_f64().expect("width");
            assert!(
                (f64::from(width) - expected).abs() < 1e-3,
                "{name}: {width} != {expected}"
            );
            if let Some(fit) = v.get("flow_fit").and_then(serde_json::Value::as_bool) {
                let mut page = crate::page::tests::flow_page(vec![Line {
                    spans,
                    chords: vec![],
                }]);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let px = size as u32;
                page.style.font_size_px = px;
                assert_eq!(check_fit(&page, &ArimoMetrics).is_empty(), fit, "{name}");
            }
        }
    }
}
