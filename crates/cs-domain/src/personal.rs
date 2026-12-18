//! Personal content of band members and PDF views (ADR-0007).
//!
//! Resolution on a device for member M, page P of arrangement A:
//! 1. M's content with `scope = page` targeting P,
//! 2. M's content with `scope = song` for A,
//! 3. the shared page P.
//!
//! Page-scoped content whose page was removed from the arrangement becomes *unreferenced*: it is
//! kept and only reported ([`is_unreferenced`]), never deleted or re-attached automatically.

use std::fmt;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::arrangement::Arrangement;
use crate::asset::{Asset, AssetHash, AssetMime};
use crate::document::{PageDocument, validate_document};
use crate::error::{Errors, ValidationError, ValidationErrorKind};
use crate::id::{ArrangementId, BandId, MemberId, PageId, PersonalContentId};
use crate::page::{CanvasSize, Layout};

/// Allowed PDF view zoom in percent (inclusive).
pub const ZOOM_PERCENT_RANGE: (u16, u16) = (25, 400);

/// Clockwise rotation of a PDF view; serialized as the number of degrees (0, 90, 180, 270).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Rotation {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

impl Rotation {
    /// Degrees clockwise.
    #[must_use]
    pub const fn degrees(self) -> u16 {
        match self {
            Rotation::R0 => 0,
            Rotation::R90 => 90,
            Rotation::R180 => 180,
            Rotation::R270 => 270,
        }
    }

    /// Rotation for 0, 90, 180 or 270 degrees.
    #[must_use]
    pub const fn from_degrees(degrees: u16) -> Option<Self> {
        match degrees {
            0 => Some(Rotation::R0),
            90 => Some(Rotation::R90),
            180 => Some(Rotation::R180),
            270 => Some(Rotation::R270),
            _ => None,
        }
    }
}

impl Serialize for Rotation {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u16(self.degrees())
    }
}

impl<'de> Deserialize<'de> for Rotation {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = Rotation;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("0, 90, 180 or 270")
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Rotation, E> {
                u16::try_from(v)
                    .ok()
                    .and_then(Rotation::from_degrees)
                    .ok_or_else(|| E::custom(format!("invalid rotation {v}")))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Rotation, E> {
                let u = u64::try_from(v).map_err(|_| E::custom(format!("invalid rotation {v}")))?;
                self.visit_u64(u)
            }
        }
        deserializer.deserialize_u64(V)
    }
}

/// How a PDF page is fitted into its frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum PdfFit {
    Width,
    Page,
}

/// A view onto pages of a PDF asset. Several `pdf_pages` = local sub-navigation on one stage
/// page (never moves the global position).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct PdfView {
    pub asset: AssetHash,
    /// 1-based PDF page numbers, non-empty.
    pub pdf_pages: Vec<NonZeroU32>,
    pub rotation: Rotation,
    pub fit: PdfFit,
    /// 25–400.
    pub zoom_percent: u16,
}

impl PdfView {
    /// Checks that `pdf_pages` is non-empty and the zoom is 25–400 %. Page numbers against the
    /// asset: [`validate_pdf_view`].
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        self.validate_into("pdf_view", &mut e);
        e.finish()
    }

    pub(crate) fn validate_into(&self, path: &str, e: &mut Errors) {
        if self.pdf_pages.is_empty() {
            e.push(format!("{path}.pdf_pages"), ValidationErrorKind::Empty);
        }
        e.range(
            &format!("{path}.zoom_percent"),
            u64::from(self.zoom_percent),
            u64::from(ZOOM_PERCENT_RANGE.0),
            u64::from(ZOOM_PERCENT_RANGE.1),
        );
    }
}

/// Validates a PDF view against the asset it refers to: the view's own rules, the asset is the
/// referenced one and a PDF, and every page number is ≤ the asset's `pdf_page_count`.
pub fn validate_pdf_view(view: &PdfView, asset: &Asset) -> Result<(), Vec<ValidationError>> {
    let mut e = Errors::new();
    view.validate_into("pdf_view", &mut e);
    if asset.hash != view.asset {
        e.push("pdf_view.asset", ValidationErrorKind::AssetMismatch);
    } else if asset.mime != AssetMime::Pdf {
        e.push("pdf_view.asset", ValidationErrorKind::NotAPdf);
    } else if let Some(count) = asset.pdf_page_count.filter(|&n| n >= 1) {
        for (i, page) in view.pdf_pages.iter().enumerate() {
            if page.get() > count {
                e.push(
                    format!("pdf_view.pdf_pages[{i}]"),
                    ValidationErrorKind::PdfPageOutOfRange {
                        page: page.get(),
                        page_count: count,
                    },
                );
            }
        }
    } else {
        e.push(
            "asset.pdf_page_count",
            ValidationErrorKind::MissingPdfPageCount,
        );
    }
    e.finish()
}

/// What a personal content record applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum PersonalScope {
    /// One page, by stable page ID (not by number).
    Page { page_id: PageId },
    /// Every page of the arrangement (song-wide).
    Song,
}

/// The personal content itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", content = "content")]
pub enum PersonalBody {
    /// Rich text: a flow document (lyrics blocks).
    #[serde(rename = "richtext")]
    RichText(PageDocument),
    /// ChordPro source text.
    #[serde(rename = "chordpro")]
    ChordPro(String),
    /// Free-positioned canvas document (default 1500×1080 canvas).
    #[serde(rename = "canvas")]
    Canvas(PageDocument),
    /// View onto a PDF asset.
    #[serde(rename = "pdf_view")]
    PdfView(PdfView),
}

/// A member's personal content for an arrangement (record `personal-content/1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct PersonalContent {
    pub id: PersonalContentId,
    pub band_id: BandId,
    pub member_id: MemberId,
    pub arrangement_id: ArrangementId,
    pub scope: PersonalScope,
    pub body: PersonalBody,
}

impl PersonalContent {
    /// Brings rich-text and canvas documents into the canonical span form
    /// ([`PageDocument::canonicalize`]); ChordPro text and PDF views are unchanged.
    pub fn canonicalize(&mut self) {
        match &mut self.body {
            PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => doc.canonicalize(),
            PersonalBody::ChordPro(_) | PersonalBody::PdfView(_) => {}
        }
    }

    /// Whether every document of the body is in the canonical span form.
    #[must_use]
    pub fn is_canonical(&self) -> bool {
        match &self.body {
            PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => doc.is_canonical(),
            PersonalBody::ChordPro(_) | PersonalBody::PdfView(_) => true,
        }
    }

    /// Validates the body: documents per `cs.page/1` (rich text = flow rules, canvas = canvas
    /// rules on the default canvas), ChordPro non-empty, PDF view rules.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut e = Errors::new();
        let canvas = CanvasSize::default();
        match &self.body {
            PersonalBody::RichText(doc) => {
                validate_document(doc, Layout::Flow, canvas, "personal.body", &mut e);
            }
            PersonalBody::Canvas(doc) => {
                validate_document(doc, Layout::Canvas, canvas, "personal.body", &mut e);
            }
            PersonalBody::ChordPro(text) => e.required_text("personal.body", text, None),
            PersonalBody::PdfView(view) => view.validate_into("personal.body", &mut e),
        }
        e.finish()
    }

    fn applies_to(&self, member: MemberId, arrangement: &Arrangement) -> bool {
        self.member_id == member
            && self.arrangement_id == arrangement.id
            && self.band_id == arrangement.band_id
    }
}

/// Result of [`resolve_page_content`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedContent<'a> {
    /// The member's content for exactly this page.
    PersonalPage(&'a PersonalContent),
    /// The member's song-wide content for this arrangement.
    PersonalSong(&'a PersonalContent),
    /// No personal content: show the shared page.
    Shared,
}

/// Resolves what `member` sees on `page_id` of `arrangement` (ADR-0007): personal page →
/// personal song-wide → shared. Only `member`'s content of this arrangement (and band) counts.
/// If several records match at the same level (e.g. an unresolved sync conflict kept both),
/// the first in `contents` order wins; conflicts are surfaced elsewhere.
#[must_use]
pub fn resolve_page_content<'a>(
    member: MemberId,
    arrangement: &Arrangement,
    page_id: PageId,
    contents: &'a [PersonalContent],
) -> ResolvedContent<'a> {
    let mine = || {
        contents
            .iter()
            .filter(|c| c.applies_to(member, arrangement))
    };
    if let Some(c) =
        mine().find(|c| matches!(c.scope, PersonalScope::Page { page_id: p } if p == page_id))
    {
        return ResolvedContent::PersonalPage(c);
    }
    if let Some(c) = mine().find(|c| c.scope == PersonalScope::Song) {
        return ResolvedContent::PersonalSong(c);
    }
    ResolvedContent::Shared
}

/// `true` if `content` is page-scoped and its page is no longer in `arrangement.page_ids`.
/// Pass the content's own arrangement. Report only: such content is kept, never deleted.
#[must_use]
pub fn is_unreferenced(content: &PersonalContent, arrangement: &Arrangement) -> bool {
    match content.scope {
        PersonalScope::Page { page_id } => !arrangement.page_ids.contains(&page_id),
        PersonalScope::Song => false,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::asset::tests::{hash, pdf};
    use crate::document::Block;
    use crate::document::tests::line;
    use crate::error::ValidationErrorKind as K;
    use crate::test_ids::id;

    pub(crate) fn view(pages: &[u32]) -> PdfView {
        PdfView {
            asset: hash('a'),
            pdf_pages: pages
                .iter()
                .map(|&p| NonZeroU32::new(p).expect("non-zero"))
                .collect(),
            rotation: Rotation::R0,
            fit: PdfFit::Width,
            zoom_percent: 100,
        }
    }

    fn arrangement(pages: &[u128]) -> Arrangement {
        Arrangement {
            id: id(20),
            band_id: id(1),
            song_id: id(30),
            name: "Standard".into(),
            page_ids: pages.iter().map(|&n| id(n)).collect(),
            key_override: None,
            bpm_override: None,
            notes: None,
        }
    }

    pub(crate) fn content(n: u128, member: u128, scope: PersonalScope) -> PersonalContent {
        PersonalContent {
            id: id(n),
            band_id: id(1),
            member_id: id(member),
            arrangement_id: id(20),
            scope,
            body: PersonalBody::ChordPro("[Am]Synthetic line".into()),
        }
    }

    fn page_scope(n: u128) -> PersonalScope {
        PersonalScope::Page { page_id: id(n) }
    }

    #[test]
    fn pdf_view_rules() {
        assert!(view(&[1, 2]).validate().is_ok());
        let mut v = view(&[]);
        v.zoom_percent = 24;
        let e = v.validate().expect_err("invalid");
        assert_eq!(e[0].path, "pdf_view.pdf_pages");
        assert_eq!(e[0].kind, K::Empty);
        assert_eq!(e[1].path, "pdf_view.zoom_percent");
        for (z, ok) in [(25, true), (400, true), (401, false)] {
            let mut v = view(&[1]);
            v.zoom_percent = z;
            assert_eq!(v.validate().is_ok(), ok, "{z}");
        }
    }

    #[test]
    fn pdf_view_against_asset() {
        let asset = pdf(3);
        assert!(validate_pdf_view(&view(&[1, 3]), &asset).is_ok());
        let e = validate_pdf_view(&view(&[1, 4]), &asset).expect_err("page 4");
        assert_eq!(e[0].path, "pdf_view.pdf_pages[1]");
        assert_eq!(
            e[0].kind,
            K::PdfPageOutOfRange {
                page: 4,
                page_count: 3
            }
        );
        let mut other = pdf(3);
        other.hash = hash('b');
        assert_eq!(
            validate_pdf_view(&view(&[1]), &other).expect_err("mismatch")[0].kind,
            K::AssetMismatch
        );
        let mut png = pdf(3);
        png.mime = AssetMime::Png;
        assert_eq!(
            validate_pdf_view(&view(&[1]), &png).expect_err("png")[0].kind,
            K::NotAPdf
        );
        let mut no_count = pdf(3);
        no_count.pdf_page_count = None;
        assert_eq!(
            validate_pdf_view(&view(&[1]), &no_count).expect_err("count")[0].kind,
            K::MissingPdfPageCount
        );
    }

    #[test]
    fn rotation_serde() {
        assert_eq!(serde_json::to_string(&Rotation::R270).expect("ser"), "270");
        assert_eq!(
            serde_json::from_str::<Rotation>("90").expect("de"),
            Rotation::R90
        );
        assert!(serde_json::from_str::<Rotation>("45").is_err());
        assert!(serde_json::from_str::<Rotation>("-90").is_err());
    }

    #[test]
    fn resolution_order() {
        let a = arrangement(&[10, 11]);
        let member = id(5);
        let page = content(100, 5, page_scope(10));
        let song = content(101, 5, PersonalScope::Song);
        let all = vec![song.clone(), page.clone()];
        assert_eq!(
            resolve_page_content(member, &a, id(10), &all),
            ResolvedContent::PersonalPage(&all[1])
        );
        assert_eq!(
            resolve_page_content(member, &a, id(11), &all),
            ResolvedContent::PersonalSong(&all[0])
        );
        let only_page = vec![page];
        assert_eq!(
            resolve_page_content(member, &a, id(11), &only_page),
            ResolvedContent::Shared
        );
        assert_eq!(
            resolve_page_content(member, &a, id(10), &[]),
            ResolvedContent::Shared
        );
    }

    #[test]
    fn resolution_ignores_other_members_and_arrangements() {
        let a = arrangement(&[10]);
        let other_member = content(100, 6, page_scope(10));
        let mut other_arr = content(101, 5, PersonalScope::Song);
        other_arr.arrangement_id = id(21);
        let mut other_band = content(102, 5, PersonalScope::Song);
        other_band.band_id = id(2);
        let all = vec![other_member, other_arr, other_band];
        assert_eq!(
            resolve_page_content(id(5), &a, id(10), &all),
            ResolvedContent::Shared
        );
        assert_eq!(
            resolve_page_content(id(6), &a, id(10), &all),
            ResolvedContent::PersonalPage(&all[0])
        );
    }

    #[test]
    fn unreferenced_detection() {
        let a = arrangement(&[10, 11]);
        assert!(!is_unreferenced(&content(100, 5, page_scope(10)), &a));
        assert!(is_unreferenced(&content(100, 5, page_scope(12)), &a));
        assert!(!is_unreferenced(&content(100, 5, PersonalScope::Song), &a));
        // After deleting page 10 from the arrangement, its content becomes unreferenced.
        let after = arrangement(&[11]);
        assert!(is_unreferenced(&content(100, 5, page_scope(10)), &after));
    }

    #[test]
    fn body_validation() {
        let mut c = content(100, 5, PersonalScope::Song);
        assert!(c.validate().is_ok());
        c.body = PersonalBody::ChordPro("  ".into());
        assert_eq!(c.validate().expect_err("empty")[0].kind, K::Empty);
        c.body = PersonalBody::RichText(PageDocument::new(vec![Block::Lyrics {
            lines: vec![line("abc", &[(7, "C")])],
        }]));
        assert_eq!(
            c.validate().expect_err("chord")[0].path,
            "personal.body.blocks[0].lines[0].chords[0].at"
        );
        c.body =
            PersonalBody::RichText(PageDocument::new(vec![Block::Canvas { elements: vec![] }]));
        assert!(matches!(
            c.validate().expect_err("block")[0].kind,
            K::BlockNotAllowed { .. }
        ));
        c.body = PersonalBody::Canvas(PageDocument::new(vec![Block::Canvas { elements: vec![] }]));
        assert!(c.validate().is_ok());
        c.body = PersonalBody::PdfView(view(&[]));
        assert_eq!(
            c.validate().expect_err("pdf")[0].path,
            "personal.body.pdf_pages"
        );
    }

    #[test]
    fn serde_round_trip() {
        let mut c = content(100, 5, page_scope(10));
        c.body = PersonalBody::PdfView(view(&[1, 2]));
        let v = serde_json::to_value(&c).expect("ser");
        assert_eq!(v["scope"]["type"], "page");
        assert_eq!(v["body"]["type"], "pdf_view");
        assert_eq!(v["body"]["content"]["rotation"], 0);
        assert_eq!(v["body"]["content"]["fit"], "width");
        assert_eq!(serde_json::from_value::<PersonalContent>(v).expect("de"), c);
        let s = content(101, 5, PersonalScope::Song);
        let v = serde_json::to_value(&s).expect("ser");
        assert_eq!(v["scope"]["type"], "song");
        assert_eq!(v["body"]["type"], "chordpro");
        assert_eq!(serde_json::from_value::<PersonalContent>(v).expect("de"), s);
    }
}
