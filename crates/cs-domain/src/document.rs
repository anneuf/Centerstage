//! Page document model `cs.page/1` (ADR-0013): structured data, never HTML.
//!
//! - Flow pages hold [`Block::Lyrics`]: explicit lines of styled spans with chords anchored at
//!   UTF-16 code unit offsets into the concatenated line text (matches the DOM, ADR-0013).
//! - Canvas pages hold [`Block::Canvas`]: positioned elements (text box, image, PDF view).
//!
//! Structural validation lives here; the "fit" rule (no overflow, no overlapping chords) needs
//! font metrics and is in [`crate::fit`].
//!
//! # Canonical span form (ADR-0013 amendment "M3.3b spike")
//!
//! The same line can be written with different span splits (`"Hel" + "lo"` or `"Hello"`). The
//! **canonical form** has no empty spans and no two adjacent spans with the same style (same
//! voice, same bold – every [`Span`] field except `text`); an empty line has **zero spans**
//! (`"spans": []`), which is also what the editor (ProseMirror) produces. Chords are not part
//! of it: they index the line text, which canonicalization never changes.
//!
//! [`Line::canonicalize`] / [`PageDocument::canonicalize`] are pure and idempotent and change
//! neither the text, nor the style of any character, nor the chords – the meaning (and the
//! rendering) is the same. Every **writer** applies them (repository export, page edits in
//! `cs-app`, snapshot build, fixture generator), so opening and saving an unchanged page never
//! produces a diff. **Readers accept** non-canonical documents (validation does not reject
//! them; older repositories stay readable and are not reported as lossy).

use serde::{Deserialize, Serialize};

use crate::asset::AssetHash;
use crate::band::VoiceId;
use crate::error::{Errors, ValidationErrorKind};
use crate::page::{CanvasSize, Layout};
use crate::personal::PdfView;

/// The only supported document schema version.
pub const PAGE_SCHEMA_V1: &str = "cs.page/1";

/// A versioned page document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct PageDocument {
    /// Always [`PAGE_SCHEMA_V1`] in this version.
    pub schema: String,
    pub blocks: Vec<Block>,
}

impl PageDocument {
    /// A `cs.page/1` document with the given blocks.
    #[must_use]
    pub fn new(blocks: Vec<Block>) -> Self {
        Self {
            schema: PAGE_SCHEMA_V1.to_owned(),
            blocks,
        }
    }

    /// All asset hashes referenced by images and PDF views, in document order.
    #[must_use]
    pub fn asset_refs(&self) -> Vec<&AssetHash> {
        let mut out = Vec::new();
        for block in &self.blocks {
            if let Block::Canvas { elements } = block {
                for el in elements {
                    match &el.kind {
                        ElementKind::Image { asset } => out.push(asset),
                        ElementKind::PdfView(v) => out.push(&v.asset),
                        ElementKind::TextBox { .. } => {}
                    }
                }
            }
        }
        out
    }

    /// Brings every line (lyrics blocks and text boxes) into the canonical span form (see the
    /// module documentation). Blocks, lines, chords and elements are unchanged.
    pub fn canonicalize(&mut self) {
        for block in &mut self.blocks {
            match block {
                Block::Lyrics { lines } => lines.iter_mut().for_each(Line::canonicalize),
                Block::Canvas { elements } => {
                    for el in elements {
                        if let ElementKind::TextBox { lines } = &mut el.kind {
                            lines.iter_mut().for_each(Line::canonicalize);
                        }
                    }
                }
            }
        }
    }

    /// The document in canonical span form ([`PageDocument::canonicalize`] on a copy).
    #[must_use]
    pub fn canonical(&self) -> Self {
        let mut doc = self.clone();
        doc.canonicalize();
        doc
    }

    /// Whether every line is in the canonical span form.
    #[must_use]
    pub fn is_canonical(&self) -> bool {
        self.lines().all(Line::is_canonical)
    }

    /// All lines of all lyrics blocks and text boxes, in document order.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.blocks
            .iter()
            .flat_map(|b| -> Box<dyn Iterator<Item = &Line> + '_> {
                match b {
                    Block::Lyrics { lines } => Box::new(lines.iter()),
                    Block::Canvas { elements } => {
                        Box::new(elements.iter().flat_map(|el| match &el.kind {
                            ElementKind::TextBox { lines } => lines.as_slice(),
                            _ => &[],
                        }))
                    }
                }
            })
    }
}

/// A document block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    /// Lines of lyrics (flow layout).
    Lyrics { lines: Vec<Line> },
    /// Freely positioned elements (canvas layout).
    Canvas { elements: Vec<CanvasElement> },
}

impl Block {
    fn type_name(&self) -> &'static str {
        match self {
            Block::Lyrics { .. } => "lyrics",
            Block::Canvas { .. } => "canvas",
        }
    }
}

/// One explicit line (never wrapped by the renderer).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Line {
    pub spans: Vec<Span>,
    /// Sorted by `at`, at most one chord per anchor.
    pub chords: Vec<Chord>,
}

impl Line {
    /// The concatenated text of all spans.
    #[must_use]
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }

    /// Length of [`Line::text`] in UTF-16 code units (the chord anchor unit).
    #[must_use]
    pub fn utf16_len(&self) -> usize {
        self.spans
            .iter()
            .map(|s| s.text.encode_utf16().count())
            .sum()
    }
}

impl Line {
    /// Brings the spans into the canonical form (see the module documentation): drops empty
    /// spans and merges adjacent spans with the same style. Chords are unchanged.
    pub fn canonicalize(&mut self) {
        if self.is_canonical() {
            return;
        }
        let mut out: Vec<Span> = Vec::with_capacity(self.spans.len());
        for span in self.spans.drain(..) {
            if span.text.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.same_style(&span) => last.text.push_str(&span.text),
                _ => out.push(span),
            }
        }
        self.spans = out;
    }

    /// Whether the spans are in the canonical form (no empty spans, no adjacent spans with the
    /// same style).
    #[must_use]
    pub fn is_canonical(&self) -> bool {
        self.spans.iter().all(|s| !s.text.is_empty())
            && self.spans.windows(2).all(|w| !w[0].same_style(&w[1]))
    }
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Span {
    pub text: String,
    /// Voice from the band palette (text colour); `None` = page default colour.
    pub voice: Option<VoiceId>,
    pub bold: bool,
}

impl Span {
    /// Whether both spans have the same style (every field except `text`).
    #[must_use]
    pub fn same_style(&self, other: &Span) -> bool {
        // Destructured without `..`: a new style field must be added here (compile error).
        let Span {
            text: _,
            voice,
            bold,
        } = self;
        *voice == other.voice && *bold == other.bold
    }
}

/// A chord label anchored above the character at `at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Chord {
    /// UTF-16 code unit offset into the line text (0 ..= length).
    pub at: u32,
    /// Chord symbol, e.g. `Am7`, `G/B`; non-empty, no whitespace.
    pub symbol: String,
}

/// A positioned element on a canvas page, in canvas pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct CanvasElement {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// Stacking order; higher is in front.
    pub z: i32,
    pub kind: ElementKind,
}

/// Content of a canvas element.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ElementKind {
    TextBox { lines: Vec<Line> },
    Image { asset: AssetHash },
    PdfView(PdfView),
}

/// Byte index in `text` for a UTF-16 offset, if that offset is on a character boundary.
pub(crate) fn utf16_to_byte(text: &str, at: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == at {
            return Some(byte);
        }
        if units > at {
            return None;
        }
        units += ch.len_utf16();
    }
    (units == at).then_some(text.len())
}

/// Structural checks for one line.
pub(crate) fn validate_line(line: &Line, path: &str, e: &mut Errors) {
    for (k, span) in line.spans.iter().enumerate() {
        if span.text.contains(['\n', '\r']) {
            e.push(
                format!("{path}.spans[{k}].text"),
                ValidationErrorKind::ContainsLineBreak,
            );
        }
    }
    let text = line.text();
    let len = line.utf16_len();
    let mut prev: Option<u32> = None;
    for (k, chord) in line.chords.iter().enumerate() {
        let cp = format!("{path}.chords[{k}]");
        if chord.symbol.is_empty() {
            e.push(format!("{cp}.symbol"), ValidationErrorKind::Empty);
        } else if chord.symbol.chars().any(char::is_whitespace) {
            e.push(
                format!("{cp}.symbol"),
                ValidationErrorKind::ContainsWhitespace,
            );
        }
        let at = chord.at as usize;
        if at > len {
            e.push(
                format!("{cp}.at"),
                ValidationErrorKind::ChordAnchorOutOfRange {
                    at: chord.at,
                    line_len: u32::try_from(len).unwrap_or(u32::MAX),
                },
            );
        } else if utf16_to_byte(&text, at).is_none() {
            e.push(
                format!("{cp}.at"),
                ValidationErrorKind::ChordAnchorSplitsSurrogatePair { at: chord.at },
            );
        }
        if let Some(p) = prev {
            if chord.at < p {
                e.push(format!("{cp}.at"), ValidationErrorKind::ChordsNotSorted);
            } else if chord.at == p {
                e.push(
                    format!("{cp}.at"),
                    ValidationErrorKind::DuplicateChordAnchor { at: chord.at },
                );
            }
        }
        prev = Some(chord.at);
    }
}

/// Structural checks for a whole document on a page with `layout` and `canvas` size. `path` is
/// the document path, e.g. `page.document`.
pub(crate) fn validate_document(
    doc: &PageDocument,
    layout: Layout,
    canvas: CanvasSize,
    path: &str,
    e: &mut Errors,
) {
    if doc.schema != PAGE_SCHEMA_V1 {
        e.push(
            format!("{path}.schema"),
            ValidationErrorKind::UnsupportedSchema {
                found: doc.schema.clone(),
            },
        );
    }
    for (i, block) in doc.blocks.iter().enumerate() {
        let bp = format!("{path}.blocks[{i}]");
        let allowed = matches!(
            (layout, block),
            (Layout::Flow, Block::Lyrics { .. }) | (Layout::Canvas, Block::Canvas { .. })
        );
        if !allowed {
            e.push(
                bp.clone(),
                ValidationErrorKind::BlockNotAllowed {
                    block: block.type_name(),
                    layout: layout.name(),
                },
            );
        }
        match block {
            Block::Lyrics { lines } => {
                for (j, line) in lines.iter().enumerate() {
                    validate_line(line, &format!("{bp}.lines[{j}]"), e);
                }
            }
            Block::Canvas { elements } => {
                for (k, el) in elements.iter().enumerate() {
                    validate_element(el, canvas, &format!("{bp}.elements[{k}]"), e);
                }
            }
        }
    }
}

/// Structural checks only. Whether an element lies inside the display frame is a fit question
/// (`fit::check_fit`, `OutsideFrame`): drafts may hold out-of-frame elements while editing;
/// the editor exit gate rejects them (ADR-0013).
fn validate_element(el: &CanvasElement, _canvas: CanvasSize, path: &str, e: &mut Errors) {
    if el.w == 0 || el.h == 0 {
        e.push(path, ValidationErrorKind::ZeroSize);
    }
    match &el.kind {
        ElementKind::TextBox { lines } => {
            for (j, line) in lines.iter().enumerate() {
                validate_line(line, &format!("{path}.kind.lines[{j}]"), e);
            }
        }
        ElementKind::Image { .. } => {}
        ElementKind::PdfView(view) => view.validate_into(&format!("{path}.kind"), e),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::error::ValidationErrorKind as K;

    pub(crate) fn span(text: &str) -> Span {
        Span {
            text: text.into(),
            voice: None,
            bold: false,
        }
    }

    pub(crate) fn line(text: &str, chords: &[(u32, &str)]) -> Line {
        Line {
            spans: vec![span(text)],
            chords: chords
                .iter()
                .map(|&(at, s)| Chord {
                    at,
                    symbol: s.into(),
                })
                .collect(),
        }
    }

    fn line_errors(l: &Line) -> Vec<(String, ValidationErrorKind)> {
        let mut e = Errors::new();
        validate_line(l, "l", &mut e);
        match e.finish() {
            Ok(()) => vec![],
            Err(v) => v.into_iter().map(|x| (x.path, x.kind)).collect(),
        }
    }

    #[test]
    fn utf16_offsets() {
        let t = "a😀b"; // 'a' = 1 unit, emoji = 2 units, 'b' = 1 unit
        assert_eq!(utf16_to_byte(t, 0), Some(0));
        assert_eq!(utf16_to_byte(t, 1), Some(1));
        assert_eq!(utf16_to_byte(t, 2), None);
        assert_eq!(utf16_to_byte(t, 3), Some(5));
        assert_eq!(utf16_to_byte(t, 4), Some(6));
        assert_eq!(utf16_to_byte(t, 5), None);
        assert_eq!(utf16_to_byte("", 0), Some(0));
    }

    #[test]
    fn line_text_concatenates_spans() {
        let l = Line {
            spans: vec![span("Hello "), span("wörld")],
            chords: vec![],
        };
        assert_eq!(l.text(), "Hello wörld");
        assert_eq!(l.utf16_len(), 11);
    }

    #[test]
    fn valid_line_with_chords() {
        let l = line("Line one of song A", &[(0, "Am"), (5, "G/B"), (18, "C")]);
        assert!(line_errors(&l).is_empty());
    }

    #[test]
    fn chord_anchor_range() {
        let l = line("abc", &[(3, "C")]);
        assert!(line_errors(&l).is_empty());
        let l = line("abc", &[(4, "C")]);
        assert_eq!(
            line_errors(&l),
            [(
                "l.chords[0].at".into(),
                K::ChordAnchorOutOfRange { at: 4, line_len: 3 }
            )]
        );
    }

    #[test]
    fn chord_anchor_must_not_split_surrogate_pair() {
        let l = line("a😀b", &[(1, "C"), (3, "D")]);
        assert!(line_errors(&l).is_empty());
        let l = line("a😀b", &[(2, "C")]);
        assert_eq!(
            line_errors(&l),
            [(
                "l.chords[0].at".into(),
                K::ChordAnchorSplitsSurrogatePair { at: 2 }
            )]
        );
    }

    #[test]
    fn chord_symbol_rules() {
        let l = line("abc", &[(0, ""), (1, "A m"), (2, "A\tm")]);
        let e = line_errors(&l);
        assert_eq!(e[0], ("l.chords[0].symbol".into(), K::Empty));
        assert_eq!(e[1].1, K::ContainsWhitespace);
        assert_eq!(e[2].1, K::ContainsWhitespace);
    }

    #[test]
    fn chords_sorted_and_unique() {
        let l = line("abcdef", &[(3, "C"), (1, "D")]);
        assert_eq!(
            line_errors(&l),
            [("l.chords[1].at".into(), K::ChordsNotSorted)]
        );
        let l = line("abcdef", &[(2, "C"), (2, "D")]);
        assert_eq!(
            line_errors(&l),
            [("l.chords[1].at".into(), K::DuplicateChordAnchor { at: 2 })]
        );
    }

    #[test]
    fn lines_must_not_contain_line_breaks() {
        for bad in ["a\nb", "a\rb", "a\r\n"] {
            let l = line(bad, &[]);
            assert_eq!(
                line_errors(&l),
                [("l.spans[0].text".into(), K::ContainsLineBreak)]
            );
        }
    }

    // ---- canonical span form ----------------------------------------------------------------

    fn styled(text: &str, voice: Option<&str>, bold: bool) -> Span {
        Span {
            text: text.into(),
            voice: voice.map(|v| v.parse().expect("voice id")),
            bold,
        }
    }

    /// Every character with its style: what canonicalization must preserve.
    fn styled_chars(l: &Line) -> Vec<(char, Option<VoiceId>, bool)> {
        l.spans
            .iter()
            .flat_map(|s| s.text.chars().map(|c| (c, s.voice.clone(), s.bold)))
            .collect()
    }

    /// Small deterministic xorshift generator (no proptest dependency in this crate).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            usize::try_from(self.next() % n as u64).expect("small")
        }
    }

    fn random_line(rng: &mut Rng) -> Line {
        const PIECES: [&str; 7] = ["", "", "a", "Wö", " ", "😀", "e\u{301}x"];
        const VOICES: [Option<&str>; 3] = [None, Some("voice-1"), Some("voice-2")];
        let spans: Vec<Span> = (0..rng.below(7))
            .map(|_| {
                styled(
                    PIECES[rng.below(PIECES.len())],
                    VOICES[rng.below(VOICES.len())],
                    rng.below(2) == 1,
                )
            })
            .collect();
        let mut l = Line {
            spans,
            chords: vec![],
        };
        // Chords on valid anchors (character boundaries, sorted, unique), some at the end.
        let text = l.text();
        let mut at = 0u32;
        let mut anchors = vec![0u32];
        for ch in text.chars() {
            at += u32::try_from(ch.len_utf16()).expect("small");
            anchors.push(at);
        }
        for a in anchors {
            if rng.below(3) == 0 {
                l.chords.push(Chord {
                    at: a,
                    symbol: "Am".into(),
                });
            }
        }
        l
    }

    #[test]
    fn canonicalize_merges_equal_styles_and_drops_empty_spans() {
        let mut l = Line {
            spans: vec![
                styled("", Some("voice-1"), true),
                styled("Hel", None, false),
                styled("lo ", None, false),
                styled("", Some("voice-2"), false),
                styled("wo", Some("voice-2"), true),
                styled("rld", Some("voice-2"), true),
                styled("!", Some("voice-2"), false),
                styled("?", None, false),
            ],
            chords: vec![Chord {
                at: 3,
                symbol: "G".into(),
            }],
        };
        assert!(!l.is_canonical());
        l.canonicalize();
        assert_eq!(
            l.spans,
            [
                styled("Hello ", None, false),
                styled("world", Some("voice-2"), true),
                styled("!", Some("voice-2"), false),
                styled("?", None, false),
            ]
        );
        assert_eq!(
            l.chords,
            [Chord {
                at: 3,
                symbol: "G".into()
            }]
        );
        assert!(l.is_canonical());
    }

    #[test]
    fn canonical_empty_line_has_zero_spans() {
        let mut l = Line {
            spans: vec![span(""), styled("", Some("voice-1"), true)],
            chords: vec![Chord {
                at: 0,
                symbol: "C".into(),
            }],
        };
        l.canonicalize();
        assert!(l.spans.is_empty());
        assert_eq!(l.chords.len(), 1, "a chord-only line keeps its chord");
        assert!(Line::default().is_canonical());
    }

    #[test]
    fn same_text_different_style_is_not_merged() {
        let l = Line {
            spans: vec![
                styled("a", None, false),
                styled("a", None, true),
                styled("a", Some("voice-1"), true),
                styled("a", Some("voice-2"), true),
            ],
            chords: vec![],
        };
        assert!(l.is_canonical());
        let mut c = l.clone();
        c.canonicalize();
        assert_eq!(c, l);
    }

    #[test]
    fn canonicalize_properties_on_random_lines() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..5000 {
            let original = random_line(&mut rng);
            let mut once = original.clone();
            once.canonicalize();
            // Canonical, text, per-character style and chords preserved.
            assert!(once.is_canonical(), "{original:?} -> {once:?}");
            assert_eq!(once.text(), original.text());
            assert_eq!(once.utf16_len(), original.utf16_len());
            assert_eq!(styled_chars(&once), styled_chars(&original));
            assert_eq!(once.chords, original.chords);
            assert_eq!(line_errors(&once), line_errors(&original));
            // Idempotent; canonical input unchanged.
            let mut twice = once.clone();
            twice.canonicalize();
            assert_eq!(twice, once);
            if original.is_canonical() {
                assert_eq!(once, original);
            }
            // Minimal: no empty spans, no equal neighbours (also what is_canonical says).
            assert!(once.spans.iter().all(|s| !s.text.is_empty()));
            assert!(once.spans.windows(2).all(|w| !w[0].same_style(&w[1])));
        }
    }

    #[test]
    fn document_canonicalize_covers_lyrics_and_text_boxes() {
        let split = || Line {
            spans: vec![span("a"), span(""), span("b")],
            chords: vec![],
        };
        let joined = Line {
            spans: vec![span("ab")],
            chords: vec![],
        };
        let mut doc = PageDocument::new(vec![
            Block::Lyrics {
                lines: vec![split(), Line::default()],
            },
            Block::Canvas {
                elements: vec![CanvasElement {
                    x: 0,
                    y: 0,
                    w: 10,
                    h: 10,
                    z: 0,
                    kind: ElementKind::TextBox {
                        lines: vec![split()],
                    },
                }],
            },
        ]);
        assert!(!doc.is_canonical());
        let copy = doc.canonical();
        doc.canonicalize();
        assert_eq!(copy, doc);
        assert!(doc.is_canonical());
        let Block::Lyrics { lines } = &doc.blocks[0] else {
            panic!("lyrics")
        };
        assert_eq!(lines, &[joined.clone(), Line::default()]);
        let Block::Canvas { elements } = &doc.blocks[1] else {
            panic!("canvas")
        };
        assert_eq!(
            elements[0].kind,
            ElementKind::TextBox {
                lines: vec![joined]
            }
        );
    }

    #[test]
    fn validation_accepts_non_canonical_lines() {
        let l = Line {
            spans: vec![span(""), span("a"), span("b")],
            chords: vec![Chord {
                at: 2,
                symbol: "C".into(),
            }],
        };
        assert!(!l.is_canonical());
        assert!(line_errors(&l).is_empty());
    }

    #[test]
    fn serde_shape() {
        let doc = PageDocument::new(vec![Block::Lyrics {
            lines: vec![line("Line A", &[(0, "Am")])],
        }]);
        let v = serde_json::to_value(&doc).expect("ser");
        assert_eq!(v["schema"], "cs.page/1");
        assert_eq!(v["blocks"][0]["type"], "lyrics");
        assert_eq!(v["blocks"][0]["lines"][0]["chords"][0]["symbol"], "Am");
        assert_eq!(serde_json::from_value::<PageDocument>(v).expect("de"), doc);
    }
}
