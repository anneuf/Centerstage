//! Pages of an arrangement (M3.3a): the page list (create, duplicate, delete, reorder),
//! device-local drafts with autosave and the fit gate that lets a draft become the library
//! version (ADR-0013). The page editor UI is M3.3c.
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::page_list`] | the pages of an arrangement in order, with revisions, fit and draft state |
//! | [`Library::create_page`] | new **empty lyrics page** in the library at a position (default: the end) |
//! | [`Library::create_page_with_layout`] | the same with a layout: lyrics (`flow`) or an **empty canvas page** (`canvas`, M3.6a) |
//! | [`Library::duplicate_page`] | copy of a page's **library version** right after it |
//! | [`Library::delete_page`] | page → trash (restore with [`Library::undo`]) |
//! | [`Library::reorder_pages`] | explicit new page order (every page exactly once) |
//! | [`Library::page_detail`] | library version + local draft (if any) + a [`FitReport`] for each |
//! | [`Library::save_draft`] | autosave: stores the edited `cs.page` document as the local draft |
//! | [`Library::finish_page`] | fit gate: a fitting draft becomes the library version |
//! | [`Library::discard_draft`] | drops the local draft (back to the library version) |
//! | [`Library::page_drafts`] | every local draft of the band (e.g. "unsaved pages" after a restart) |
//! | [`fit_report`] | the gate's check for one page, without saving anything |
//!
//! # Rules
//!
//! - **Library edits go through the edit journal** like song and arrangement edits
//!   ([`crate::edit`]): one transaction with the outbox rows and an undo entry, revision checks
//!   (`stale_record`), band scoping. A deleted page goes to the **trash**; restoring puts it
//!   back into its arrangement as the arrangement is *now* (at its old position, or at the end
//!   if there are fewer pages now), so later page edits are not undone with it.
//! - **A new page is an empty library page, not a draft** (decision M3.3a): an empty lyrics
//!   page always fits, so it can enter the library at once; the page list and the page order
//!   only ever name library pages, and a crash right after "new page" leaves a normal page. Its
//!   content is then edited through a draft like any other page. (Pages that start as drafts
//!   without a library version – text import, M3.3d – are already supported by
//!   [`Library::finish_page`]: they are added at their intended position if one was
//!   recorded (text import, see `intended_index`), else at the end of their arrangement.)
//! - **Documents are stored in the canonical span form** (`cs_domain::document`, ADR-0013):
//!   [`Library::save_draft`], [`Library::finish_page`] and [`Library::duplicate_page`]
//!   canonicalize (merge adjacent spans with the same style, drop empty spans; same meaning),
//!   so opening and saving an unchanged page changes nothing. A draft equal to the library
//!   version *in canonical form* is not kept.
//! - **Drafts are device-local** (`cs-store` table `page_drafts`): never in the outbox or the
//!   undo log, never exported to the band repository, never in a show snapshot. A draft holds
//!   the complete page (layout and style from the library version, document from the editor)
//!   and the library revision it started from (`base_revision`). [`Library::save_draft`] never
//!   refuses work in progress because of its content: invalid or overflowing documents are
//!   saved (and reported), so nothing typed is lost. A draft whose content equals the library
//!   version is not kept.
//! - **Fit gate** ([`Library::finish_page`]): the draft passes `Page::validate` and
//!   `cs_domain::fit::check_fit` with the production metrics ([`ArimoMetrics`]); then it
//!   replaces the library version, and the draft is removed, in one transaction (outbox +
//!   undo entry). Otherwise [`LibraryError::DoesNotFit`] with the [`FitReport`] and nothing
//!   changes; the UI offers *fix now* (keep editing), *keep as draft* (do nothing: the draft
//!   stays, the library version stays active for everyone) or *discard*
//!   ([`Library::discard_draft`]). Missing glyphs are reported but do not block (they are
//!   measured on the safe side, ADR-0013 amendment M2.4b).
//! - **Conflicts are explicit**: if the library version changed after the draft started (an
//!   import), the draft is `stale`; `finish_page` takes the library revision the editor
//!   showed and refuses a different one (`stale_record`), so the UI must show both versions
//!   before the draft can replace the newer library version.
//! - **Drafts block destructive steps**: deleting a page, arrangement or song with a draft is
//!   refused (`in_use`, the drafts are listed in [`Usage::drafts`]), and so is an undo that
//!   would change or remove a page with a draft.
//! - **Canvas pages** (M3.6a) use the same lifecycle: an empty canvas page enters the library
//!   at once, its elements are edited through drafts and leave through the same gate. The
//!   gate adds for canvas pages: every element inside the design canvas (`outside_frame`)
//!   and at least [`cs_domain::fit::MIN_ELEMENT_SIZE_PX`] (8 px) wide and tall
//!   (`element_too_small`); text box lines measured like lyrics lines (same Arimo metrics and
//!   page font, no inset, top-aligned) against the box (`line_too_wide`, `too_tall`,
//!   `chord_past_right_edge`, `chords_overlap`, with the amount in canvas px); and the asset
//!   references against the band's assets (`unknown_asset`, `wrong_asset_type`,
//!   `pdf_page_out_of_range`; checked by the library methods – [`fit_report`] alone is pure).
//!   A page keeps its layout: a lyrics block on a canvas page (or the reverse) is `invalid`
//!   (no conversion between the layouts). Copying, clipboard and undo *inside* one editing
//!   session are the editor's job; page-level undo is the journal.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{AssetHash, AssetMime};
use cs_domain::document::{Block, ElementKind};
use cs_domain::fit::{FitViolationKind, check_fit};
use cs_domain::id::{ArrangementId, BandId};
use cs_domain::metrics::ArimoMetrics;
use cs_domain::page::{CanvasSize, Page, PageStyle};
use cs_domain::song::Song;
use cs_store::{
    DraftPosition, FitStatus, PageDraft, PendingChange, Reader, RecordRef, RecordType, StoreError,
    StoredPageDraft, Writer,
};
use serde::Serialize;

use crate::edit::{
    Checked, EditAction, Edited, RecordSet, Subject, Usage, check_revision, commit_edit, drafts_in,
    edit_error, in_use, load_arrangement, nothing_written, read_error, record_changes, revision,
};
use crate::library::{Library, LibraryError};

/// The `cs.page` document type the page methods take (re-exported so callers such as the
/// desktop need not link `cs-domain` to name it).
pub use cs_domain::document::PageDocument;
/// Page ID type of the page methods; parse UI input with [`crate::library::parse_page_id`].
pub use cs_domain::id::PageId;
/// Page layout of [`Library::create_page_with_layout`] (`flow` = lyrics, `canvas`).
pub use cs_domain::page::Layout;

/// Longest page preview text in a [`PageSummary`] (characters).
pub const PREVIEW_CHARS: usize = 80;

// =============================================================================================
// Public types
// =============================================================================================

/// Result of the fit gate for one page (ADR-0013).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FitReport {
    /// The page may enter the library (`problems` is empty).
    pub fits: bool,
    /// What blocks it, in document order (structure first).
    pub problems: Vec<FitProblem>,
    /// Characters without a glyph in the stage font (drawn with another font, measured on the
    /// safe side). A warning only; does not block.
    pub missing_glyphs: Vec<String>,
}

/// One reason a page cannot leave the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FitProblem {
    /// `line_too_wide`, `too_tall`, `chords_overlap`, `chord_past_right_edge`,
    /// `outside_frame`, `element_too_small` (canvas element below
    /// [`cs_domain::fit::MIN_ELEMENT_SIZE_PX`], M3.6a), `invalid` (structure, e.g. a chord
    /// anchor past the line end), or for canvas elements whose asset is wrong (M3.6a, checked
    /// against the band's assets by the library methods, not by [`fit_report`]):
    /// `unknown_asset` (not in the band's assets), `wrong_asset_type` (an image element on a
    /// PDF or a PDF view on an image) and `pdf_page_out_of_range` (a PDF view page past the
    /// PDF's last page).
    pub code: &'static str,
    /// Location like a validation error (`page.document.blocks[0].lines[3].chords[1]`).
    pub path: String,
    /// Indexes parsed from `path` (0-based), for the editor's marks.
    pub block: Option<usize>,
    pub line: Option<usize>,
    pub element: Option<usize>,
    pub chord: Option<usize>,
    /// `chords_overlap`: the chord (index in the same line) this one overlaps.
    pub other_chord: Option<usize>,
    /// How much is too wide/tall/far (`element_too_small`: too narrow/low), in canvas px,
    /// rounded up (`None` for overlaps, structure and asset problems).
    pub excess_px: Option<u32>,
    /// English detail.
    pub detail: String,
}

/// One page in [`PageList`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSummary {
    pub id: String,
    /// 1-based.
    pub number: u32,
    /// Library revision (pass to [`Library::delete_page`]).
    pub revision: String,
    pub layout: Layout,
    /// First non-blank line of the library version (at most [`PREVIEW_CHARS`] characters).
    pub preview: Option<String>,
    /// The library version passes the fit gate (`false` only for pages that entered the
    /// library another way, e.g. from an older app version).
    pub fits: bool,
    pub has_draft: bool,
    /// The draft's fit status at its last save; `None` without a draft.
    pub draft_fits: Option<bool>,
}

/// The pages of an arrangement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageList {
    pub arrangement_id: String,
    pub song_id: String,
    /// Pass to [`Library::reorder_pages`].
    pub arrangement_revision: String,
    pub pages: Vec<PageSummary>,
    /// Drafts of this arrangement whose page is not in the library (a new page from a text
    /// import, or a page an import removed): page IDs, open with [`Library::page_detail`].
    pub unlisted_drafts: Vec<String>,
}

/// A page created by [`Library::create_page`] / [`Library::duplicate_page`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCreated {
    pub page_id: String,
    pub list: PageList,
}

/// A page with its local draft, for the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDetail {
    pub page_id: String,
    pub arrangement_id: String,
    /// `None` if the arrangement is not in the library (only possible for a draft).
    pub song_id: Option<String>,
    /// 1-based; `None` if the page is not in the library.
    pub number: Option<u32>,
    /// Library revision: pass to [`Library::save_draft`] and [`Library::finish_page`].
    /// `None` = the page is not in the library (draft only).
    pub revision: Option<String>,
    /// The library version (`cs-domain` page record, `snake_case` fields as in the band
    /// repository); `None` = not in the library.
    pub library: Option<Page>,
    pub library_fit: Option<FitReport>,
    pub draft: Option<DraftDetail>,
}

/// A local draft in [`PageDetail`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftDetail {
    pub page: Page,
    /// Library revision the draft started from (`None` = a page that was not in the library).
    pub base_revision: Option<String>,
    /// The library version changed (or disappeared) since the draft started: show both
    /// versions before finishing.
    pub stale: bool,
    /// Last autosave (UTC ms).
    pub saved_at_ms: i64,
    pub fit: FitReport,
}

/// Result of [`Library::save_draft`] (sent after the draft is durable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSaved {
    pub page_id: String,
    /// When the draft was stored (UTC ms); `None` if the content equals the library version
    /// and no draft is kept (an earlier draft of the page was removed).
    pub saved_at_ms: Option<i64>,
    pub base_revision: Option<String>,
    /// See [`DraftDetail::stale`].
    pub stale: bool,
    pub fit: FitReport,
}

/// One local draft in [`Library::page_drafts`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSummary {
    pub page_id: String,
    pub arrangement_id: String,
    pub arrangement_name: Option<String>,
    pub song_id: Option<String>,
    pub song_title: Option<String>,
    /// 1-based; `None` if the page is not in the library.
    pub page_number: Option<u32>,
    pub in_library: bool,
    /// See [`DraftDetail::stale`].
    pub stale: bool,
    /// Fit status at the last save.
    pub fits: bool,
    pub saved_at_ms: i64,
}

// =============================================================================================
// Fit report
// =============================================================================================

/// The fit gate for `page`: structural validation (`Page::validate`) and the fit rule
/// (`cs_domain::fit::check_fit` with [`ArimoMetrics`], the production stage font metrics).
/// Canvas pages (M3.6a): every element inside the frame and at least
/// [`cs_domain::fit::MIN_ELEMENT_SIZE_PX`] wide and tall, text box lines measured like lyrics
/// lines (same font and size, no inset, top-aligned) against the box. Pure: the asset
/// references are checked by the library methods ([`Library::save_draft`],
/// [`Library::finish_page`], [`Library::page_list`], [`Library::page_detail`]), which add
/// `unknown_asset` / `wrong_asset_type` / `pdf_page_out_of_range` problems.
#[must_use]
pub fn fit_report(page: &Page) -> FitReport {
    let mut problems = Vec::new();
    if let Err(errors) = page.validate() {
        for e in errors {
            problems.push(problem(&e.path, "invalid", None, None, e.kind.to_string()));
        }
    }
    for v in check_fit(page, &ArimoMetrics) {
        let (code, excess, other, detail) = match v.kind {
            FitViolationKind::LineTooWide { width, available } => (
                "line_too_wide",
                Some(excess_px(width, available)),
                None,
                format!("the line is {width:.1} px wide, {available:.1} px are available"),
            ),
            FitViolationKind::TooTall { height, available } => (
                "too_tall",
                Some(excess_px(height, available)),
                None,
                format!("the content is {height:.1} px tall, {available:.1} px are available"),
            ),
            FitViolationKind::ChordsOverlap { other_chord } => (
                "chords_overlap",
                None,
                Some(other_chord),
                format!("the chord label overlaps chord {other_chord} of the same line"),
            ),
            FitViolationKind::ChordPastRightEdge { right, available } => (
                "chord_past_right_edge",
                Some(excess_px(right, available)),
                None,
                format!("the chord label ends at {right:.1} px, {available:.1} px are available"),
            ),
            FitViolationKind::OutsideFrame {
                right,
                bottom,
                width,
                height,
            } => (
                "outside_frame",
                Some(
                    u32::try_from(
                        right
                            .saturating_sub(u64::from(width))
                            .max(bottom.saturating_sub(u64::from(height))),
                    )
                    .unwrap_or(u32::MAX),
                ),
                None,
                format!(
                    "the element ends at {right}×{bottom} px, the frame is {width}×{height} px"
                ),
            ),
            FitViolationKind::ElementTooSmall { w, h, min } => (
                "element_too_small",
                Some(min.saturating_sub(w).max(min.saturating_sub(h)).max(1)),
                None,
                format!("the element is {w}×{h} px, at least {min}×{min} px are needed"),
            ),
        };
        problems.push(problem(&v.path, code, excess, other, detail));
    }
    let mut text = String::new();
    for line in page.document.lines() {
        text.push_str(&line.text());
        for chord in &line.chords {
            text.push_str(&chord.symbol);
        }
    }
    FitReport {
        fits: problems.is_empty(),
        problems,
        missing_glyphs: ArimoMetrics
            .missing_glyphs(&text)
            .into_iter()
            .map(String::from)
            .collect(),
    }
}

fn problem(
    path: &str,
    code: &'static str,
    excess_px: Option<u32>,
    other_chord: Option<usize>,
    detail: String,
) -> FitProblem {
    FitProblem {
        code,
        path: path.to_owned(),
        block: index_after(path, "blocks["),
        line: index_after(path, "lines["),
        element: index_after(path, "elements["),
        chord: index_after(path, "chords["),
        other_chord,
        excess_px,
        detail,
    }
}

/// The number in `…key<n>]…` of a path.
fn index_after(path: &str, key: &str) -> Option<usize> {
    let rest = &path[path.find(key)? + key.len()..];
    rest[..rest.find(']')?].parse().ok()
}

/// `value - available` in whole px, rounded up (a violation is always at least 1 px).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn excess_px(value: f32, available: f32) -> u32 {
    // `as` saturates (NaN → 0); the difference is positive for every violation.
    (value - available).max(0.0).ceil().max(1.0) as u32
}

/// What the asset check needs to know about one asset.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AssetFacts {
    pub(crate) mime: AssetMime,
    pub(crate) pdf_page_count: Option<u32>,
}

/// The asset references of a canvas page against the band's assets (M3.6a): every image
/// element names an image asset (PNG/JPEG), every PDF view a PDF asset and only pages it has.
/// `lookup` returns the band's asset with that hash, if any.
pub(crate) fn asset_problems(
    page: &Page,
    lookup: &dyn Fn(&AssetHash) -> Option<AssetFacts>,
) -> Vec<FitProblem> {
    let mut out = Vec::new();
    for (i, block) in page.document.blocks.iter().enumerate() {
        let Block::Canvas { elements } = block else {
            continue;
        };
        for (k, el) in elements.iter().enumerate() {
            let path = format!("page.document.blocks[{i}].elements[{k}]");
            match &el.kind {
                ElementKind::TextBox { .. } => {}
                ElementKind::Image { asset } => match lookup(asset) {
                    None => out.push(unknown_asset(&path, asset)),
                    Some(a) if !a.mime.is_image() => out.push(problem(
                        &format!("{path}.kind.asset"),
                        "wrong_asset_type",
                        None,
                        None,
                        format!(
                            "the image element shows {asset}, which is {} and not an image",
                            a.mime.mime_type()
                        ),
                    )),
                    Some(_) => {}
                },
                ElementKind::PdfView(view) => match lookup(&view.asset) {
                    None => out.push(unknown_asset(&path, &view.asset)),
                    Some(a) if a.mime != AssetMime::Pdf => out.push(problem(
                        &format!("{path}.kind.asset"),
                        "wrong_asset_type",
                        None,
                        None,
                        format!(
                            "the PDF view shows {}, which is {} and not a PDF",
                            view.asset,
                            a.mime.mime_type()
                        ),
                    )),
                    Some(a) => {
                        let count = a.pdf_page_count.unwrap_or(0);
                        for (j, p) in view.pdf_pages.iter().enumerate() {
                            if p.get() > count {
                                out.push(problem(
                                    &format!("{path}.kind.pdf_pages[{j}]"),
                                    "pdf_page_out_of_range",
                                    None,
                                    None,
                                    format!(
                                        "the PDF view shows page {}, the PDF has {count} page(s)",
                                        p.get()
                                    ),
                                ));
                            }
                        }
                    }
                },
            }
        }
    }
    out
}

fn unknown_asset(path: &str, asset: &AssetHash) -> FitProblem {
    problem(
        &format!("{path}.kind.asset"),
        "unknown_asset",
        None,
        None,
        format!("the asset {asset} is not in this band's assets"),
    )
}

/// The fit gate as the library methods run it: [`fit_report`] plus the asset references
/// checked against `band`'s assets ([`asset_problems`]).
pub(crate) fn page_report(
    r: &Reader<'_>,
    band: BandId,
    page: &Page,
) -> cs_store::Result<FitReport> {
    let mut report = fit_report(page);
    let refs = page.document.asset_refs();
    if refs.is_empty() {
        return Ok(report);
    }
    let mut known: BTreeMap<AssetHash, Option<AssetFacts>> = BTreeMap::new();
    for h in refs {
        if !known.contains_key(h) {
            let facts = r.get_asset(band, h)?.map(|a| AssetFacts {
                mime: a.mime,
                pdf_page_count: a.pdf_page_count,
            });
            known.insert(h.clone(), facts);
        }
    }
    let lookup = |h: &AssetHash| known.get(h).copied().flatten();
    let extra = asset_problems(page, &lookup);
    if !extra.is_empty() {
        report.problems.extend(extra);
        report.fits = false;
    }
    Ok(report)
}

// =============================================================================================
// Library methods
// =============================================================================================

impl Library {
    /// The pages of `arrangement` in order, with their draft state.
    pub fn page_list(
        &self,
        band: BandId,
        arrangement: ArrangementId,
    ) -> Result<PageList, LibraryError> {
        self.store
            .read(|r| {
                let (_, a) = match load_arrangement(r, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(page_list(r, band, &a)?))
            })
            .map_err(read_error)?
    }

    /// Adds an empty lyrics page (default canvas and style) to `arrangement` at `position`
    /// (0-based; `None` = at the end). Same as [`Library::create_page_with_layout`] with
    /// [`Layout::Flow`].
    pub fn create_page(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        position: Option<usize>,
    ) -> Result<Edited<PageCreated>, LibraryError> {
        self.create_page_with_layout(band, arrangement, position, Layout::Flow)
    }

    /// Adds an empty page with `layout` (default 1500×1080 canvas and style) to `arrangement`
    /// at `position` (0-based; `None` = at the end), as one undoable step (`create_page`):
    /// [`Layout::Flow`] = one empty lyrics block, [`Layout::Canvas`] = one empty canvas block
    /// (M3.6a). An empty page always fits, so it enters the library at once; its content is
    /// edited through a draft like every page. The layout of a page never changes afterwards
    /// (no conversion between lyrics and canvas).
    pub fn create_page_with_layout(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        position: Option<usize>,
        layout: Layout,
    ) -> Result<Edited<PageCreated>, LibraryError> {
        self.store
            .write(move |w| {
                let (song, current) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                let count = current.page_ids.len();
                let at = position.unwrap_or(count);
                if at > count {
                    return Ok(Err(LibraryError::InvalidArgument(format!(
                        "position {at} is past the end of the page list ({count} pages)"
                    ))));
                }
                let page = empty_page(band, arrangement, layout);
                insert_page(w, band, EditAction::CreatePage, &song, current, at, page)
            })
            .map_err(edit_error)?
    }

    /// Copies the **library version** of `page` (a local draft is not copied) with a new ID
    /// right after it.
    pub fn duplicate_page(
        &self,
        band: BandId,
        page: PageId,
    ) -> Result<Edited<PageCreated>, LibraryError> {
        self.store
            .write(move |w| {
                let (song, a, source) = match load_page(w, band, page)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                let at = a
                    .page_ids
                    .iter()
                    .position(|p| *p == page)
                    .map_or(a.page_ids.len(), |i| i + 1);
                let mut copy = Page {
                    id: PageId::new_v7(),
                    ..source
                };
                copy.canonicalize();
                insert_page(w, band, EditAction::DuplicatePage, &song, a, at, copy)
            })
            .map_err(edit_error)?
    }

    /// Moves `page` to the trash (undo entry; restore with [`Library::undo`]). Refused with
    /// [`LibraryError::InUse`] while it has a local draft, [`LibraryError::StaleRecord`] if
    /// it changed since `expected_revision`. Personal content for the page is kept
    /// (unreferenced, ADR-0007) and is shown again when the page is restored.
    pub fn delete_page(
        &self,
        band: BandId,
        page: PageId,
        expected_revision: &str,
    ) -> Result<crate::edit::UndoEntry, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let (song, a, current) = match load_page(w, band, page)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "page")? {
                    return Ok(Err(e));
                }
                let drafts = drafts_in(w, band, &BTreeSet::new(), Some(page))?;
                if !drafts.is_empty() {
                    let number = a.page_number(page).map_or(0, NonZeroU32::get);
                    return Ok(Err(in_use(
                        &format!("page {number} of the arrangement \"{}\"", a.name),
                        Usage {
                            page_drafts: drafts.len(),
                            drafts,
                            pages: 1,
                            ..Usage::default()
                        },
                    )));
                }
                let mut updated = a.clone();
                updated.page_ids.retain(|p| *p != page);
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DeletePage,
                    &Subject::page(&song, &a, Some(page)),
                    RecordSet {
                        arrangements: vec![a],
                        pages: vec![current],
                        ..RecordSet::default()
                    },
                    RecordSet::arrangements(vec![updated]),
                )?;
                Ok(undo.ok_or_else(nothing_written))
            })
            .map_err(edit_error)?
    }

    /// Sets the page order of `arrangement` to `order` (every page of it exactly once) if the
    /// arrangement's revision is `expected_revision`. The same order → no undo entry.
    pub fn reorder_pages(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        expected_revision: &str,
        order: &[PageId],
    ) -> Result<Edited<PageList>, LibraryError> {
        let expected = expected_revision.to_owned();
        let order = order.to_vec();
        self.store
            .write(move |w| {
                let (song, current) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "arrangement")? {
                    return Ok(Err(e));
                }
                let new: BTreeSet<_> = order.iter().collect();
                let old: BTreeSet<_> = current.page_ids.iter().collect();
                if new.len() != order.len() || new != old {
                    return Ok(Err(LibraryError::InvalidArgument(
                        "the new order must list every page of the arrangement exactly once".into(),
                    )));
                }
                let updated = Arrangement {
                    page_ids: order,
                    ..current.clone()
                };
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::ReorderPages,
                    &Subject::page(&song, &updated, None),
                    RecordSet::arrangements(vec![current]),
                    RecordSet::arrangements(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: page_list(w, band, &updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// The library version of `page`, its local draft (if any) and a fit report for each. A
    /// page that only exists as a draft is found too.
    pub fn page_detail(&self, band: BandId, page: PageId) -> Result<PageDetail, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                page_detail(r, band, page)
            })
            .map_err(read_error)?
    }

    /// Autosave: stores `document` as the local draft of `page` and returns after it is
    /// durable (one small transaction; cheap enough for many saves a minute).
    ///
    /// `base_revision` is the library revision the editor content started from
    /// ([`PageDetail::revision`]); it is recorded when the draft is created and ignored while
    /// a draft exists (the draft keeps the revision it started from). Layout and style come
    /// from the existing draft or the library version. The content is **not** refused for
    /// being invalid or too large for the frame (see [`DraftSaved::fit`]); a document equal
    /// to the library version removes the draft instead of storing it.
    ///
    /// Never written to the outbox or the undo log.
    pub fn save_draft(
        &self,
        band: BandId,
        page: PageId,
        base_revision: Option<&str>,
        document: &PageDocument,
    ) -> Result<DraftSaved, LibraryError> {
        let base_revision = base_revision.map(str::to_owned);
        let document = document.canonical();
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let library = w.get_page(band, page)?;
                let existing = w.get_page_draft(band, page)?;
                let had_draft = existing.is_some();
                let (base, mut edited) = match (existing, &library) {
                    (Some(d), _) => (d.draft.base_revision, d.draft.page),
                    (None, Some(p)) => (base_revision, p.clone()),
                    (None, None) => {
                        return Ok(Err(LibraryError::NotFound(format!(
                            "page {page} is not in this band"
                        ))));
                    }
                };
                edited.document = document;
                let fit = page_report(w, band, &edited)?;
                let current = library.as_ref().map(revision).transpose()?;
                // Compared in canonical form: a library version stored with another span
                // split (e.g. imported from an older repository) is the same content.
                let unchanged = library.as_ref().is_some_and(|p| {
                    let mut canonical = p.clone();
                    canonical.canonicalize();
                    canonical == edited
                });
                let saved_at_ms = if unchanged {
                    if had_draft {
                        w.delete_page_draft(band, page)?;
                    }
                    None
                } else {
                    Some(w.save_page_draft(
                        band,
                        &PageDraft {
                            page: edited,
                            base_revision: base.clone(),
                            fit_status: if fit.fits {
                                FitStatus::Fits
                            } else {
                                FitStatus::DoesntFit
                            },
                        },
                    )?)
                };
                Ok(Ok(DraftSaved {
                    page_id: page.to_string(),
                    saved_at_ms,
                    stale: saved_at_ms.is_some() && base != current,
                    base_revision: base,
                    fit,
                }))
            })
            .map_err(edit_error)?
    }

    /// Removes the local draft of `page` ("discard changes"; the UI confirms – a discarded
    /// draft cannot be restored). Returns whether there was one.
    pub fn discard_draft(&self, band: BandId, page: PageId) -> Result<bool, LibraryError> {
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                if w.get_page_draft(band, page)?.is_none() {
                    return Ok(Ok(false));
                }
                w.delete_page_draft(band, page)?;
                Ok(Ok(true))
            })
            .map_err(edit_error)?
    }

    /// The fit gate (ADR-0013): if the draft of `page` passes [`fit_report`], it becomes the
    /// library version and the draft is removed, in one transaction (outbox row and undo
    /// entry; a draft without a library version is added at its intended position – after
    /// the page it followed, else before the page that followed it – or else at the end).
    ///
    /// `expected_revision` is the library revision the editor showed ([`PageDetail::revision`],
    /// `None` for a page that is not in the library); a different current revision is
    /// refused with [`LibraryError::StaleRecord`]. A draft that does not fit is refused with
    /// [`LibraryError::DoesNotFit`]. In both cases nothing changes and the draft stays.
    /// Without a draft there is nothing to finish: the current detail, no undo entry.
    pub fn finish_page(
        &self,
        band: BandId,
        page: PageId,
        expected_revision: Option<&str>,
    ) -> Result<Edited<PageDetail>, LibraryError> {
        let expected = expected_revision.map(str::to_owned);
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let library = w.get_page(band, page)?;
                let Some(stored) = w.get_page_draft(band, page)? else {
                    return Ok(
                        page_detail(w, band, page)?.map(|value| Edited { value, undo: None })
                    );
                };
                if library.as_ref().map(revision).transpose()? != expected {
                    return Ok(Err(LibraryError::StaleRecord(
                        "the library version of this page changed since it was loaded (for \
                         example by an import); load it again – the draft is kept"
                            .into(),
                    )));
                }
                // Drafts saved before the canonical span form existed are canonicalized here.
                let mut finished = stored.draft.page;
                finished.canonicalize();
                let report = page_report(w, band, &finished)?;
                if !report.fits {
                    return Ok(Err(does_not_fit(report)));
                }
                let undo = match library {
                    Some(current) => {
                        let (song, a) = owner_of(w, band, &current)?;
                        // The draft cannot move the page (identity stays with the library).
                        let finished = Page {
                            id: current.id,
                            band_id: current.band_id,
                            arrangement_id: current.arrangement_id,
                            ..finished
                        };
                        commit_edit(
                            w,
                            band,
                            EditAction::UpdatePage,
                            &Subject::page(&song, &a, Some(page)),
                            pages(vec![current]),
                            pages(vec![finished]),
                        )?
                    }
                    None => {
                        let Some(a) = w.get_arrangement(band, finished.arrangement_id)? else {
                            return Ok(Err(LibraryError::NotFound(
                                "the arrangement of this draft is no longer in the library; \
                                 the draft is kept"
                                    .into(),
                            )));
                        };
                        let song = w.get_song(band, a.song_id)?.ok_or_else(|| {
                            StoreError::NotFound(RecordRef::new(RecordType::Song, a.song_id))
                        })?;
                        let mut updated = a.clone();
                        let at = intended_index(&a, stored.position.as_ref());
                        updated.page_ids.insert(at, page);
                        commit_edit(
                            w,
                            band,
                            EditAction::CreatePage,
                            &Subject::page(&song, &updated, Some(page)),
                            RecordSet::arrangements(vec![a]),
                            RecordSet {
                                arrangements: vec![updated],
                                pages: vec![finished],
                                ..RecordSet::default()
                            },
                        )?
                    }
                };
                w.delete_page_draft(band, page)?;
                // The page exists now; a refusal here would commit, so it is an error.
                let value = page_detail(w, band, page)?
                    .map_err(|_| StoreError::NotFound(RecordRef::new(RecordType::Page, page)))?;
                Ok(Ok(Edited { value, undo }))
            })
            .map_err(edit_error)?
    }

    /// Every local draft of `band`, ordered by song title, arrangement and page number.
    pub fn page_drafts(&self, band: BandId) -> Result<Vec<DraftSummary>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let mut out = Vec::new();
                for d in r.list_page_drafts(band)? {
                    out.push(draft_summary(r, band, d)?);
                }
                out.sort_by(|a, b| {
                    let key = |d: &DraftSummary| {
                        (
                            d.song_title.as_deref().map(str::to_lowercase),
                            d.arrangement_id.clone(),
                            d.page_number.is_none(),
                            d.page_number,
                            d.page_id.clone(),
                        )
                    };
                    key(a).cmp(&key(b))
                });
                Ok(Ok(out))
            })
            .map_err(read_error)?
    }
}

// =============================================================================================
// Helpers (also used by `edit::Library::undo`)
// =============================================================================================

/// Refuses an undo that would change or remove a page with a local draft (`after` is the
/// state the undo starts from, `before` the one it restores).
pub(crate) fn check_no_draft_changes(
    r: &Reader<'_>,
    band: BandId,
    before: &RecordSet,
    after: &RecordSet,
) -> cs_store::Result<Checked<()>> {
    if after.pages.is_empty() {
        return Ok(Ok(()));
    }
    let drafts: BTreeSet<PageId> = r
        .list_page_drafts(band)?
        .iter()
        .map(|d| d.draft.page.id)
        .collect();
    for p in &after.pages {
        if drafts.contains(&p.id) && before.pages.iter().find(|b| b.id == p.id) != Some(p) {
            return Ok(Err(LibraryError::UndoNotPossible(format!(
                "page {} has an unsaved draft; finish or discard it first",
                p.id
            ))));
        }
    }
    Ok(Ok(()))
}

/// Restores a page from the trash (`before` of a [`EditAction::DeletePage`] entry: the
/// arrangement as it was and the page) into its arrangement as it is now.
pub(crate) fn restore_page(
    w: &Writer<'_>,
    band: BandId,
    before: &RecordSet,
) -> cs_store::Result<Checked<()>> {
    let (Some(old), Some(page)) = (before.arrangements.first(), before.pages.first()) else {
        return Ok(Err(LibraryError::UndoNotPossible(
            "this step was saved in a format this version cannot read".into(),
        )));
    };
    if w.get_page(band, page.id)?.is_some() {
        return Ok(Err(LibraryError::UndoNotPossible(
            "the page is already in the library".into(),
        )));
    }
    let Some(current) = w.get_arrangement(band, old.id)? else {
        return Ok(Err(LibraryError::UndoNotPossible(format!(
            "the arrangement \"{}\" of this page is not in the library; restore it first",
            old.name
        ))));
    };
    let at = old
        .page_ids
        .iter()
        .position(|p| *p == page.id)
        .unwrap_or(usize::MAX)
        .min(current.page_ids.len());
    let mut updated = current;
    updated.page_ids.insert(at, page.id);
    // From here on every failure is a `StoreError` (rolled back).
    w.upsert_arrangement(band, &updated)?;
    w.upsert_page(band, page)?;
    record_changes(
        w,
        band,
        &[
            (
                RecordRef::new(RecordType::Arrangement, updated.id),
                PendingChange::Upsert,
            ),
            (
                RecordRef::new(RecordType::Page, page.id),
                PendingChange::Upsert,
            ),
        ],
    )?;
    Ok(Ok(()))
}

/// Where a draft-only page enters `a` when it is finished (M3.3d): right after the page it
/// followed when it was created, if that page is still in `a`; else right before the page
/// that followed it; else at the start if it was meant to be the first page; else (no
/// position recorded, or both neighbours gone) at the end.
pub(crate) fn intended_index(a: &Arrangement, position: Option<&DraftPosition>) -> usize {
    let end = a.page_ids.len();
    let Some(pos) = position else {
        return end;
    };
    let index_of = |id: &Option<PageId>| id.and_then(|id| a.page_ids.iter().position(|p| *p == id));
    if let Some(i) = index_of(&pos.after) {
        i + 1
    } else if let Some(i) = index_of(&pos.before) {
        i
    } else if pos.after.is_none() {
        0
    } else {
        end
    }
}

fn pages(pages: Vec<Page>) -> RecordSet {
    RecordSet {
        pages,
        ..RecordSet::default()
    }
}

fn does_not_fit(report: FitReport) -> LibraryError {
    let mut codes: Vec<&str> = report.problems.iter().map(|p| p.code).collect();
    codes.dedup();
    LibraryError::DoesNotFit {
        message: format!(
            "the page does not fit the stage frame ({} problem(s): {}); fix it, keep it as a \
             draft or discard the changes",
            report.problems.len(),
            codes.join(", ")
        ),
        report: Box::new(report),
    }
}

/// A new empty page (default canvas and style; one empty lyrics or canvas block): always
/// fits.
fn empty_page(band: BandId, arrangement: ArrangementId, layout: Layout) -> Page {
    let block = match layout {
        Layout::Flow => Block::Lyrics { lines: Vec::new() },
        Layout::Canvas => Block::Canvas {
            elements: Vec::new(),
        },
    };
    Page {
        id: PageId::new_v7(),
        band_id: band,
        arrangement_id: arrangement,
        layout,
        design: CanvasSize::default(),
        style: PageStyle::default(),
        document: PageDocument::new(vec![block]),
    }
}

/// Inserts `page` into `current` at `at` (checked by the caller) as one journal step.
fn insert_page(
    w: &Writer<'_>,
    band: BandId,
    action: EditAction,
    song: &Song,
    current: Arrangement,
    at: usize,
    page: Page,
) -> cs_store::Result<Checked<Edited<PageCreated>>> {
    let mut updated = current.clone();
    updated.page_ids.insert(at, page.id);
    let page_id = page.id;
    let undo = commit_edit(
        w,
        band,
        action,
        &Subject::page(song, &updated, Some(page_id)),
        RecordSet::arrangements(vec![current]),
        RecordSet {
            arrangements: vec![updated.clone()],
            pages: vec![page],
            ..RecordSet::default()
        },
    )?;
    Ok(Ok(Edited {
        value: PageCreated {
            page_id: page_id.to_string(),
            list: page_list(w, band, &updated)?,
        },
        undo,
    }))
}

/// A library page with its arrangement and song.
fn load_page(
    r: &Reader<'_>,
    band: BandId,
    page: PageId,
) -> cs_store::Result<Checked<(Song, Arrangement, Page)>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    let Some(current) = r.get_page(band, page)? else {
        return Ok(Err(LibraryError::NotFound(format!(
            "page {page} is not in this band"
        ))));
    };
    let (song, a) = owner_of(r, band, &current)?;
    Ok(Ok((song, a, current)))
}

fn owner_of(r: &Reader<'_>, band: BandId, page: &Page) -> cs_store::Result<(Song, Arrangement)> {
    let a = r
        .get_arrangement(band, page.arrangement_id)?
        .ok_or_else(|| {
            StoreError::NotFound(RecordRef::new(RecordType::Arrangement, page.arrangement_id))
        })?;
    let song = r
        .get_song(band, a.song_id)?
        .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Song, a.song_id)))?;
    Ok((song, a))
}

fn number(index: usize) -> u32 {
    u32::try_from(index + 1).unwrap_or(u32::MAX)
}

fn preview(page: &Page) -> Option<String> {
    page.document
        .lines()
        .map(cs_domain::document::Line::text)
        .find(|t| !t.trim().is_empty())
        .map(|t| t.trim().chars().take(PREVIEW_CHARS).collect())
}

pub(crate) fn page_list(
    r: &Reader<'_>,
    band: BandId,
    a: &Arrangement,
) -> cs_store::Result<PageList> {
    let drafts: BTreeMap<PageId, StoredPageDraft> = r
        .list_page_drafts(band)?
        .into_iter()
        .filter(|d| d.draft.page.arrangement_id == a.id)
        .map(|d| (d.draft.page.id, d))
        .collect();
    let mut pages = Vec::with_capacity(a.page_ids.len());
    for (i, id) in a.page_ids.iter().enumerate() {
        let page = r
            .get_page(band, *id)?
            .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Page, id)))?;
        let draft = drafts.get(id);
        pages.push(PageSummary {
            id: id.to_string(),
            number: number(i),
            revision: revision(&page)?,
            layout: page.layout,
            preview: preview(&page),
            fits: page_report(r, band, &page)?.fits,
            has_draft: draft.is_some(),
            draft_fits: draft.map(|d| d.draft.fit_status == FitStatus::Fits),
        });
    }
    let unlisted_drafts = drafts
        .keys()
        .filter(|id| !a.page_ids.contains(id))
        .map(ToString::to_string)
        .collect();
    Ok(PageList {
        arrangement_id: a.id.to_string(),
        song_id: a.song_id.to_string(),
        arrangement_revision: revision(a)?,
        pages,
        unlisted_drafts,
    })
}

fn page_detail(
    r: &Reader<'_>,
    band: BandId,
    page: PageId,
) -> cs_store::Result<Checked<PageDetail>> {
    let library = r.get_page(band, page)?;
    let draft = r.get_page_draft(band, page)?;
    let arrangement_id = match (&library, &draft) {
        (Some(p), _) => p.arrangement_id,
        (None, Some(d)) => d.draft.page.arrangement_id,
        (None, None) => {
            return Ok(Err(LibraryError::NotFound(format!(
                "page {page} is not in this band"
            ))));
        }
    };
    let arrangement = r.get_arrangement(band, arrangement_id)?;
    let current = library.as_ref().map(revision).transpose()?;
    let draft = match draft {
        Some(d) => Some(DraftDetail {
            fit: page_report(r, band, &d.draft.page)?,
            stale: d.draft.base_revision != current,
            base_revision: d.draft.base_revision,
            saved_at_ms: d.updated_at_ms,
            page: d.draft.page,
        }),
        None => None,
    };
    Ok(Ok(PageDetail {
        page_id: page.to_string(),
        arrangement_id: arrangement_id.to_string(),
        song_id: arrangement.as_ref().map(|a| a.song_id.to_string()),
        number: library
            .as_ref()
            .and(arrangement.as_ref())
            .and_then(|a| a.page_number(page))
            .map(NonZeroU32::get),
        revision: current,
        library_fit: library
            .as_ref()
            .map(|p| page_report(r, band, p))
            .transpose()?,
        library,
        draft,
    }))
}

fn draft_summary(
    r: &Reader<'_>,
    band: BandId,
    d: StoredPageDraft,
) -> cs_store::Result<DraftSummary> {
    let page = &d.draft.page;
    let library = r.get_page(band, page.id)?;
    let arrangement = r.get_arrangement(band, page.arrangement_id)?;
    let song = match &arrangement {
        Some(a) => r.get_song(band, a.song_id)?,
        None => None,
    };
    let current = library.as_ref().map(revision).transpose()?;
    Ok(DraftSummary {
        page_id: page.id.to_string(),
        arrangement_id: page.arrangement_id.to_string(),
        arrangement_name: arrangement.as_ref().map(|a| a.name.clone()),
        song_id: song.as_ref().map(|s| s.id.to_string()),
        song_title: song.map(|s| s.title),
        page_number: library
            .as_ref()
            .and(arrangement.as_ref())
            .and_then(|a| a.page_number(page.id))
            .map(NonZeroU32::get),
        in_library: library.is_some(),
        stale: d.draft.base_revision != current,
        fits: d.draft.fit_status == FitStatus::Fits,
        saved_at_ms: d.updated_at_ms,
    })
}
