//! Page record: layout, design canvas, style and the `cs.page/1` document.
//!
//! A page's number is derived from its position in [`crate::arrangement::Arrangement::page_ids`]
//! and never stored.

use serde::{Deserialize, Serialize};

use crate::band::Rgb;
use crate::document::{PageDocument, validate_document};
use crate::error::{Errors, ValidationError, ValidationErrorKind};
use crate::id::{ArrangementId, BandId, PageId};

/// Default design canvas: the legacy stage content area (1500×1080, legacy-stage-layout.md).
pub const DEFAULT_CANVAS: CanvasSize = CanvasSize {
    width: 1500,
    height: 1080,
};
/// Default stage font (metric-identical to Arial, ADR-0013).
pub const DEFAULT_FONT_FAMILY: &str = "Arimo";
/// Default font size in canvas pixels (legacy: 42 px).
pub const DEFAULT_FONT_SIZE_PX: u32 = 42;
/// Largest accepted font size / line height in canvas pixels (the default canvas height; nothing
/// larger can ever fit).
pub const MAX_FONT_SIZE_PX: u32 = 1080;

/// Page layout (serialized as `"flow"` / `"canvas"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Lines of lyrics, vertically centred (legacy behaviour).
    Flow,
    /// Freely positioned elements.
    Canvas,
}

impl Layout {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Layout::Flow => "flow",
            Layout::Canvas => "canvas",
        }
    }
}

/// Virtual design canvas in pixels; the renderer scales it uniformly (no reflow).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct CanvasSize {
    pub width: u32,
    pub height: u32,
}

impl Default for CanvasSize {
    fn default() -> Self {
        DEFAULT_CANVAS
    }
}

/// Text and background defaults of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct PageStyle {
    pub background: Rgb,
    pub font_family: String,
    pub font_size_px: u32,
    /// Explicit line height; `None` = the font's natural line height (from the metrics).
    pub line_height_px: Option<u32>,
}

impl Default for PageStyle {
    /// Black background, Arimo 42 px, natural line height.
    fn default() -> Self {
        Self {
            background: Rgb::BLACK,
            font_family: DEFAULT_FONT_FAMILY.to_owned(),
            font_size_px: DEFAULT_FONT_SIZE_PX,
            line_height_px: None,
        }
    }
}

/// A page of an arrangement (record `page/1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct Page {
    pub id: PageId,
    pub band_id: BandId,
    pub arrangement_id: ArrangementId,
    pub layout: Layout,
    pub design: CanvasSize,
    pub style: PageStyle,
    pub document: PageDocument,
}

impl Page {
    /// Brings the document into the canonical span form
    /// ([`PageDocument::canonicalize`](crate::document::PageDocument::canonicalize)); applied
    /// by every writer, meaning unchanged.
    pub fn canonicalize(&mut self) {
        self.document.canonicalize();
    }

    /// Structural validation: canvas size > 0, font family non-empty, font size and line
    /// height 1–[`MAX_FONT_SIZE_PX`], supported schema, block types match the layout, line and
    /// chord rules, canvas elements non-empty and inside the canvas, PDF views valid.
    ///
    /// The fit rule (no overflow, no overlapping chords) is checked separately by
    /// [`crate::fit::check_fit`] because it needs font metrics.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        if self.design.width == 0 || self.design.height == 0 {
            e.push("page.design", ValidationErrorKind::ZeroSize);
        }
        e.required_text("page.style.font_family", &self.style.font_family, None);
        e.range(
            "page.style.font_size_px",
            u64::from(self.style.font_size_px),
            1,
            u64::from(MAX_FONT_SIZE_PX),
        );
        if let Some(lh) = self.style.line_height_px {
            e.range(
                "page.style.line_height_px",
                u64::from(lh),
                1,
                u64::from(MAX_FONT_SIZE_PX),
            );
        }
        validate_document(
            &self.document,
            self.layout,
            self.design,
            "page.document",
            &mut e,
        );
        e.finish()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::document::tests::line;
    use crate::document::{Block, CanvasElement, ElementKind};
    use crate::error::ValidationErrorKind as K;
    use crate::personal::{PdfFit, PdfView, Rotation};
    use crate::test_ids::id;

    pub(crate) fn flow_page(lines: Vec<crate::document::Line>) -> Page {
        Page {
            id: id(10),
            band_id: id(1),
            arrangement_id: id(20),
            layout: Layout::Flow,
            design: CanvasSize::default(),
            style: PageStyle::default(),
            document: PageDocument::new(vec![Block::Lyrics { lines }]),
        }
    }

    pub(crate) fn element(x: u32, y: u32, w: u32, h: u32, kind: ElementKind) -> CanvasElement {
        CanvasElement {
            x,
            y,
            w,
            h,
            z: 0,
            kind,
        }
    }

    pub(crate) fn canvas_page(elements: Vec<CanvasElement>) -> Page {
        Page {
            layout: Layout::Canvas,
            document: PageDocument::new(vec![Block::Canvas { elements }]),
            ..flow_page(vec![])
        }
    }

    fn errs(p: &Page) -> Vec<(String, ValidationErrorKind)> {
        p.validate()
            .expect_err("invalid page")
            .into_iter()
            .map(|e| (e.path, e.kind))
            .collect()
    }

    #[test]
    fn defaults_match_legacy_layout() {
        let p = flow_page(vec![]);
        assert_eq!((p.design.width, p.design.height), (1500, 1080));
        assert_eq!(p.style.font_family, "Arimo");
        assert_eq!(p.style.font_size_px, 42);
        assert_eq!(p.style.background, Rgb::BLACK);
        assert!(p.validate().is_ok());
    }

    #[test]
    fn style_and_design_rules() {
        let mut p = flow_page(vec![]);
        p.design.width = 0;
        p.style.font_family = " ".into();
        p.style.font_size_px = 0;
        p.style.line_height_px = Some(0);
        let e = errs(&p);
        assert_eq!(e.len(), 4);
        assert_eq!(e[0], ("page.design".into(), K::ZeroSize));
        assert_eq!(e[1], ("page.style.font_family".into(), K::Empty));
        assert_eq!(e[2].0, "page.style.font_size_px");
        assert_eq!(e[3].0, "page.style.line_height_px");
        let mut p = flow_page(vec![]);
        p.style.font_size_px = MAX_FONT_SIZE_PX + 1;
        assert!(matches!(errs(&p)[0].1, K::OutOfRange { .. }));
    }

    #[test]
    fn schema_must_be_supported() {
        let mut p = flow_page(vec![]);
        p.document.schema = "cs.page/2".into();
        assert_eq!(
            errs(&p),
            [(
                "page.document.schema".into(),
                K::UnsupportedSchema {
                    found: "cs.page/2".into()
                }
            )]
        );
    }

    #[test]
    fn line_errors_carry_page_paths() {
        let p = flow_page(vec![line("ok", &[]), line("abc", &[(9, "C")])]);
        assert_eq!(
            errs(&p)[0].0,
            "page.document.blocks[0].lines[1].chords[0].at"
        );
    }

    #[test]
    fn block_types_must_match_layout() {
        let mut p = flow_page(vec![]);
        p.document.blocks.push(Block::Canvas { elements: vec![] });
        assert_eq!(
            errs(&p),
            [(
                "page.document.blocks[1]".into(),
                K::BlockNotAllowed {
                    block: "canvas",
                    layout: "flow"
                }
            )]
        );
        let mut p = canvas_page(vec![]);
        assert!(p.validate().is_ok());
        p.document.blocks.push(Block::Lyrics { lines: vec![] });
        assert_eq!(
            errs(&p)[0].1,
            K::BlockNotAllowed {
                block: "lyrics",
                layout: "canvas"
            }
        );
    }

    fn text_box() -> ElementKind {
        ElementKind::TextBox {
            lines: vec![line("Box text", &[])],
        }
    }

    #[test]
    fn canvas_elements_inside_and_non_empty() {
        let ok = canvas_page(vec![
            element(0, 0, 1500, 1080, text_box()),
            element(1000, 500, 500, 580, text_box()),
        ]);
        assert!(ok.validate().is_ok());
        let p = canvas_page(vec![
            element(0, 0, 0, 10, text_box()),
            element(0, 0, 10, 0, text_box()),
            element(1001, 0, 500, 10, text_box()),
            element(0, 1000, 10, 81, text_box()),
            element(u32::MAX, 0, 10, 10, text_box()),
        ]);
        // Elements outside the frame are structurally valid (drafts may hold them); the fit
        // check reports them (fit::tests::elements_outside_the_frame).
        let e = errs(&p);
        assert_eq!(e.len(), 2);
        assert_eq!(
            e[0],
            ("page.document.blocks[0].elements[0]".into(), K::ZeroSize)
        );
        assert_eq!(e[1].1, K::ZeroSize);
    }

    #[test]
    fn canvas_text_box_lines_and_pdf_views_are_validated() {
        let bad_view = PdfView {
            asset: crate::asset::tests::hash('a'),
            pdf_pages: vec![],
            rotation: Rotation::R0,
            fit: PdfFit::Page,
            zoom_percent: 100,
        };
        let p = canvas_page(vec![
            element(
                0,
                0,
                100,
                100,
                ElementKind::TextBox {
                    lines: vec![line("a\nb", &[])],
                },
            ),
            element(0, 0, 100, 100, ElementKind::PdfView(bad_view)),
        ]);
        let e = errs(&p);
        assert_eq!(
            e[0].0,
            "page.document.blocks[0].elements[0].kind.lines[0].spans[0].text"
        );
        assert_eq!(
            e[1],
            (
                "page.document.blocks[0].elements[1].kind.pdf_pages".into(),
                K::Empty
            )
        );
    }

    #[test]
    fn serde_round_trip() {
        let p = canvas_page(vec![
            element(0, 0, 100, 100, text_box()),
            element(
                100,
                0,
                100,
                100,
                ElementKind::Image {
                    asset: crate::asset::tests::hash('b'),
                },
            ),
        ]);
        let v = serde_json::to_value(&p).expect("ser");
        assert_eq!(v["layout"], "canvas");
        assert_eq!(v["design"]["width"], 1500);
        assert_eq!(v["style"]["background"], "#000000");
        assert_eq!(
            v["document"]["blocks"][0]["elements"][1]["kind"]["type"],
            "image"
        );
        assert_eq!(serde_json::from_value::<Page>(v).expect("de"), p);
    }
}
