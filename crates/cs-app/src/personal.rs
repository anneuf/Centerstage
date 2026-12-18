//! Members' personal content (M3.9a, member views; ADR-0007): personal versions per stage page
//! or per song (arrangement), edited through local drafts and the stage fit gate, PDF pages
//! assigned to a range of stage pages in one step, the resolution a member's device uses
//! (preview), and the "unreferenced content" list.
//!
//! Until band accounts exist on the device (M4) the desktop user picks the member they edit for
//! ("Edit for: <member>"); every call names the member (or an item, which belongs to one).
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::member_view`] | per stage page of an arrangement: what the member sees (own page / own song-wide / shared) and the page to render; flags for pages without personal content |
//! | [`Library::personal_items`] | every item of a member (all arrangements, draft-only items included) |
//! | [`Library::personal_detail`] | one item: library version, local draft, how each is shown, fit reports |
//! | [`Library::create_personal`] | new item for a page or the whole song (rich text, ChordPro, canvas, PDF view) |
//! | [`Library::make_own_version`] | "make my own version": copy of a shared page's document as a page-scoped item |
//! | [`Library::save_personal_draft`] | autosave of an item being edited (device-local draft) |
//! | [`Library::finish_personal`] | fit gate: the draft becomes the library version |
//! | [`Library::discard_personal_draft`] | drops the draft |
//! | [`Library::personal_drafts`] | every item with a local draft (unsaved work after a restart) |
//! | [`Library::delete_personal`] | item → trash |
//! | [`Library::retarget_personal`] | another target in the same arrangement (reassign unreferenced content, page ↔ song) |
//! | [`Library::unreferenced_personal`] | page-scoped items whose page is no longer in their arrangement |
//! | [`Library::preview_pdf_assignment`] / [`Library::assign_pdf`] | PDF page(s) → a range of stage pages as page-scoped PDF views, with preview and one undo step |
//!
//! # Rules
//!
//! - **Resolution** (ADR-0007, the same as on stage, `cs_snapshot::PersonalLayer::resolve`):
//!   the member's page-scoped item for the page, else their song-wide item, else the shared
//!   page. Several items on one level (a kept sync conflict): the lowest ID wins.
//! - **One item per target:** creating or retargeting an item onto a target where the member
//!   already has one is refused (`invalid_input`, field `target`, code `duplicate`); edit the
//!   existing one instead. The PDF assignment replaces the body of an existing page item (shown
//!   in its preview).
//! - **Frame** (M3.9a-2, owner decision 2026-12-15): a personal item is shown in the frame of
//!   the **band page it is shown on** – that page's design size (canvas) and style
//!   (background, font, size, line height). A page-scoped item takes its target page's frame;
//!   a song-wide item takes the frame of each stage page it is shown on (so it looks like the
//!   band's page everywhere, and the stage needs nothing but the page it is on). Nothing is
//!   stored: the frame is derived when the item is shown, so the `personal-content/1` record
//!   is unchanged. Only without a band page (an unreferenced item, an arrangement without
//!   pages) the default frame applies (1500×1080, default style).
//! - **How a body is shown** in that frame: rich text = a lyrics page, canvas = a canvas page,
//!   PDF view = a canvas page with one PDF view over the whole frame (like PDF pages), ChordPro
//!   = the lines the ChordPro import reads from it (chords, comments as bold lines) on a lyrics
//!   page. [`personal_page_on`] builds that page ([`personal_page`]: default frame); the
//!   preview renders it with the normal page renderer. The editor (`libraryPage`, draft
//!   `page`) shows a song-wide item in the frame of the arrangement's first page.
//! - **Fit gate** (ADR-0013, same rules as stage pages): the body's own validation, then the
//!   page it is shown as through [`crate::pages::fit_report`] plus the asset references – for
//!   a song-wide item in every distinct frame of the arrangement's pages (the report of the
//!   first that fails). Every write into the library passes it (`does_not_fit` otherwise),
//!   also retargeting (the new target may have another frame); drafts never refuse work in
//!   progress. A later change of the band page's style can make an item unfit: it is
//!   reported (`fits: false`), never removed, and never blocks a show.
//! - **Drafts like pages** (decision M3.9a): personal content is edited with the same editors as
//!   pages, so it gets the same device-local autosave drafts (`cs-store` v6
//!   `personal_drafts`, never exported, never in the outbox or undo log) and the same
//!   stale protection (`finish_personal` takes the library revision the editor showed).
//!   Drafts block destructive steps: deleting the item, its member, song or arrangement, and an
//!   undo that would change or remove the item.
//! - **"Make my own version"** copies the shared page's **library** document (lyrics →
//!   rich text, canvas → canvas). It is shown in that page's frame, so it fits whenever the
//!   shared page fits, whatever style or size the band uses. Only if the shared page itself
//!   does not fit does the copy become a **draft-only item** (`inLibrary: false`) so nothing
//!   is lost and the member can fix it; finishing adds it.
//! - **Unreferenced content** (page deleted): never deleted or re-attached automatically; it is
//!   listed and can be retargeted to a page or deleted (trash, undoable).
//! - **"New page without personal content"** (ADR-0007): a stage page is flagged when the
//!   member has no page-scoped item for it while they have page-scoped items for other pages of
//!   the arrangement (so it falls back to song-wide or shared content). No history is needed,
//!   so it also holds after a sync.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::AssetHash;
use cs_domain::band::BandMember;
use cs_domain::document::{Block, CanvasElement, ElementKind, PageDocument};
use cs_domain::id::{ArrangementId, BandId, PageId};
use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};
use cs_domain::personal::{PersonalScope, ZOOM_PERCENT_RANGE, is_unreferenced};
use cs_domain::song::Song;
use cs_store::{FitStatus, PersonalDraft, Reader, StoredPersonalDraft, Writer};
use serde::{Deserialize, Serialize};

use crate::edit::{
    Checked, EditAction, Edited, FieldError, RecordSet, Subject, UndoEntry, Usage, check_revision,
    commit_edit, edit_error, field_error, in_use, load_arrangement, nothing_written, read_error,
    revision,
};
use crate::library::{Library, LibraryError};
use crate::members::load_member;
use crate::pages::{FitProblem, FitReport, page_report};
use crate::pdfs::{AssetSummary, json_revision, load_pdf, parse_asset};
use crate::text_import::{TextFormat, propose};

/// The personal content types the methods take and return (re-exported so callers such as the
/// desktop need not link `cs-domain` to name them).
pub use cs_domain::id::{MemberId, PersonalContentId};
pub use cs_domain::personal::{PdfFit, PdfView, PersonalBody, PersonalContent, Rotation};

/// Longest preview text of an item (characters).
pub const PREVIEW_CHARS: usize = crate::pages::PREVIEW_CHARS;
/// Most stage pages one PDF assignment may cover.
pub const MAX_ASSIGN_PAGES: usize = 500;

// =============================================================================================
// Public types
// =============================================================================================

/// What a personal content item applies to (input). JSON `{ "scope": "page", "pageId": "…" }`
/// or `{ "scope": "song" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum PersonalTarget {
    /// One stage page (by stable page ID) of the item's arrangement.
    Page {
        #[serde(rename = "pageId")]
        page_id: PageId,
    },
    /// Every page of the arrangement.
    Song,
}

impl From<PersonalTarget> for PersonalScope {
    fn from(t: PersonalTarget) -> Self {
        match t {
            PersonalTarget::Page { page_id } => PersonalScope::Page { page_id },
            PersonalTarget::Song => PersonalScope::Song,
        }
    }
}

/// One personal content item in lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalItem {
    pub id: String,
    /// Library revision (pass to [`Library::delete_personal`], [`Library::retarget_personal`],
    /// [`Library::save_personal_draft`], [`Library::finish_personal`]); `None` for a
    /// draft-only item.
    pub revision: Option<String>,
    pub member_id: String,
    /// `None` if the member is not in the library (only possible for a draft).
    pub member_name: Option<String>,
    pub arrangement_id: String,
    pub arrangement_name: Option<String>,
    pub song_id: Option<String>,
    pub song_title: Option<String>,
    /// `page` or `song`.
    pub scope: &'static str,
    pub page_id: Option<String>,
    /// 1-based; `None` for song-wide and unreferenced items.
    pub page_number: Option<u32>,
    /// Page-scoped and the page is no longer in the arrangement (ADR-0007).
    pub unreferenced: bool,
    /// `richtext`, `chordpro`, `canvas` or `pdf_view` (of the library version, else the draft).
    pub kind: &'static str,
    /// First non-blank text line (at most [`PREVIEW_CHARS`] characters).
    pub preview: Option<String>,
    /// The item is in the library (`false`: only a local draft exists).
    pub in_library: bool,
    /// The library version passes the fit gate (for a draft-only item: the draft).
    pub fits: bool,
    pub has_draft: bool,
    /// Fit status of the draft at its last save.
    pub draft_fits: Option<bool>,
}

/// One item with its draft, for the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDetail {
    pub item: PersonalItem,
    /// The library record (`cs-domain` `personal-content/1`, snake_case as in the band
    /// repository); `None` for a draft-only item.
    pub library: Option<PersonalContent>,
    /// How the library version is shown on stage ([`personal_page`]).
    pub library_page: Option<Page>,
    pub library_fit: Option<FitReport>,
    pub draft: Option<PersonalDraftDetail>,
}

/// A local draft in [`PersonalDetail`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDraftDetail {
    pub content: PersonalContent,
    /// How the draft would be shown.
    pub page: Page,
    /// Library revision the draft started from (`None` = not in the library).
    pub base_revision: Option<String>,
    /// The library version changed (or disappeared) since the draft started.
    pub stale: bool,
    pub saved_at_ms: i64,
    pub fit: FitReport,
}

/// Result of [`Library::save_personal_draft`] (sent after the draft is durable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDraftSaved {
    pub personal_content_id: String,
    /// `None` if the body equals the library version and no draft is kept.
    pub saved_at_ms: Option<i64>,
    pub base_revision: Option<String>,
    pub stale: bool,
    pub fit: FitReport,
}

/// One stage page in a [`MemberView`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagePageView {
    pub page_id: String,
    pub number: u32,
    /// `own_page`, `own_song` or `shared` (ADR-0007 resolution).
    pub source: &'static str,
    /// The personal item shown (`None` for `shared`).
    pub personal_content_id: Option<String>,
    /// The member's page-scoped item for this page, if any (also when a conflict hides it).
    pub own_page_item: Option<String>,
    /// What the member's device shows on this page (library versions): the personal body as
    /// a page ([`personal_page`]) or the shared page.
    pub shown: Page,
    /// The shown content passes the fit gate.
    pub fits: bool,
    /// The shown personal item has a local draft.
    pub has_draft: bool,
    /// The shared page's library revision (for "make my own version" and the page editor).
    pub shared_revision: String,
    /// "New page without personal content" (module documentation).
    pub new_without_personal: bool,
}

/// What a member sees in one arrangement ([`Library::member_view`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub member_id: String,
    pub member_name: String,
    pub member_active: bool,
    pub song_id: String,
    pub song_title: String,
    pub arrangement_id: String,
    pub arrangement_name: String,
    pub arrangement_revision: String,
    pub pages: Vec<StagePageView>,
    /// The member's song-wide item (the lowest ID if several).
    pub song_item: Option<PersonalItem>,
    /// Every item of the member in this arrangement (draft-only included), by scope, page
    /// number and ID; unreferenced items last.
    pub items: Vec<PersonalItem>,
    /// Pages flagged `newWithoutPersonal`.
    pub pages_without_personal: usize,
}

/// A PDF assignment request ([`Library::preview_pdf_assignment`] / [`Library::assign_pdf`]):
/// PDF page(s) of `asset` → stage pages `firstPage`…`lastPage` (1-based, inclusive) of the
/// arrangement, as page-scoped PDF views of `memberId`. Unknown fields are refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PdfAssignment {
    pub member_id: String,
    pub arrangement_id: String,
    /// PDF asset hash.
    pub asset: String,
    /// 1-based PDF page numbers, non-empty.
    pub pdf_pages: Vec<u32>,
    pub first_page: u32,
    pub last_page: u32,
    /// `all` (default): every stage page shows all `pdfPages` (several = local
    /// sub-navigation, ADR-0007); `one_each`: stage page *i* of the range shows `pdfPages[i]`
    /// (as many PDF pages as stage pages).
    #[serde(default)]
    pub mode: AssignMode,
    /// `page` (default) or `width`.
    #[serde(default)]
    pub fit: Option<PdfFit>,
    /// 25–400, default 100.
    #[serde(default)]
    pub zoom_percent: Option<u16>,
    /// 0, 90, 180 or 270, default 0.
    #[serde(default)]
    pub rotation: Option<u16>,
}

/// See [`PdfAssignment::mode`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignMode {
    #[default]
    All,
    OneEach,
}

/// One stage page of a [`PdfAssignmentPreview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentRow {
    pub page_id: String,
    pub page_number: u32,
    /// `create` (new page-scoped item), `replace` (the member's item for this page gets the
    /// PDF view instead of its current body) or `unchanged` (it already shows exactly this).
    pub change: &'static str,
    /// The member's existing item for the page (`replace` / `unchanged`).
    pub personal_content_id: Option<String>,
    /// Kind of the existing item's body before (`richtext`, `chordpro`, `canvas`, `pdf_view`).
    pub before_kind: Option<&'static str>,
    /// The existing PDF view before, if the item shows one: `{ asset, pdfPages }`.
    pub before_pdf: Option<AssignedPdf>,
    /// PDF pages the stage page shows afterwards.
    pub pdf_pages: Vec<u32>,
    /// The existing item has a local draft (blocks the assignment).
    pub has_draft: bool,
}

/// A PDF and pages, in an [`AssignmentRow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignedPdf {
    pub asset: String,
    pub pdf_pages: Vec<u32>,
}

/// What a PDF assignment does ([`Library::preview_pdf_assignment`]); also the result of
/// [`Library::assign_pdf`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfAssignmentPreview {
    /// Pass to [`Library::assign_pdf`] with the same request.
    pub revision: String,
    pub member_id: String,
    pub member_name: String,
    pub arrangement_id: String,
    pub arrangement_name: String,
    pub song_title: String,
    pub asset: AssetSummary,
    pub rows: Vec<AssignmentRow>,
    pub creates: usize,
    pub replaces: usize,
    /// Items in the range with a local draft: the assignment is refused (`in_use`) until they
    /// are finished or discarded.
    pub blocking_drafts: Vec<String>,
}

// =============================================================================================
// Showing a body as a page, fit gate
// =============================================================================================

/// `richtext`, `chordpro`, `canvas` or `pdf_view`.
#[must_use]
pub fn body_kind(body: &PersonalBody) -> &'static str {
    match body {
        PersonalBody::RichText(_) => "richtext",
        PersonalBody::ChordPro(_) => "chordpro",
        PersonalBody::Canvas(_) => "canvas",
        PersonalBody::PdfView(_) => "pdf_view",
    }
}

/// The ChordPro text as page lines (the ChordPro import's reading), or why it cannot be read.
fn chordpro_lines(text: &str) -> Result<Vec<cs_domain::document::Line>, String> {
    propose(text.as_bytes(), None, TextFormat::ChordPro)
        .map(|p| p.lines)
        .map_err(|e| e.to_string())
}

/// The page a personal body is shown as on stage page `page_id` in the **default** frame
/// (1500×1080, default style); used when there is no band page to take the frame from (an
/// unreferenced item, an arrangement without pages). On a stage page use
/// [`personal_page_on`], which takes the band page's frame (M3.9a-2).
#[must_use]
pub fn personal_page(c: &PersonalContent, page_id: PageId) -> Page {
    framed_page(c, page_id, CanvasSize::default(), PageStyle::default())
}

/// The page a personal body is shown as on the band (shared) page `stage_page` (module
/// documentation, M3.9a-2): the stage page's ID, design size and style, the layout from the
/// body (rich text → lyrics page, canvas → canvas page, PDF view → canvas page with one PDF
/// view over the whole frame, ChordPro → lyrics page with the lines the ChordPro import reads,
/// empty if it cannot be read). The same for page-scoped and song-wide items: a song-wide item
/// takes the frame of every page it is shown on.
#[must_use]
pub fn personal_page_on(c: &PersonalContent, stage_page: &Page) -> Page {
    framed_page(
        c,
        stage_page.id,
        stage_page.design,
        stage_page.style.clone(),
    )
}

fn framed_page(c: &PersonalContent, page_id: PageId, design: CanvasSize, style: PageStyle) -> Page {
    let (layout, document) = match &c.body {
        PersonalBody::RichText(doc) => (Layout::Flow, doc.clone()),
        PersonalBody::Canvas(doc) => (Layout::Canvas, doc.clone()),
        PersonalBody::ChordPro(text) => (
            Layout::Flow,
            PageDocument::new(vec![Block::Lyrics {
                lines: chordpro_lines(text).unwrap_or_default(),
            }]),
        ),
        PersonalBody::PdfView(v) => (
            Layout::Canvas,
            PageDocument::new(vec![Block::Canvas {
                elements: vec![CanvasElement {
                    x: 0,
                    y: 0,
                    w: design.width,
                    h: design.height,
                    z: 0,
                    kind: ElementKind::PdfView(v.clone()),
                }],
            }]),
        ),
    };
    Page {
        id: page_id,
        band_id: c.band_id,
        arrangement_id: c.arrangement_id,
        layout,
        design,
        style,
        document,
    }
}

fn invalid_problem(path: &str, detail: String) -> FitProblem {
    FitProblem {
        code: "invalid",
        path: path.to_owned(),
        block: None,
        line: None,
        element: None,
        chord: None,
        other_chord: None,
        excess_px: None,
        detail,
    }
}

/// The page ID a body is shown under when no stage page is given (song-wide items in the
/// editor): the item's own UUID.
fn own_page_id(c: &PersonalContent) -> PageId {
    match c.scope {
        PersonalScope::Page { page_id } => page_id,
        PersonalScope::Song => PageId::from_uuid(*c.id.as_uuid()),
    }
}

/// The pages `c` is shown as (M3.9a-2, module documentation "frame"), in stage page order,
/// one per distinct frame (design size + style): a page-scoped item → its target page's frame;
/// a song-wide item → the frame of each page of its arrangement. Without a band page to take
/// the frame from (the target page is not in the library, the arrangement has no pages): the
/// default frame. Never empty; the first entry is the one the editor shows.
fn shown_pages(r: &Reader<'_>, band: BandId, c: &PersonalContent) -> cs_store::Result<Vec<Page>> {
    let stage: Vec<Page> = match c.scope {
        PersonalScope::Page { page_id } => r.get_page(band, page_id)?.into_iter().collect(),
        PersonalScope::Song => match r.get_arrangement(band, c.arrangement_id)? {
            Some(a) => {
                let mut pages = Vec::with_capacity(a.page_ids.len());
                for id in &a.page_ids {
                    pages.extend(r.get_page(band, *id)?);
                }
                pages
            }
            None => Vec::new(),
        },
    };
    let mut out: Vec<Page> = Vec::new();
    for p in &stage {
        if !out
            .iter()
            .any(|o| o.design == p.design && o.style == p.style)
        {
            let mut shown = personal_page_on(c, p);
            shown.id = own_page_id(c);
            out.push(shown);
        }
    }
    if out.is_empty() {
        out.push(personal_page(c, own_page_id(c)));
    }
    Ok(out)
}

/// The page the editor shows `c` as: the first of [`shown_pages`].
fn editor_page(r: &Reader<'_>, band: BandId, c: &PersonalContent) -> cs_store::Result<Page> {
    Ok(shown_pages(r, band, c)?.swap_remove(0))
}

/// The body checks of the fit gate that do not depend on the frame (domain validation,
/// readable ChordPro); `Some` = the failing report.
fn body_report(c: &PersonalContent) -> Option<FitReport> {
    if let Err(errors) = c.validate() {
        return Some(FitReport {
            fits: false,
            problems: errors
                .iter()
                .map(|e| invalid_problem(&e.path, e.kind.to_string()))
                .collect(),
            missing_glyphs: Vec::new(),
        });
    }
    if let PersonalBody::ChordPro(text) = &c.body
        && let Err(why) = chordpro_lines(text)
    {
        return Some(FitReport {
            fits: false,
            problems: vec![invalid_problem("personal.body", why)],
            missing_glyphs: Vec::new(),
        });
    }
    None
}

/// The fit gate for personal content: the body's validation, then every page it is shown as
/// ([`shown_pages`]: the target page's frame, for a song-wide item each distinct frame of the
/// arrangement's pages) through the stage page gate and the asset references of `band`. The
/// report of the first frame that fails (stage page order), else of the first frame.
pub(crate) fn personal_report(
    r: &Reader<'_>,
    band: BandId,
    c: &PersonalContent,
) -> cs_store::Result<FitReport> {
    if let Some(report) = body_report(c) {
        return Ok(report);
    }
    let mut first = None;
    for page in shown_pages(r, band, c)? {
        let report = page_report(r, band, &page)?;
        if !report.fits {
            return Ok(report);
        }
        first.get_or_insert(report);
    }
    Ok(first.unwrap_or(FitReport {
        fits: true,
        problems: Vec::new(),
        missing_glyphs: Vec::new(),
    }))
}

/// The fit gate for `c` shown on one stage page (`shown` = [`personal_page_on`]).
fn personal_report_on(
    r: &Reader<'_>,
    band: BandId,
    c: &PersonalContent,
    shown: &Page,
) -> cs_store::Result<FitReport> {
    match body_report(c) {
        Some(report) => Ok(report),
        None => page_report(r, band, shown),
    }
}

fn does_not_fit(report: FitReport) -> LibraryError {
    let mut codes: Vec<&str> = report.problems.iter().map(|p| p.code).collect();
    codes.dedup();
    LibraryError::DoesNotFit {
        message: format!(
            "the personal content does not fit the stage frame ({} problem(s): {}); fix it, \
             keep it as a draft or discard the changes",
            report.problems.len(),
            codes.join(", ")
        ),
        report: Box::new(report),
    }
}

fn preview_text(c: &PersonalContent) -> Option<String> {
    fn first(lines: impl Iterator<Item = String>) -> Option<String> {
        lines
            .into_iter()
            .find(|t| !t.trim().is_empty())
            .map(|t| t.trim().chars().take(PREVIEW_CHARS).collect())
    }
    match &c.body {
        PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => {
            first(doc.lines().map(cs_domain::document::Line::text))
        }
        PersonalBody::ChordPro(text) => match chordpro_lines(text) {
            Ok(lines) => first(lines.iter().map(cs_domain::document::Line::text)),
            Err(_) => first(text.lines().map(str::to_owned)),
        },
        PersonalBody::PdfView(_) => None,
    }
}

// =============================================================================================
// Loading and display rows
// =============================================================================================

/// Lookups for display rows (one read transaction).
struct Names {
    members: BTreeMap<MemberId, BandMember>,
    arrangements: BTreeMap<ArrangementId, Arrangement>,
    songs: BTreeMap<cs_domain::id::SongId, Song>,
    drafts: BTreeMap<PersonalContentId, StoredPersonalDraft>,
}

impl Names {
    fn load(r: &Reader<'_>, band: BandId) -> cs_store::Result<Self> {
        Ok(Self {
            members: r
                .list_members(band)?
                .into_iter()
                .map(|m| (m.id, m))
                .collect(),
            arrangements: r
                .list_arrangements(band)?
                .into_iter()
                .map(|a| (a.id, a))
                .collect(),
            songs: r.list_songs(band)?.into_iter().map(|s| (s.id, s)).collect(),
            drafts: r
                .list_personal_drafts(band)?
                .into_iter()
                .map(|d| (d.draft.content.id, d))
                .collect(),
        })
    }

    /// The row of an item: `library` if it is in the library, else its draft.
    fn item(
        &self,
        r: &Reader<'_>,
        band: BandId,
        library: Option<&PersonalContent>,
        id: PersonalContentId,
    ) -> cs_store::Result<Option<PersonalItem>> {
        let draft = self.drafts.get(&id);
        let Some(c) = library.or(draft.map(|d| &d.draft.content)) else {
            return Ok(None);
        };
        let a = self.arrangements.get(&c.arrangement_id);
        let song = a.and_then(|a| self.songs.get(&a.song_id));
        let (scope, page_id) = match c.scope {
            PersonalScope::Page { page_id } => ("page", Some(page_id)),
            PersonalScope::Song => ("song", None),
        };
        let fits = match library {
            Some(l) => personal_report(r, band, l)?.fits,
            None => draft.is_some_and(|d| d.draft.fit_status == FitStatus::Fits),
        };
        Ok(Some(PersonalItem {
            id: c.id.to_string(),
            revision: library.map(revision).transpose()?,
            member_id: c.member_id.to_string(),
            member_name: self
                .members
                .get(&c.member_id)
                .map(|m| m.display_name.clone()),
            arrangement_id: c.arrangement_id.to_string(),
            arrangement_name: a.map(|a| a.name.clone()),
            song_id: song.map(|s| s.id.to_string()),
            song_title: song.map(|s| s.title.clone()),
            scope,
            page_id: page_id.map(|p| p.to_string()),
            page_number: page_id
                .zip(a)
                .and_then(|(p, a)| a.page_number(p))
                .map(NonZeroU32::get),
            unreferenced: a.is_some_and(|a| is_unreferenced(c, a)),
            kind: body_kind(&c.body),
            preview: preview_text(c),
            in_library: library.is_some(),
            fits,
            has_draft: draft.is_some(),
            draft_fits: draft.map(|d| d.draft.fit_status == FitStatus::Fits),
        }))
    }
}

/// Sort key of list rows: song title, arrangement, member, song-wide first, page number
/// (unreferenced last), ID.
#[allow(clippy::type_complexity)]
fn row_key(
    i: &PersonalItem,
) -> (
    Option<String>,
    String,
    Option<String>,
    bool,
    bool,
    Option<u32>,
    String,
) {
    (
        i.song_title.as_deref().map(str::to_lowercase),
        i.arrangement_id.clone(),
        i.member_name.as_deref().map(str::to_lowercase),
        i.scope != "song",
        i.unreferenced,
        i.page_number,
        i.id.clone(),
    )
}

fn sorted(mut rows: Vec<PersonalItem>) -> Vec<PersonalItem> {
    rows.sort_by_key(row_key);
    rows
}

fn parse_failure(what: &str) -> LibraryError {
    LibraryError::InvalidArgument(format!("not a {what} ID"))
}

fn target_error(code: &'static str, problem: impl Into<String>) -> LibraryError {
    LibraryError::Invalid(vec![FieldError {
        field: "target".into(),
        code,
        problem: problem.into(),
    }])
}

/// Refuses a target that is not a page of `a`, or where `member` already has another item.
fn check_target(
    r: &Reader<'_>,
    band: BandId,
    a: &Arrangement,
    member: MemberId,
    scope: PersonalScope,
    except: Option<PersonalContentId>,
) -> cs_store::Result<Checked<()>> {
    if let PersonalScope::Page { page_id } = scope
        && !a.page_ids.contains(&page_id)
    {
        return Ok(Err(target_error(
            "invalid",
            format!(
                "page {page_id} is not a page of the arrangement \"{}\"",
                a.name
            ),
        )));
    }
    let taken = r
        .list_arrangement_personal_contents(band, a.id)?
        .iter()
        .any(|c| c.member_id == member && c.scope == scope && Some(c.id) != except);
    Ok(if taken {
        Err(target_error(
            "duplicate",
            "the member already has personal content there; edit it instead",
        ))
    } else {
        Ok(())
    })
}

/// The journal subject of an item: its arrangement (page number while the page is in it)
/// and member.
fn subject_of(r: &Reader<'_>, band: BandId, c: &PersonalContent) -> cs_store::Result<Subject> {
    let base = match r.get_arrangement(band, c.arrangement_id)? {
        Some(a) => match r.get_song(band, a.song_id)? {
            Some(song) => match c.scope {
                PersonalScope::Page { page_id } => Subject::page(&song, &a, Some(page_id)),
                PersonalScope::Song => Subject::arrangement(&song, &a),
            },
            None => Subject::empty(),
        },
        None => Subject::empty(),
    };
    Ok(match r.get_member(band, c.member_id)? {
        Some(m) => base.with_member(&m),
        None => base,
    })
}

fn load_item(
    r: &Reader<'_>,
    band: BandId,
    id: PersonalContentId,
) -> cs_store::Result<Checked<PersonalContent>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    Ok(r.get_personal_content(band, id)?.ok_or_else(|| {
        LibraryError::NotFound(format!("personal content {id} is not in this band"))
    }))
}

fn detail(
    r: &Reader<'_>,
    band: BandId,
    id: PersonalContentId,
) -> cs_store::Result<Checked<PersonalDetail>> {
    let library = r.get_personal_content(band, id)?;
    let names = Names::load(r, band)?;
    let Some(item) = names.item(r, band, library.as_ref(), id)? else {
        return Ok(Err(LibraryError::NotFound(format!(
            "personal content {id} is not in this band"
        ))));
    };
    let current = library.as_ref().map(revision).transpose()?;
    let draft = match names.drafts.get(&id) {
        Some(d) => Some(PersonalDraftDetail {
            page: editor_page(r, band, &d.draft.content)?,
            fit: personal_report(r, band, &d.draft.content)?,
            stale: d.draft.base_revision != current,
            base_revision: d.draft.base_revision.clone(),
            saved_at_ms: d.updated_at_ms,
            content: d.draft.content.clone(),
        }),
        None => None,
    };
    Ok(Ok(PersonalDetail {
        item,
        library_page: library
            .as_ref()
            .map(|c| editor_page(r, band, c))
            .transpose()?,
        library_fit: library
            .as_ref()
            .map(|c| personal_report(r, band, c))
            .transpose()?,
        library,
        draft,
    }))
}

/// [`detail`] of an item that must exist (after a write: a refusal would commit).
fn detail_after_write(
    w: &Writer<'_>,
    band: BandId,
    id: PersonalContentId,
) -> cs_store::Result<PersonalDetail> {
    detail(w, band, id)?.map_err(|_| {
        cs_store::StoreError::NotFound(cs_store::RecordRef::new(
            cs_store::RecordType::PersonalContent,
            id,
        ))
    })
}

/// Refuses an undo that changes or removes personal content with a local draft, or that
/// restores personal content whose member or arrangement is not in the library (called by
/// [`Library::undo`] for every entry; `after` is the state the undo starts from, `before` the
/// one it restores).
pub(crate) fn check_undo_personal(
    r: &Reader<'_>,
    band: BandId,
    before: &RecordSet,
    after: &RecordSet,
) -> cs_store::Result<Checked<()>> {
    let refuse = |why: String| Ok(Err(LibraryError::UndoNotPossible(why)));
    if !after.personal_contents.is_empty() {
        let drafts: BTreeSet<PersonalContentId> = r
            .list_personal_drafts(band)?
            .iter()
            .map(|d| d.draft.content.id)
            .collect();
        for c in &after.personal_contents {
            if drafts.contains(&c.id)
                && before.personal_contents.iter().find(|b| b.id == c.id) != Some(c)
            {
                return refuse(format!(
                    "personal content {} has an unsaved draft; finish or discard it first",
                    c.id
                ));
            }
        }
    }
    for c in &before.personal_contents {
        if after.personal_contents.iter().any(|a| a.id == c.id) {
            continue; // exists now; only restored items need their references
        }
        let member_ok = before.members.iter().any(|m| m.id == c.member_id)
            || r.get_member(band, c.member_id)?.is_some();
        if !member_ok {
            return refuse(
                "the member of this personal content is not in the library; restore the member \
                 from the trash first"
                    .into(),
            );
        }
        let arrangement_ok = before.arrangements.iter().any(|a| a.id == c.arrangement_id)
            || r.get_arrangement(band, c.arrangement_id)?.is_some();
        if !arrangement_ok {
            return refuse(
                "the arrangement of this personal content is not in the library; restore it \
                 from the trash first"
                    .into(),
            );
        }
    }
    Ok(Ok(()))
}

// =============================================================================================
// PDF assignment planning
// =============================================================================================

struct ParsedAssignment {
    member: MemberId,
    arrangement: ArrangementId,
    asset: AssetHash,
    request: PdfAssignment,
}

fn parse_assignment(request: &PdfAssignment) -> Result<ParsedAssignment, LibraryError> {
    Ok(ParsedAssignment {
        member: request
            .member_id
            .parse()
            .map_err(|_| parse_failure("member"))?,
        arrangement: request
            .arrangement_id
            .parse()
            .map_err(|_| parse_failure("arrangement"))?,
        asset: parse_asset(&request.asset)?,
        request: request.clone(),
    })
}

struct AssignPlan {
    preview: PdfAssignmentPreview,
    before: Vec<PersonalContent>,
    after: Vec<PersonalContent>,
    subject: Subject,
}

fn field(name: &str, code: &'static str, problem: String) -> FieldError {
    FieldError {
        field: name.into(),
        code,
        problem,
    }
}

#[allow(clippy::too_many_lines)]
fn assign_plan(
    r: &Reader<'_>,
    band: BandId,
    p: &ParsedAssignment,
) -> cs_store::Result<Checked<AssignPlan>> {
    let member = match load_member(r, band, p.member)? {
        Ok(m) => m,
        Err(e) => return Ok(Err(e)),
    };
    let (song, a) = match load_arrangement(r, band, p.arrangement)? {
        Ok(v) => v,
        Err(e) => return Ok(Err(e)),
    };
    let asset = match load_pdf(r, band, &p.asset)? {
        Ok(x) => x,
        Err(e) => return Ok(Err(e)),
    };
    let req = &p.request;
    let count = asset.pdf_page_count.unwrap_or(0);
    let stage_pages = u32::try_from(a.page_ids.len()).unwrap_or(u32::MAX);
    let mut errors = Vec::new();
    if req.pdf_pages.is_empty() {
        errors.push(field(
            "pdfPages",
            "empty",
            "choose at least one PDF page".into(),
        ));
    }
    for (i, &n) in req.pdf_pages.iter().enumerate() {
        if n == 0 || n > count {
            errors.push(field(
                &format!("pdfPages[{i}]"),
                "out_of_range",
                format!("the PDF has pages 1–{count}"),
            ));
        }
    }
    if req.first_page == 0 || req.first_page > stage_pages {
        errors.push(field(
            "firstPage",
            "out_of_range",
            format!("the arrangement has pages 1–{stage_pages}"),
        ));
    }
    if req.last_page < req.first_page || req.last_page > stage_pages {
        errors.push(field(
            "lastPage",
            "out_of_range",
            format!("the last page must be between the first page and {stage_pages}"),
        ));
    }
    let range = req.last_page.saturating_sub(req.first_page) as usize + 1;
    if range > MAX_ASSIGN_PAGES {
        errors.push(field(
            "lastPage",
            "out_of_range",
            format!("at most {MAX_ASSIGN_PAGES} stage pages at once"),
        ));
    }
    if req.mode == AssignMode::OneEach && req.pdf_pages.len() != range {
        errors.push(field(
            "pdfPages",
            "invalid",
            format!(
                "one PDF page per stage page: choose {range} PDF page(s), {} chosen",
                req.pdf_pages.len()
            ),
        ));
    }
    let zoom = req.zoom_percent.unwrap_or(100);
    if !(ZOOM_PERCENT_RANGE.0..=ZOOM_PERCENT_RANGE.1).contains(&zoom) {
        errors.push(field(
            "zoomPercent",
            "out_of_range",
            format!(
                "the zoom must be {}–{} %",
                ZOOM_PERCENT_RANGE.0, ZOOM_PERCENT_RANGE.1
            ),
        ));
    }
    let rotation = match Rotation::from_degrees(req.rotation.unwrap_or(0)) {
        Some(x) => x,
        None => {
            errors.push(field(
                "rotation",
                "invalid",
                "the rotation must be 0, 90, 180 or 270".into(),
            ));
            Rotation::R0
        }
    };
    if !errors.is_empty() {
        return Ok(Err(LibraryError::Invalid(errors)));
    }
    let fit = req.fit.unwrap_or(PdfFit::Page);
    let mut mine: Vec<PersonalContent> = r
        .list_arrangement_personal_contents(band, a.id)?
        .into_iter()
        .filter(|c| c.member_id == member.id)
        .collect();
    mine.sort_by_key(|c| c.id);
    let drafts: BTreeSet<PersonalContentId> = r
        .list_personal_drafts(band)?
        .iter()
        .map(|d| d.draft.content.id)
        .collect();

    let first = req.first_page as usize - 1;
    let mut rows = Vec::with_capacity(range);
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut blocking = Vec::new();
    let mut revisions = Vec::new();
    for (i, page_id) in a.page_ids[first..first + range].iter().enumerate() {
        let pdf_pages: Vec<u32> = match req.mode {
            AssignMode::All => req.pdf_pages.clone(),
            AssignMode::OneEach => vec![req.pdf_pages[i]],
        };
        let body = PersonalBody::PdfView(PdfView {
            asset: asset.hash.clone(),
            pdf_pages: pdf_pages
                .iter()
                .filter_map(|&n| NonZeroU32::new(n))
                .collect(),
            rotation,
            fit,
            zoom_percent: zoom,
        });
        let existing = mine
            .iter()
            .find(|c| c.scope == PersonalScope::Page { page_id: *page_id });
        let number = u32::try_from(first + i + 1).unwrap_or(u32::MAX);
        let row = match existing {
            None => {
                after.push(PersonalContent {
                    id: PersonalContentId::new_v7(),
                    band_id: band,
                    member_id: member.id,
                    arrangement_id: a.id,
                    scope: PersonalScope::Page { page_id: *page_id },
                    body,
                });
                AssignmentRow {
                    page_id: page_id.to_string(),
                    page_number: number,
                    change: "create",
                    personal_content_id: None,
                    before_kind: None,
                    before_pdf: None,
                    pdf_pages,
                    has_draft: false,
                }
            }
            Some(c) => {
                revisions.push(revision(c)?);
                let has_draft = drafts.contains(&c.id);
                if has_draft {
                    blocking.push(c.id.to_string());
                }
                let unchanged = c.body == body;
                if !unchanged {
                    before.push(c.clone());
                    after.push(PersonalContent { body, ..c.clone() });
                }
                AssignmentRow {
                    page_id: page_id.to_string(),
                    page_number: number,
                    change: if unchanged { "unchanged" } else { "replace" },
                    personal_content_id: Some(c.id.to_string()),
                    before_kind: Some(body_kind(&c.body)),
                    before_pdf: match &c.body {
                        PersonalBody::PdfView(v) => Some(AssignedPdf {
                            asset: v.asset.to_string(),
                            pdf_pages: v.pdf_pages.iter().map(|n| n.get()).collect(),
                        }),
                        _ => None,
                    },
                    pdf_pages,
                    has_draft,
                }
            }
        };
        rows.push(row);
    }
    // Defence in depth: every new body passes the gate (pages in range by construction).
    for c in &after {
        let report = personal_report(r, band, c)?;
        if !report.fits {
            return Ok(Err(does_not_fit(report)));
        }
    }
    let first_page = a.page_ids.get(first).copied();
    let mut preview = PdfAssignmentPreview {
        revision: String::new(),
        member_id: member.id.to_string(),
        member_name: member.display_name.clone(),
        arrangement_id: a.id.to_string(),
        arrangement_name: a.name.clone(),
        song_title: song.title.clone(),
        asset: (&asset).into(),
        creates: rows.iter().filter(|r| r.change == "create").count(),
        replaces: rows.iter().filter(|r| r.change == "replace").count(),
        rows,
        blocking_drafts: blocking,
    };
    preview.revision = json_revision(&(
        &preview,
        &p.request,
        revision(&a)?,
        revision(&member)?,
        &revisions,
    ))?;
    Ok(Ok(AssignPlan {
        preview,
        before,
        after,
        subject: Subject::page(&song, &a, first_page)
            .with_member(&member)
            .with_asset(&asset),
    }))
}

// =============================================================================================
// Library methods
// =============================================================================================

impl Library {
    /// What `member` sees on every stage page of `arrangement` (ADR-0007 resolution, library
    /// versions), with the pages to render and the member's items there.
    pub fn member_view(
        &self,
        band: BandId,
        member: MemberId,
        arrangement: ArrangementId,
    ) -> Result<MemberView, LibraryError> {
        self.store
            .read(|r| {
                let m = match load_member(r, band, member)? {
                    Ok(m) => m,
                    Err(e) => return Ok(Err(e)),
                };
                let (song, a) = match load_arrangement(r, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(member_view(r, band, &m, &song, &a)?))
            })
            .map_err(read_error)?
    }

    /// Every personal content item of `member` (all arrangements; draft-only items
    /// included), by song title, arrangement, scope and page number.
    pub fn personal_items(
        &self,
        band: BandId,
        member: MemberId,
    ) -> Result<Vec<PersonalItem>, LibraryError> {
        self.store
            .read(|r| {
                if let Err(e) = load_member(r, band, member)? {
                    return Ok(Err(e));
                }
                Ok(Ok(items_where(r, band, |c| c.member_id == member)?))
            })
            .map_err(read_error)?
    }

    /// One item (library version and/or local draft) for the editor.
    pub fn personal_detail(
        &self,
        band: BandId,
        id: PersonalContentId,
    ) -> Result<PersonalDetail, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                detail(r, band, id)
            })
            .map_err(read_error)?
    }

    /// Creates personal content of `member` for `arrangement` (`target`: one of its pages or
    /// the whole song) with `body`, as one undoable step (`create_personal_content`). Refused:
    /// unknown member/arrangement (`not_found`), a target that is not a page of the
    /// arrangement or already has an item of the member (`invalid_input` field `target`, codes
    /// `invalid` / `duplicate`), a body that breaks the domain rules (`invalid_input`) or does
    /// not fit (`does_not_fit`).
    pub fn create_personal(
        &self,
        band: BandId,
        member: MemberId,
        arrangement: ArrangementId,
        target: PersonalTarget,
        body: &PersonalBody,
    ) -> Result<Edited<PersonalDetail>, LibraryError> {
        let mut content = PersonalContent {
            id: PersonalContentId::new_v7(),
            band_id: band,
            member_id: member,
            arrangement_id: arrangement,
            scope: target.into(),
            body: body.clone(),
        };
        content.canonicalize();
        if let Err(errs) = content.validate() {
            return Err(LibraryError::Invalid(
                errs.iter().map(field_error).collect(),
            ));
        }
        self.store
            .write(move |w| {
                if let Err(e) = load_member(w, band, member)? {
                    return Ok(Err(e));
                }
                let (_, a) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_target(w, band, &a, member, content.scope, None)? {
                    return Ok(Err(e));
                }
                let report = personal_report(w, band, &content)?;
                if !report.fits {
                    return Ok(Err(does_not_fit(report)));
                }
                let subject = subject_of(w, band, &content)?;
                let id = content.id;
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::CreatePersonalContent,
                    &subject,
                    RecordSet::default(),
                    RecordSet::personal(vec![content]),
                )?;
                Ok(Ok(Edited {
                    value: detail_after_write(w, band, id)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// "Make my own version": copies the **library version** of shared page `page` (lyrics →
    /// rich text, canvas → canvas) as `member`'s page-scoped item for it. If the copy fits the
    /// personal frame it enters the library at once (`create_personal_content`); otherwise it
    /// becomes a draft-only item (`item.inLibrary: false`, `undo: null`, the draft's fit
    /// report says what to fix). Refused like [`Library::create_personal`] when the member
    /// already has an item for the page (also a draft-only one).
    pub fn make_own_version(
        &self,
        band: BandId,
        member: MemberId,
        page: PageId,
    ) -> Result<Edited<PersonalDetail>, LibraryError> {
        self.store
            .write(move |w| {
                if let Err(e) = load_member(w, band, member)? {
                    return Ok(Err(e));
                }
                let Some(shared) = w.get_page(band, page)? else {
                    return Ok(Err(LibraryError::NotFound(format!(
                        "page {page} is not in this band"
                    ))));
                };
                let (_, a) = match load_arrangement(w, band, shared.arrangement_id)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                let scope = PersonalScope::Page { page_id: page };
                if let Err(e) = check_target(w, band, &a, member, scope, None)? {
                    return Ok(Err(e));
                }
                let pending = w.list_personal_drafts(band)?.into_iter().any(|d| {
                    d.draft.content.member_id == member
                        && d.draft.content.arrangement_id == a.id
                        && d.draft.content.scope == scope
                });
                if pending {
                    return Ok(Err(target_error(
                        "duplicate",
                        "the member already has an unsaved version of this page; open it",
                    )));
                }
                let body = match shared.layout {
                    Layout::Flow => PersonalBody::RichText(shared.document.clone()),
                    Layout::Canvas => PersonalBody::Canvas(shared.document.clone()),
                };
                let mut content = PersonalContent {
                    id: PersonalContentId::new_v7(),
                    band_id: band,
                    member_id: member,
                    arrangement_id: a.id,
                    scope,
                    body,
                };
                content.canonicalize();
                let id = content.id;
                let report = personal_report(w, band, &content)?;
                if !report.fits {
                    // Never lose the copy: keep it as a draft-only item to fix.
                    w.save_personal_draft(
                        band,
                        &PersonalDraft {
                            content,
                            base_revision: None,
                            fit_status: FitStatus::DoesntFit,
                        },
                    )?;
                    return Ok(Ok(Edited {
                        value: detail_after_write(w, band, id)?,
                        undo: None,
                    }));
                }
                let subject = subject_of(w, band, &content)?;
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::CreatePersonalContent,
                    &subject,
                    RecordSet::default(),
                    RecordSet::personal(vec![content]),
                )?;
                Ok(Ok(Edited {
                    value: detail_after_write(w, band, id)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Autosave: stores `body` as the local draft of item `id` and returns after it is
    /// durable. `base_revision` = the library revision the editor started from (recorded when
    /// the draft is created, ignored while one exists). The body is **not** refused for being
    /// invalid or too large ([`PersonalDraftSaved::fit`]); a body equal to the library version
    /// removes the draft. Never written to the outbox or the undo log.
    pub fn save_personal_draft(
        &self,
        band: BandId,
        id: PersonalContentId,
        base_revision: Option<&str>,
        body: &PersonalBody,
    ) -> Result<PersonalDraftSaved, LibraryError> {
        let base_revision = base_revision.map(str::to_owned);
        let body = body.clone();
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let library = w.get_personal_content(band, id)?;
                let existing = w.get_personal_draft(band, id)?;
                let had_draft = existing.is_some();
                let (base, mut edited) = match (existing, &library) {
                    (Some(d), _) => (d.draft.base_revision, d.draft.content),
                    (None, Some(c)) => (base_revision, c.clone()),
                    (None, None) => {
                        return Ok(Err(LibraryError::NotFound(format!(
                            "personal content {id} is not in this band"
                        ))));
                    }
                };
                edited.body = body;
                edited.canonicalize();
                let fit = personal_report(w, band, &edited)?;
                let current = library.as_ref().map(revision).transpose()?;
                let unchanged = library.as_ref().is_some_and(|c| {
                    let mut canonical = c.clone();
                    canonical.canonicalize();
                    canonical == edited
                });
                let saved_at_ms = if unchanged {
                    if had_draft {
                        w.delete_personal_draft(band, id)?;
                    }
                    None
                } else {
                    Some(w.save_personal_draft(
                        band,
                        &PersonalDraft {
                            content: edited,
                            base_revision: base.clone(),
                            fit_status: if fit.fits {
                                FitStatus::Fits
                            } else {
                                FitStatus::DoesntFit
                            },
                        },
                    )?)
                };
                Ok(Ok(PersonalDraftSaved {
                    personal_content_id: id.to_string(),
                    saved_at_ms,
                    stale: saved_at_ms.is_some() && base != current,
                    base_revision: base,
                    fit,
                }))
            })
            .map_err(edit_error)?
    }

    /// Removes the local draft of item `id` (the UI confirms; not undoable). A draft-only
    /// item is gone afterwards. Returns whether there was a draft.
    pub fn discard_personal_draft(
        &self,
        band: BandId,
        id: PersonalContentId,
    ) -> Result<bool, LibraryError> {
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                if w.get_personal_draft(band, id)?.is_none() {
                    return Ok(Ok(false));
                }
                w.delete_personal_draft(band, id)?;
                Ok(Ok(true))
            })
            .map_err(edit_error)?
    }

    /// The fit gate for a personal draft: if it passes, it becomes the library version and
    /// the draft is removed, in one transaction (`update_personal_content`, or
    /// `create_personal_content` for a draft-only item). `expected_revision` = the library
    /// revision the editor showed (`None` for a draft-only item); another one →
    /// `stale_record`. Refused, the draft kept: `does_not_fit`; for a draft-only item also
    /// `not_found` (its member or arrangement is not in the library) and `invalid_input` field
    /// `target` (the page left the arrangement, or the member has another item there).
    /// Without a draft: the current detail, `undo: null`.
    pub fn finish_personal(
        &self,
        band: BandId,
        id: PersonalContentId,
        expected_revision: Option<&str>,
    ) -> Result<Edited<PersonalDetail>, LibraryError> {
        let expected = expected_revision.map(str::to_owned);
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let library = w.get_personal_content(band, id)?;
                let Some(stored) = w.get_personal_draft(band, id)? else {
                    return Ok(detail(w, band, id)?.map(|value| Edited { value, undo: None }));
                };
                if library.as_ref().map(revision).transpose()? != expected {
                    return Ok(Err(LibraryError::StaleRecord(
                        "the library version of this personal content changed since it was \
                         loaded; load it again – the draft is kept"
                            .into(),
                    )));
                }
                let mut finished = stored.draft.content;
                finished.canonicalize();
                let undo = match library {
                    Some(current) => {
                        // Identity and target stay with the library version.
                        let finished = PersonalContent {
                            body: finished.body,
                            ..current.clone()
                        };
                        let report = personal_report(w, band, &finished)?;
                        if !report.fits {
                            return Ok(Err(does_not_fit(report)));
                        }
                        let subject = subject_of(w, band, &current)?;
                        commit_edit(
                            w,
                            band,
                            EditAction::UpdatePersonalContent,
                            &subject,
                            RecordSet::personal(vec![current]),
                            RecordSet::personal(vec![finished]),
                        )?
                    }
                    None => {
                        let report = personal_report(w, band, &finished)?;
                        if !report.fits {
                            return Ok(Err(does_not_fit(report)));
                        }
                        if w.get_member(band, finished.member_id)?.is_none() {
                            return Ok(Err(LibraryError::NotFound(
                                "the member of this draft is not in the library; the draft is \
                                 kept"
                                    .into(),
                            )));
                        }
                        let Some(a) = w.get_arrangement(band, finished.arrangement_id)? else {
                            return Ok(Err(LibraryError::NotFound(
                                "the arrangement of this draft is not in the library; the \
                                 draft is kept"
                                    .into(),
                            )));
                        };
                        if let Err(e) =
                            check_target(w, band, &a, finished.member_id, finished.scope, Some(id))?
                        {
                            return Ok(Err(e));
                        }
                        let subject = subject_of(w, band, &finished)?;
                        commit_edit(
                            w,
                            band,
                            EditAction::CreatePersonalContent,
                            &subject,
                            RecordSet::default(),
                            RecordSet::personal(vec![finished]),
                        )?
                    }
                };
                w.delete_personal_draft(band, id)?;
                Ok(Ok(Edited {
                    value: detail_after_write(w, band, id)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Every item with a local draft (unsaved work, also after a restart), sorted like
    /// [`Library::personal_items`].
    pub fn personal_drafts(&self, band: BandId) -> Result<Vec<PersonalItem>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let names = Names::load(r, band)?;
                let mut out = Vec::new();
                for id in names.drafts.keys() {
                    let library = r.get_personal_content(band, *id)?;
                    out.extend(names.item(r, band, library.as_ref(), *id)?);
                }
                Ok(Ok(sorted(out)))
            })
            .map_err(read_error)?
    }

    /// Moves item `id` to the trash (undo entry `delete_personal_content`; restore with
    /// [`Library::undo`]). Refused with `in_use` (`Usage.personalDrafts`) while it has a local
    /// draft, `stale_record` if it changed since `expected_revision`.
    pub fn delete_personal(
        &self,
        band: BandId,
        id: PersonalContentId,
        expected_revision: &str,
    ) -> Result<UndoEntry, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_item(w, band, id)? {
                    Ok(c) => c,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "personal content")? {
                    return Ok(Err(e));
                }
                if w.get_personal_draft(band, id)?.is_some() {
                    return Ok(Err(in_use(
                        "the personal content",
                        Usage {
                            personal_contents: 1,
                            personal_drafts: 1,
                            ..Usage::default()
                        },
                    )));
                }
                let subject = subject_of(w, band, &current)?;
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DeletePersonalContent,
                    &subject,
                    RecordSet::personal(vec![current]),
                    RecordSet::default(),
                )?;
                Ok(undo.ok_or_else(nothing_written))
            })
            .map_err(edit_error)?
    }

    /// Gives item `id` another target in its arrangement (undo entry
    /// `retarget_personal_content`): reassigns unreferenced content to a page, or switches
    /// between page and song-wide. Refused like [`Library::create_personal`] (`target`
    /// `invalid` / `duplicate`); `stale_record` on another revision. A local draft keeps its
    /// edits and becomes stale (finish takes the new revision). Same target → `undo: null`.
    pub fn retarget_personal(
        &self,
        band: BandId,
        id: PersonalContentId,
        expected_revision: &str,
        target: PersonalTarget,
    ) -> Result<Edited<PersonalDetail>, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_item(w, band, id)? {
                    Ok(c) => c,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "personal content")? {
                    return Ok(Err(e));
                }
                let scope = PersonalScope::from(target);
                if scope == current.scope {
                    return Ok(Ok(Edited {
                        value: detail_after_write(w, band, id)?,
                        undo: None,
                    }));
                }
                let (_, a) = match load_arrangement(w, band, current.arrangement_id)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_target(w, band, &a, current.member_id, scope, Some(id))? {
                    return Ok(Err(e));
                }
                let updated = PersonalContent {
                    scope,
                    ..current.clone()
                };
                // The new target may have another frame (M3.9a-2).
                let report = personal_report(w, band, &updated)?;
                if !report.fits {
                    return Ok(Err(does_not_fit(report)));
                }
                let subject = subject_of(w, band, &updated)?;
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::RetargetPersonalContent,
                    &subject,
                    RecordSet::personal(vec![current]),
                    RecordSet::personal(vec![updated]),
                )?;
                Ok(Ok(Edited {
                    value: detail_after_write(w, band, id)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Page-scoped items whose page is no longer in their arrangement (ADR-0007; never
    /// deleted or re-attached automatically), of `member` or of every member (`None`).
    pub fn unreferenced_personal(
        &self,
        band: BandId,
        member: Option<MemberId>,
    ) -> Result<Vec<PersonalItem>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let rows = items_where(r, band, |c| member.is_none_or(|m| c.member_id == m))?;
                Ok(Ok(rows
                    .into_iter()
                    .filter(|i| i.unreferenced && i.in_library)
                    .collect()))
            })
            .map_err(read_error)?
    }

    /// What assigning PDF pages to a range of stage pages would do (writes nothing). Refused:
    /// unknown member/arrangement/PDF (`not_found`), not a PDF (`invalid_argument`), range or
    /// page errors (`invalid_input`: `pdfPages[i]`, `pdfPages`, `firstPage`, `lastPage`,
    /// `zoomPercent`, `rotation`).
    pub fn preview_pdf_assignment(
        &self,
        band: BandId,
        request: &PdfAssignment,
    ) -> Result<PdfAssignmentPreview, LibraryError> {
        let p = parse_assignment(request)?;
        self.store
            .read(|r| Ok(assign_plan(r, band, &p)?.map(|plan| plan.preview)))
            .map_err(read_error)?
    }

    /// Applies a previewed assignment (same request, the preview's `revision`; another one →
    /// `stale_record`) as **one** undoable step (`assign_pdf`): new page-scoped PDF views for
    /// pages without an item of the member, the body of existing page items replaced. Refused
    /// with `in_use` (`Usage.personalDrafts`) while an item in the range has a local draft.
    /// Nothing to change → `undo: null`.
    pub fn assign_pdf(
        &self,
        band: BandId,
        request: &PdfAssignment,
        expected_revision: &str,
    ) -> Result<Edited<PdfAssignmentPreview>, LibraryError> {
        let p = parse_assignment(request)?;
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let plan = match assign_plan(w, band, &p)? {
                    Ok(plan) => plan,
                    Err(e) => return Ok(Err(e)),
                };
                if plan.preview.revision != expected {
                    return Ok(Err(LibraryError::StaleRecord(
                        "the member's personal content, the pages or the PDF changed since the \
                         preview; preview the assignment again"
                            .into(),
                    )));
                }
                if !plan.preview.blocking_drafts.is_empty() {
                    return Ok(Err(in_use(
                        "the PDF assignment",
                        Usage {
                            personal_contents: plan.preview.blocking_drafts.len(),
                            personal_drafts: plan.preview.blocking_drafts.len(),
                            ..Usage::default()
                        },
                    )));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::AssignPdf,
                    &plan.subject,
                    RecordSet::personal(plan.before),
                    RecordSet::personal(plan.after),
                )?;
                Ok(Ok(Edited {
                    value: plan.preview,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }
}

/// Rows of every item (library and draft-only) matching `which`, sorted.
fn items_where(
    r: &Reader<'_>,
    band: BandId,
    which: impl Fn(&PersonalContent) -> bool,
) -> cs_store::Result<Vec<PersonalItem>> {
    let names = Names::load(r, band)?;
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for c in r.list_personal_contents(band)? {
        if which(&c) {
            seen.insert(c.id);
            out.extend(names.item(r, band, Some(&c), c.id)?);
        }
    }
    for (id, d) in &names.drafts {
        if !seen.contains(id) && which(&d.draft.content) {
            out.extend(names.item(r, band, None, *id)?);
        }
    }
    Ok(sorted(out))
}

fn member_view(
    r: &Reader<'_>,
    band: BandId,
    m: &BandMember,
    song: &Song,
    a: &Arrangement,
) -> cs_store::Result<MemberView> {
    let names = Names::load(r, band)?;
    let mut mine: Vec<PersonalContent> = r
        .list_arrangement_personal_contents(band, a.id)?
        .into_iter()
        .filter(|c| c.member_id == m.id)
        .collect();
    mine.sort_by_key(|c| c.id);
    let song_item = mine.iter().find(|c| c.scope == PersonalScope::Song);
    let uses_page_items = mine.iter().any(
        |c| matches!(c.scope, PersonalScope::Page { page_id } if a.page_ids.contains(&page_id)),
    );
    let mut pages = Vec::with_capacity(a.page_ids.len());
    for (i, page_id) in a.page_ids.iter().enumerate() {
        let shared = r.get_page(band, *page_id)?.ok_or_else(|| {
            cs_store::StoreError::NotFound(cs_store::RecordRef::new(
                cs_store::RecordType::Page,
                page_id,
            ))
        })?;
        let own = mine
            .iter()
            .find(|c| c.scope == PersonalScope::Page { page_id: *page_id });
        let (source, item) = match (own, song_item) {
            (Some(c), _) => ("own_page", Some(c)),
            (None, Some(c)) => ("own_song", Some(c)),
            (None, None) => ("shared", None),
        };
        let (shown, fits) = match item {
            Some(c) => {
                let shown = personal_page_on(c, &shared);
                let fits = personal_report_on(r, band, c, &shown)?.fits;
                (shown, fits)
            }
            None => (shared.clone(), page_report(r, band, &shared)?.fits),
        };
        pages.push(StagePageView {
            page_id: page_id.to_string(),
            number: u32::try_from(i + 1).unwrap_or(u32::MAX),
            source,
            personal_content_id: item.map(|c| c.id.to_string()),
            own_page_item: own.map(|c| c.id.to_string()),
            shown,
            fits,
            has_draft: item.is_some_and(|c| names.drafts.contains_key(&c.id)),
            shared_revision: revision(&shared)?,
            new_without_personal: own.is_none() && uses_page_items,
        });
    }
    let items = items_where(r, band, |c| c.member_id == m.id && c.arrangement_id == a.id)?;
    let song_row = match song_item {
        Some(c) => names.item(r, band, Some(c), c.id)?,
        None => None,
    };
    Ok(MemberView {
        member_id: m.id.to_string(),
        member_name: m.display_name.clone(),
        member_active: m.active,
        song_id: song.id.to_string(),
        song_title: song.title.clone(),
        arrangement_id: a.id.to_string(),
        arrangement_name: a.name.clone(),
        arrangement_revision: revision(a)?,
        pages_without_personal: pages.iter().filter(|p| p.new_without_personal).count(),
        pages,
        song_item: song_row,
        items: sort_view_items(items),
    })
}

/// Items of one arrangement: song-wide first, then by page number, unreferenced last, then ID.
fn sort_view_items(mut items: Vec<PersonalItem>) -> Vec<PersonalItem> {
    items.sort_by(|x, y| {
        (x.scope != "song", x.unreferenced, x.page_number, &x.id).cmp(&(
            y.scope != "song",
            y.unreferenced,
            y.page_number,
            &y.id,
        ))
    });
    items
}
