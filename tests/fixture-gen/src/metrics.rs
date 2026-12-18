//! Text metrics used to make every generated library page satisfy the fit rule (ADR-0013).
//!
//! `cs-domain` has no real font metrics (the renderer supplies them later, M2/M3); its own unit
//! tests use a private monospace fake (regular glyph 0.5 em, bold 0.6 em, line height 1.2 em).
//! The generator uses a **more conservative** deterministic monospace model,
//! [`FixtureMetrics`]:
//!
//! - regular glyph 0.6 em, bold glyph 0.7 em;
//! - "wide" characters (emoji, symbols U+2600–U+27BF, any non-BMP character, CJK) 1.2 em;
//! - natural line height 1.2 em (Arimo's real value is about 1.15 em).
//!
//! Every glyph and line is at least as wide/tall as in the domain's test fake, so widths and
//! heights that fit under [`FixtureMetrics`] also fit under [`DomainTestMetrics`] (a public copy
//! of that fake). Chord-label overlap does not carry over (the fake shrinks text more than
//! labels), so the generator places chords so that they fit under both models. The
//! "exactly at the limit" pages are exact under [`FixtureMetrics`]. Whether they also fit with
//! the real stage font is for the renderer tests to decide; real-font fit is an assumption here.
//!
//! The generator works in exact integers ("hundredths of a pixel") through [`Units`]; the
//! [`TextMetrics`] impl returns the same values as `f32` for `check_fit`.

use cs_domain::fit::{CHORD_FONT_SIZE_FACTOR, TextMetrics};

/// Glyph width in tenths of an em.
#[must_use]
pub fn glyph_tenths(ch: char, bold: bool) -> u64 {
    if is_wide(ch) {
        12
    } else if bold {
        7
    } else {
        6
    }
}

/// Characters measured as 1.2 em.
#[must_use]
pub fn is_wide(ch: char) -> bool {
    let c = u32::from(ch);
    ch.len_utf16() == 2
        || (0x2600..=0x27BF).contains(&c)
        || (0x2E80..=0x9FFF).contains(&c)
        || (0xAC00..=0xD7AF).contains(&c)
        || (0xF900..=0xFAFF).contains(&c)
        || (0xFF00..=0xFFEF).contains(&c)
}

/// Sum of glyph widths of `text` in tenths of an em.
#[must_use]
pub fn text_tenths(text: &str, bold: bool) -> u64 {
    text.chars().map(|c| glyph_tenths(c, bold)).sum()
}

/// The conservative fixture metrics (see the module documentation).
#[derive(Debug, Clone, Copy, Default)]
pub struct FixtureMetrics;

impl TextMetrics for FixtureMetrics {
    fn text_width(&self, text: &str, bold: bool, font_size_px: f32) -> f32 {
        // Glyph counts are tiny (< 2^24), exactly representable.
        #[allow(clippy::cast_precision_loss)]
        let tenths = text_tenths(text, bold) as f32;
        tenths * font_size_px / 10.0
    }

    fn line_height(&self, font_size_px: f32) -> f32 {
        font_size_px * 1.2
    }
}

/// Public copy of the private monospace fake in `cs-domain`'s fit tests (regular 0.5 em, bold
/// 0.6 em, line height 1.2 em), so fixtures can be checked against both.
#[derive(Debug, Clone, Copy, Default)]
pub struct DomainTestMetrics;

impl TextMetrics for DomainTestMetrics {
    fn text_width(&self, text: &str, bold: bool, font_size_px: f32) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let n = text.chars().count() as f32;
        n * font_size_px * if bold { 0.6 } else { 0.5 }
    }

    fn line_height(&self, font_size_px: f32) -> f32 {
        font_size_px * 1.2
    }
}

/// Exact integer geometry of [`FixtureMetrics`] for one page style, in hundredths of a pixel.
#[derive(Debug, Clone, Copy)]
pub struct Units {
    font_size: u64,
    line_height_px: Option<u64>,
}

impl Units {
    #[must_use]
    pub fn new(font_size_px: u32, line_height_px: Option<u32>) -> Self {
        Self {
            font_size: u64::from(font_size_px),
            line_height_px: line_height_px.map(u64::from),
        }
    }

    /// The font size in px.
    #[must_use]
    pub fn font_size_px(&self) -> u64 {
        self.font_size
    }

    /// Width of `text` (regular or bold) in hundredths of a pixel: tenths × size × 10.
    #[must_use]
    pub fn text(&self, text: &str, bold: bool) -> u64 {
        text_tenths(text, bold) * self.font_size * 10
    }

    /// Width of a chord label (bold, 0.8 × font size) in hundredths of a pixel.
    #[must_use]
    pub fn chord(&self, symbol: &str) -> u64 {
        // CHORD_FONT_SIZE_FACTOR = 0.8 → tenths × size × 0.8 / 10 × 100 = tenths × size × 8.
        debug_assert!((CHORD_FONT_SIZE_FACTOR - 0.8).abs() < f32::EPSILON);
        text_tenths(symbol, true) * self.font_size * 8
    }

    /// Width of `text` under [`DomainTestMetrics`] (every char 0.5 em, bold 0.6 em), in
    /// hundredths of a pixel. Chord placement checks overlaps under both models: the domain
    /// fake shrinks text more than chord labels (and emoji far more), so touching labels
    /// under [`FixtureMetrics`] could overlap there.
    #[must_use]
    pub fn mono_text(&self, text: &str, bold: bool) -> u64 {
        text.chars().count() as u64 * if bold { 6 } else { 5 } * self.font_size * 10
    }

    /// Chord label width under [`DomainTestMetrics`], in hundredths of a pixel.
    #[must_use]
    pub fn mono_chord(&self, symbol: &str) -> u64 {
        symbol.chars().count() as u64 * 6 * self.font_size * 8
    }

    /// Height of a line without chords, in hundredths of a pixel.
    #[must_use]
    pub fn plain_line(&self) -> u64 {
        match self.line_height_px {
            Some(lh) => lh * 100,
            None => self.font_size * 120,
        }
    }

    /// Height of a line with a chord row (line × 1.8), in hundredths of a pixel.
    #[must_use]
    pub fn chord_line(&self) -> u64 {
        self.plain_line() * 18 / 10
    }

    /// Pixels → hundredths.
    #[must_use]
    pub fn px(px: u32) -> u64 {
        u64::from(px) * 100
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_model_matches_f32_metrics() {
        let u = Units::new(42, None);
        let m = FixtureMetrics;
        for text in ["lorav mintu", "🎸 lüvora", "לורב"] {
            #[allow(clippy::cast_precision_loss)]
            let exact = u.text(text, false) as f32 / 100.0;
            assert!(
                (m.text_width(text, false, 42.0) - exact).abs() < 1e-3,
                "{text}"
            );
        }
        assert_eq!(u.plain_line(), 5040);
        assert_eq!(u.chord_line(), 9072);
        assert_eq!(Units::new(50, None).text(&"o".repeat(50), false), 150_000);
    }

    #[test]
    fn fixture_metrics_are_at_least_the_domain_fake() {
        for ch in ['a', 'W', 'ü', '🎸', '✨', 'ל'] {
            let s = ch.to_string();
            for bold in [false, true] {
                assert!(
                    FixtureMetrics.text_width(&s, bold, 42.0)
                        >= DomainTestMetrics.text_width(&s, bold, 42.0)
                );
            }
        }
    }
}
