//! PDFs in the desktop library (M3.5a; ADR-0007 personal content and PDF mapping, ADR-0013 PDF
//! display): adding a PDF to the band's assets, library pages that show PDF pages, replacing a
//! PDF in existing pages (new version of a sheet) with a preview, and the asset overview with
//! unreferenced assets. The UI follows separately.
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::add_pdf_file`] / [`Library::add_pdf_bytes`] | checks a PDF and adds it to the band's assets (file + record) |
//! | [`Library::add_pdf_pages`] | one library page per PDF page (a range or all) at a position of an arrangement |
//! | [`Library::preview_pdf_replacement`] | which band pages and personal content show which PDF pages before and after a replacement |
//! | [`Library::replace_pdf`] | applies a previewed replacement to the band pages |
//! | [`Library::asset_list`] | every asset of the band with its uses and file state |
//! | [`Library::unreferenced_assets`] | assets nothing uses, and asset files without a record |
//!
//! # Rules
//!
//! - **Checks before anything is stored** ([`crate::pdf::inspect`]): PDF signature, not empty,
//!   at most 50 MiB (the band repository and stage import limit), end marker, not encrypted,
//!   readable page tree; the page count stored in the asset record comes from that check.
//!   Refusals are [`LibraryError::PdfRejected`] with the reason as the error code.
//! - **Content-addressed, deduplicated:** the asset is named by the SHA-256 of its bytes; a PDF
//!   that is already in the band is not added again (`alreadyPresent`, the first file name is
//!   kept), only its file is repaired if it is missing or damaged.
//! - **Crash-safe order:** the file is written first (temp file, fsync, rename – the asset
//!   store, [`crate::assets`]), then the record with its outbox row and undo entry in one
//!   transaction. A crash in between leaves at most a file without a record (harmless, reused
//!   by the next add, listed by [`Library::unreferenced_assets`]); a record never names a
//!   missing or partial file. Adding a PDF holds the import lock (only one import or PDF add
//!   at a time; [`LibraryError::Busy`] otherwise), because both clean up temp files in the
//!   same folder.
//! - **Asset files are never deleted** by any of these operations, by undo, or because
//!   nothing uses them any more; [`Library::unreferenced_assets`] only reports them.
//! - **PDF pages are compliant by construction:** a canvas page (default 1500×1080 design,
//!   default style) with one PDF view element covering the whole frame, `fit: page` (the
//!   whole sheet visible, centred – what the stage renderer and the fixtures use; `width` on
//!   request), zoom 100 %, no rotation, one PDF page per stage page. Each page is checked with
//!   the fit gate and the stage compliance check before it is written.
//! - **Replacing a PDF is an explicit mapping change** (ADR-0007): old PDF page → new PDF
//!   page, by default the same number while the new PDF has it. A view whose pages all have a
//!   counterpart switches to the new PDF; a view with a page that has none **stays on the old
//!   PDF** (nothing is dropped; the preview marks it `after: null`). The preview has a
//!   `revision`; [`Library::replace_pdf`] refuses another one (`stale_record`). Pages with a
//!   local draft block the replacement (`in_use`, finish or discard the drafts first).
//! - **Personal content is not changed in M3.5a:** the preview lists members' personal
//!   content that shows the old PDF (with the mapping it would get), so the UI can tell; the
//!   members' own mapping UI is M3.5b.
//! - Every call is scoped to one band; assets of another band are "not found".

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::num::NonZeroU32;
use std::path::Path;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_domain::document::{Block, CanvasElement, ElementKind, PageDocument};
use cs_domain::id::{ArrangementId, BandId, PageId};
use cs_domain::library::BandLibrary;
use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};
use cs_domain::personal::{
    PdfView, PersonalBody, PersonalContent, PersonalScope, Rotation, validate_pdf_view,
};
use cs_store::Reader;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::assets;
use crate::edit::{
    Checked, DraftRef, EditAction, Edited, FieldError, RecordSet, Subject, Usage, check_revision,
    commit_edit, edit_error, load_arrangement, read_error,
};
use crate::library::{Library, LibraryError};
use crate::pages::{FitReport, PageList, fit_report, page_list};
use crate::pdf::{self, MAX_PDF_BYTES, PdfProblem};

/// How a PDF page is fitted into its frame (`page` / `width`), re-exported for callers.
pub use cs_domain::personal::PdfFit;

/// Most pages one [`Library::add_pdf_pages`] call creates (choose a range for longer PDFs).
pub const MAX_PDF_PAGES_PER_STEP: u32 = 500;

/// Longest stored original file name (characters).
pub const MAX_FILE_NAME_CHARS: usize = 255;

// =============================================================================================
// Public types
// =============================================================================================

/// Asset metadata for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetSummary {
    /// SHA-256 (64 hex); pass to [`Library::add_pdf_pages`] and the replacement.
    pub hash: String,
    /// `application/pdf`, `image/png`, …
    pub mime: AssetMime,
    pub size_bytes: u64,
    /// File name as added (display only).
    pub original_name: String,
    /// PDFs only.
    pub pdf_page_count: Option<u32>,
    /// Images only (M3.6a): the pixel size from the image file's header, so the UI can place
    /// the image at its aspect ratio. `None` for other assets, and for an image whose file is
    /// missing or unreadable (or in results that do not read files, see
    /// [`AssetSummary::with_image_size`]).
    pub pixel_width: Option<u32>,
    pub pixel_height: Option<u32>,
}

impl From<&Asset> for AssetSummary {
    fn from(a: &Asset) -> Self {
        Self {
            hash: a.hash.to_string(),
            mime: a.mime,
            size_bytes: a.size_bytes,
            original_name: a.original_name.clone(),
            pdf_page_count: a.pdf_page_count,
            pixel_width: None,
            pixel_height: None,
        }
    }
}

impl AssetSummary {
    /// For an image: fills in the pixel size from the header of its file in the band's asset
    /// folder `dir` ([`crate::images::stored_image_size`]); unchanged for other assets.
    #[must_use]
    pub fn with_image_size(mut self, dir: &Path) -> Self {
        if self.mime.is_image()
            && let Ok(hash) = self.hash.parse::<AssetHash>()
            && let Some(info) = crate::images::stored_image_size(dir, &hash, self.size_bytes)
        {
            self.pixel_width = Some(info.width);
            self.pixel_height = Some(info.height);
        }
        self
    }
}

/// Result of [`Library::add_pdf_file`] / [`Library::add_pdf_bytes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfAdded {
    pub asset: AssetSummary,
    /// The band already had this PDF (same bytes): nothing was added (`undo: null`); the
    /// record keeps its first file name.
    pub already_present: bool,
    /// The stored file was missing or damaged and was written again.
    pub file_repaired: bool,
}

/// Input of [`Library::add_pdf_pages`] (JSON, camelCase; unknown fields refused).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PdfPagesInput {
    /// The PDF asset (hash).
    pub asset: String,
    /// First PDF page (1-based, default 1).
    #[serde(default)]
    pub first_page: Option<u32>,
    /// Last PDF page (inclusive, default the last page of the PDF).
    #[serde(default)]
    pub last_page: Option<u32>,
    /// `page` (default: the whole sheet visible) or `width`.
    #[serde(default)]
    pub fit: Option<PdfFit>,
}

/// Result of [`Library::add_pdf_pages`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPagesAdded {
    /// The new pages in order (PDF page `firstPage` first).
    pub page_ids: Vec<String>,
    pub list: PageList,
}

/// A PDF replacement (JSON, camelCase; unknown fields refused), for
/// [`Library::preview_pdf_replacement`] and [`Library::replace_pdf`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PdfReplacement {
    /// The PDF the pages show now.
    pub old_asset: String,
    /// The PDF they should show (already added with [`Library::add_pdf_file`]).
    pub new_asset: String,
    /// Only the pages of this arrangement (`None` = every page of the band).
    #[serde(default)]
    pub arrangement_id: Option<String>,
    /// Exceptions to "same page number": old PDF page → new PDF page (`null` = no
    /// counterpart: views showing it stay on the old PDF). Every old page at most once.
    #[serde(default)]
    pub mapping: Vec<PdfPageMap>,
}

/// One entry of [`PdfReplacement::mapping`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PdfPageMap {
    pub old_page: u32,
    #[serde(default)]
    pub new_page: Option<u32>,
}

/// What a replacement does (or did), page by page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacementPreview {
    /// Pass to [`Library::replace_pdf`]; changes when anything in this preview changes.
    pub revision: String,
    pub old_asset: AssetSummary,
    pub new_asset: AssetSummary,
    pub arrangement_id: Option<String>,
    /// Band pages showing the old PDF, by song title, arrangement and page number.
    pub pages: Vec<PageReplacement>,
    /// Members' personal content showing the old PDF: **not changed** by
    /// [`Library::replace_pdf`] (M3.5b); `after` is what the same mapping would give.
    pub personal_contents: Vec<PersonalReplacement>,
    /// Local drafts of pages that would change: they block [`Library::replace_pdf`].
    pub blocking_drafts: Vec<DraftRef>,
    /// Pages that switch (at least one view).
    pub changed_pages: usize,
    /// Band page views that stay on the old PDF (a page without counterpart).
    pub kept_views: usize,
}

/// A band page in a [`ReplacementPreview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageReplacement {
    pub page_id: String,
    pub song_id: String,
    pub song_title: String,
    pub arrangement_id: String,
    pub arrangement_name: String,
    /// 1-based.
    pub page_number: u32,
    pub views: Vec<ViewReplacement>,
    /// At least one view switches.
    pub changes: bool,
    pub has_draft: bool,
}

/// One PDF view showing the old PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewReplacement {
    /// Block and element index (0-based); `None` for a personal `pdf_view` body.
    pub block: Option<usize>,
    pub element: Option<usize>,
    /// PDF pages shown now (old PDF).
    pub before: Vec<u32>,
    /// PDF pages of the new PDF afterwards; `None` = stays on the old PDF.
    pub after: Option<Vec<u32>>,
}

/// Personal content in a [`ReplacementPreview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalReplacement {
    pub id: String,
    pub member_id: String,
    pub member_name: Option<String>,
    pub arrangement_id: String,
    pub arrangement_name: Option<String>,
    pub song_title: Option<String>,
    /// `page` or `song`.
    pub scope: &'static str,
    pub page_id: Option<String>,
    /// `None` for song-wide content and for content of a page no longer in the arrangement
    /// (unreferenced, ADR-0007).
    pub page_number: Option<u32>,
    pub views: Vec<ViewReplacement>,
}

/// One asset with its uses, in [`Library::asset_list`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetUse {
    #[serde(flatten)]
    pub asset: AssetSummary,
    /// Library pages using it.
    pub pages: usize,
    /// Personal content (any member) using it.
    pub personal_contents: usize,
    /// Local page drafts and personal content drafts using it.
    pub drafts: usize,
    /// Undo or trash entries naming it (an undo or restore may need it again).
    pub history_entries: usize,
    /// Used by a page, personal content or draft.
    pub referenced: bool,
    /// `present`, `missing` or `wrong_size` (size check only; the hash is verified on use).
    pub file: &'static str,
}

/// Result of [`Library::unreferenced_assets`]. Nothing is ever deleted automatically.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreferencedAssets {
    /// Assets no page, personal content or draft uses (`historyEntries` may still name them).
    pub assets: Vec<AssetUse>,
    /// Files in the band's asset folder without an asset record (hashes), e.g. after an undo
    /// of `add_pdf` or a crash between file and record.
    pub orphan_files: Vec<String>,
}

// =============================================================================================
// Library methods
// =============================================================================================

impl Library {
    /// Adds the PDF at `path` (chosen on the Rust side, e.g. by a file dialog) to `band`'s
    /// assets; see [`Library::add_pdf_bytes`]. The file name becomes the display name.
    pub fn add_pdf_file(
        &self,
        band: BandId,
        path: &Path,
    ) -> Result<Edited<PdfAdded>, LibraryError> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let cannot_read =
            |e: io::Error| LibraryError::Failed(format!("cannot read {}: {e}", path.display()));
        let file = fs::File::open(path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                LibraryError::NotFound(format!("the file {} does not exist", path.display()))
            } else {
                cannot_read(e)
            }
        })?;
        let meta = file.metadata().map_err(cannot_read)?;
        if !meta.is_file() {
            return Err(LibraryError::InvalidArgument(format!(
                "{} is not a file",
                path.display()
            )));
        }
        if meta.len() > MAX_PDF_BYTES {
            return Err(LibraryError::PdfRejected(PdfProblem::TooLarge {
                size: meta.len(),
                limit: MAX_PDF_BYTES,
            }));
        }
        let mut bytes = Vec::new();
        file.take(MAX_PDF_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(cannot_read)?;
        self.add_pdf_bytes(band, &bytes, &name)
    }

    /// Checks `bytes` as a PDF ([`crate::pdf::inspect`]) and adds it to `band`'s assets: the
    /// file to the band's asset store (atomic), then the asset record with an outbox row and
    /// an undo entry (`add_pdf`) in one transaction. A PDF the band already has is not added
    /// again (`alreadyPresent`). `file_name`: display name (a path is cut to its last part;
    /// blank → `invalid_argument`).
    pub fn add_pdf_bytes(
        &self,
        band: BandId,
        bytes: &[u8],
        file_name: &str,
    ) -> Result<Edited<PdfAdded>, LibraryError> {
        let name = original_name(file_name)?;
        let info = pdf::inspect(bytes).map_err(LibraryError::PdfRejected)?;
        let hash: AssetHash = cs_repo_format::sha256_hex(bytes)
            .parse()
            .map_err(|_| LibraryError::Failed("cannot hash the PDF".into()))?;
        let asset = Asset {
            hash,
            band_id: band,
            mime: AssetMime::Pdf,
            size_bytes: bytes.len() as u64,
            original_name: name,
            pdf_page_count: Some(info.page_count),
        };
        let added = self.add_asset(band, asset, bytes, EditAction::AddPdf)?;
        Ok(Edited {
            value: PdfAdded {
                asset: (&added.asset).into(),
                already_present: added.undo.is_none(),
                file_repaired: added.file_repaired,
            },
            undo: added.undo,
        })
    }

    /// Stores checked asset bytes for `band` (shared by PDFs and images): the file first
    /// (atomic; repaired if missing or damaged), then – unless the band already has the asset
    /// – the record with its outbox row and an undo entry (`action`) in one transaction.
    /// Holds the import lock ([`LibraryError::Busy`] while an import or another add runs).
    pub(crate) fn add_asset(
        &self,
        band: BandId,
        asset: Asset,
        bytes: &[u8],
        action: EditAction,
    ) -> Result<AddedAsset, LibraryError> {
        let _guard = match self.import_lock.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => return Err(LibraryError::Busy),
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        };
        // The band must exist before anything is written to its folder.
        let known = self
            .store
            .read(|r| {
                Ok(match r.get_band(band)? {
                    None => Err(LibraryError::UnknownBand(band)),
                    Some(_) => Ok(r.get_asset(band, &asset.hash)?),
                })
            })
            .map_err(read_error)??;
        let dir = assets::band_dir(self.data_dir(), band);
        let file_repaired = store_file(&dir, &asset.hash, bytes)?;
        if let Some(existing) = known {
            return Ok(AddedAsset {
                asset: existing,
                undo: None,
                file_repaired,
            });
        }
        let (stored, undo) = self
            .store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                if let Some(existing) = w.get_asset(band, &asset.hash)? {
                    return Ok(Ok((existing, None)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    action,
                    &Subject::asset(&asset),
                    RecordSet::default(),
                    RecordSet {
                        assets: vec![asset.clone()],
                        ..RecordSet::default()
                    },
                )?;
                Ok(Ok((asset, undo)))
            })
            .map_err(edit_error)??;
        Ok(AddedAsset {
            asset: stored,
            undo,
            file_repaired,
        })
    }

    /// Adds one library page per PDF page of `input` (a range, default all) to
    /// `arrangement` at `position` (0-based among its pages, `None` = end), in PDF page order,
    /// as one undoable step (`add_pdf_pages`). `expected_revision` =
    /// [`PageList::arrangement_revision`]. See the module documentation for the page layout.
    pub fn add_pdf_pages(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        expected_revision: &str,
        input: &PdfPagesInput,
        position: Option<usize>,
    ) -> Result<Edited<PdfPagesAdded>, LibraryError> {
        let hash = parse_asset(&input.asset)?;
        let input = input.clone();
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let (song, current) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "arrangement")? {
                    return Ok(Err(e));
                }
                let count = current.page_ids.len();
                let at = position.unwrap_or(count);
                if at > count {
                    return Ok(Err(LibraryError::InvalidArgument(format!(
                        "position {at} is past the end of the page list ({count} pages)"
                    ))));
                }
                let asset = match load_pdf(w, band, &hash)? {
                    Ok(a) => a,
                    Err(e) => return Ok(Err(e)),
                };
                let (first, last) = match page_range(&input, &asset) {
                    Ok(r) => r,
                    Err(e) => return Ok(Err(e)),
                };
                let fit = input.fit.unwrap_or(PdfFit::Page);
                let mut pages = Vec::new();
                for n in first.get()..=last.get() {
                    let Some(n) = NonZeroU32::new(n) else {
                        continue;
                    };
                    let page = pdf_page(band, arrangement, &asset, n, fit);
                    if let Err(e) = compliant(&page, &asset) {
                        return Ok(Err(e));
                    }
                    pages.push(page);
                }
                let mut updated: Arrangement = current.clone();
                for (k, p) in pages.iter().enumerate() {
                    updated.page_ids.insert(at + k, p.id);
                }
                let page_ids: Vec<String> = pages.iter().map(|p| p.id.to_string()).collect();
                let first_id = pages.first().map(|p| p.id);
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::AddPdfPages,
                    &Subject::page(&song, &updated, first_id).with_asset(&asset),
                    RecordSet::arrangements(vec![current]),
                    RecordSet {
                        arrangements: vec![updated.clone()],
                        pages,
                        ..RecordSet::default()
                    },
                )?;
                Ok(Ok(Edited {
                    value: PdfPagesAdded {
                        page_ids,
                        list: page_list(w, band, &updated)?,
                    },
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// What replacing `request.oldAsset` by `request.newAsset` would do (see the module
    /// documentation). Writes nothing.
    pub fn preview_pdf_replacement(
        &self,
        band: BandId,
        request: &PdfReplacement,
    ) -> Result<ReplacementPreview, LibraryError> {
        let req = parse_replacement(request)?;
        self.store
            .read(|r| Ok(replacement(r, band, &req)?.map(|plan| plan.preview)))
            .map_err(read_error)?
    }

    /// Applies a replacement previewed with revision `expected_revision` to the band pages
    /// (one undoable step `replace_pdf`); returns the preview of what was done. Refused:
    /// `stale_record` if anything in the preview changed, `in_use` (with the drafts) while a
    /// page that would change has a local draft. No page changes → `undo: null`.
    pub fn replace_pdf(
        &self,
        band: BandId,
        request: &PdfReplacement,
        expected_revision: &str,
    ) -> Result<Edited<ReplacementPreview>, LibraryError> {
        let req = parse_replacement(request)?;
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let plan = match replacement(w, band, &req)? {
                    Ok(p) => p,
                    Err(e) => return Ok(Err(e)),
                };
                if plan.preview.revision != expected {
                    return Ok(Err(LibraryError::StaleRecord(
                        "the pages using the PDF changed since the preview; preview the \
                         replacement again"
                            .into(),
                    )));
                }
                if !plan.preview.blocking_drafts.is_empty() {
                    let drafts = plan.preview.blocking_drafts.clone();
                    return Ok(Err(LibraryError::InUse {
                        message: format!(
                            "the PDF cannot be replaced: {} page(s) that would change have \
                             unsaved drafts (finish or discard them first)",
                            drafts.len()
                        ),
                        usage: Box::new(Usage {
                            page_drafts: drafts.len(),
                            drafts,
                            ..Usage::default()
                        }),
                    }));
                }
                let (before, after): (Vec<Page>, Vec<Page>) = plan.changes.into_iter().unzip();
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::ReplacePdf,
                    &Subject::asset(&plan.old),
                    RecordSet {
                        pages: before,
                        ..RecordSet::default()
                    },
                    RecordSet {
                        pages: after,
                        ..RecordSet::default()
                    },
                )?;
                Ok(Ok(Edited {
                    value: plan.preview,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Every asset of `band` with its uses and file state, by file name.
    pub fn asset_list(&self, band: BandId) -> Result<Vec<AssetUse>, LibraryError> {
        let dir = assets::band_dir(self.data_dir(), band);
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                Ok(Ok(asset_uses(r, band, &dir, None)?))
            })
            .map_err(read_error)?
    }

    /// Assets nothing uses and asset files without a record. Reports only: nothing is ever
    /// deleted automatically (removing files for good is a later, explicit action).
    pub fn unreferenced_assets(&self, band: BandId) -> Result<UnreferencedAssets, LibraryError> {
        let dir = assets::band_dir(self.data_dir(), band);
        let uses = self.asset_list(band)?;
        let known: BTreeSet<&str> = uses.iter().map(|u| u.asset.hash.as_str()).collect();
        let mut orphan_files = Vec::new();
        match fs::read_dir(&dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else { continue };
                    if name.parse::<AssetHash>().is_ok()
                        && !known.contains(name)
                        && entry.file_type().is_ok_and(|t| t.is_file())
                    {
                        orphan_files.push(name.to_owned());
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(LibraryError::Failed(format!(
                    "cannot list the asset folder {}: {e}",
                    dir.display()
                )));
            }
        }
        orphan_files.sort();
        Ok(UnreferencedAssets {
            assets: uses.into_iter().filter(|u| !u.referenced).collect(),
            orphan_files,
        })
    }
}

// =============================================================================================
// Helpers
// =============================================================================================

/// Result of [`Library::add_asset`].
pub(crate) struct AddedAsset {
    /// The stored record (the existing one if the band already had the asset).
    pub(crate) asset: Asset,
    /// `None` = the band already had the asset; nothing was recorded.
    pub(crate) undo: Option<crate::edit::UndoEntry>,
    /// A missing or damaged file of an existing record was written again.
    pub(crate) file_repaired: bool,
}

/// Parses an asset hash from the UI.
pub fn parse_asset_hash(s: &str) -> Result<AssetHash, LibraryError> {
    parse_asset(s)
}

pub(crate) fn parse_asset(s: &str) -> Result<AssetHash, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not an asset hash".into()))
}

/// Display name from a file name or path: last path part, control characters removed,
/// trimmed, at most [`MAX_FILE_NAME_CHARS`] characters.
pub(crate) fn original_name(file_name: &str) -> Result<String, LibraryError> {
    let last = file_name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last.chars().filter(|c| !c.is_control()).collect();
    let name: String = cleaned.trim().chars().take(MAX_FILE_NAME_CHARS).collect();
    let name = name.trim_end().to_owned();
    if name.is_empty() {
        return Err(LibraryError::InvalidArgument(
            "the file name is empty".into(),
        ));
    }
    Ok(name)
}

/// Makes sure `dir` holds an intact copy of `bytes` under `hash` (atomic write if not).
/// Returns whether a damaged or missing-but-recorded file was replaced (`true` only if a file
/// existed before).
pub(crate) fn store_file(dir: &Path, hash: &AssetHash, bytes: &[u8]) -> Result<bool, LibraryError> {
    let failed = |e: &dyn std::fmt::Display| {
        LibraryError::Failed(format!("cannot store the file in {}: {e}", dir.display()))
    };
    fs::create_dir_all(dir).map_err(|e| failed(&e))?;
    assets::remove_stale_temps(dir);
    let target = assets::path_for(dir, hash);
    let existed = match fs::symlink_metadata(&target) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(failed(&e)),
    };
    if existed && assets::is_intact(dir, hash, bytes.len() as u64).map_err(|e| failed(&e))? {
        return Ok(false);
    }
    let staged = assets::stage_bytes(dir, hash, bytes).map_err(|e| failed(&e))?;
    staged.commit().map_err(|e| failed(&e))?;
    Ok(existed)
}

/// A PDF asset of `band`.
pub(crate) fn load_pdf(
    r: &Reader<'_>,
    band: BandId,
    hash: &AssetHash,
) -> cs_store::Result<Checked<Asset>> {
    Ok(match r.get_asset(band, hash)? {
        None => Err(LibraryError::NotFound(format!(
            "the PDF {hash} is not in this band"
        ))),
        Some(a) if a.mime != AssetMime::Pdf || a.pdf_page_count.is_none_or(|n| n == 0) => Err(
            LibraryError::InvalidArgument(format!("the asset {hash} is not a PDF")),
        ),
        Some(a) => Ok(a),
    })
}

fn field(field: &str, code: &'static str, problem: String) -> FieldError {
    FieldError {
        field: field.into(),
        code,
        problem,
    }
}

/// The validated page range of `input` for `asset`.
fn page_range(
    input: &PdfPagesInput,
    asset: &Asset,
) -> Result<(NonZeroU32, NonZeroU32), LibraryError> {
    let count = asset.pdf_page_count.unwrap_or(0);
    let first = input.first_page.unwrap_or(1);
    let last = input.last_page.unwrap_or(count);
    let mut errors = Vec::new();
    if first == 0 || first > count {
        errors.push(field(
            "firstPage",
            "out_of_range",
            format!("the PDF has pages 1 to {count}"),
        ));
    }
    if last == 0 || last > count {
        errors.push(field(
            "lastPage",
            "out_of_range",
            format!("the PDF has pages 1 to {count}"),
        ));
    } else if last < first {
        errors.push(field(
            "lastPage",
            "out_of_range",
            "the last page is before the first page".into(),
        ));
    } else if last - first + 1 > MAX_PDF_PAGES_PER_STEP {
        errors.push(field(
            "lastPage",
            "out_of_range",
            format!("at most {MAX_PDF_PAGES_PER_STEP} pages at once; choose a smaller range"),
        ));
    }
    match (
        NonZeroU32::new(first),
        NonZeroU32::new(last),
        errors.is_empty(),
    ) {
        (Some(f), Some(l), true) => Ok((f, l)),
        _ => Err(LibraryError::Invalid(errors)),
    }
}

/// A new library page showing PDF page `n` of `asset` over the whole stage frame.
pub(crate) fn pdf_page(
    band: BandId,
    arrangement: ArrangementId,
    asset: &Asset,
    n: NonZeroU32,
    fit: PdfFit,
) -> Page {
    let design = CanvasSize::default();
    Page {
        id: PageId::new_v7(),
        band_id: band,
        arrangement_id: arrangement,
        layout: Layout::Canvas,
        design,
        style: PageStyle::default(),
        document: PageDocument::new(vec![Block::Canvas {
            elements: vec![CanvasElement {
                x: 0,
                y: 0,
                w: design.width,
                h: design.height,
                z: 0,
                kind: ElementKind::PdfView(PdfView {
                    asset: asset.hash.clone(),
                    pdf_pages: vec![n],
                    rotation: Rotation::R0,
                    fit,
                    zoom_percent: 100,
                }),
            }],
        }]),
    }
}

/// Defence in depth for generated pages: the fit gate, the stage compliance check and the
/// PDF view against its asset.
fn compliant(page: &Page, asset: &Asset) -> Result<(), LibraryError> {
    let mut report = fit_report(page);
    let stage = cs_snapshot::page_problems(page);
    let views_ok = page.document.blocks.iter().all(|b| match b {
        Block::Canvas { elements } => elements.iter().all(|el| match &el.kind {
            ElementKind::PdfView(v) => validate_pdf_view(v, asset).is_ok(),
            _ => true,
        }),
        Block::Lyrics { .. } => true,
    });
    if report.fits && stage.is_empty() && views_ok {
        return Ok(());
    }
    report.fits = false;
    Err(LibraryError::DoesNotFit {
        message: "the PDF page does not fit the stage frame (internal error)".into(),
        report: Box::new(FitReport { ..report }),
    })
}

/// A replacement request with parsed IDs.
struct ParsedReplacement {
    old: AssetHash,
    new: AssetHash,
    arrangement: Option<ArrangementId>,
    mapping: Vec<PdfPageMap>,
}

fn parse_replacement(request: &PdfReplacement) -> Result<ParsedReplacement, LibraryError> {
    let old = parse_asset(&request.old_asset)?;
    let new = parse_asset(&request.new_asset)?;
    if old == new {
        return Err(LibraryError::InvalidArgument(
            "the new PDF is the same as the old one".into(),
        ));
    }
    let arrangement = request
        .arrangement_id
        .as_deref()
        .map(crate::library::parse_arrangement_id)
        .transpose()?;
    Ok(ParsedReplacement {
        old,
        new,
        arrangement,
        mapping: request.mapping.clone(),
    })
}

/// A computed replacement: the preview and the page changes (before, after).
struct Plan {
    preview: ReplacementPreview,
    old: Asset,
    changes: Vec<(Page, Page)>,
}

/// Validates the mapping against both PDFs: old page → new page (`None` = no counterpart).
pub(crate) fn mapping(
    entries: &[PdfPageMap],
    old_count: u32,
    new_count: u32,
) -> Result<BTreeMap<u32, Option<u32>>, LibraryError> {
    let mut map = BTreeMap::new();
    let mut errors = Vec::new();
    for (i, m) in entries.iter().enumerate() {
        if m.old_page == 0 || m.old_page > old_count {
            errors.push(field(
                &format!("mapping[{i}].oldPage"),
                "out_of_range",
                format!("the old PDF has pages 1 to {old_count}"),
            ));
        } else if map.insert(m.old_page, m.new_page).is_some() {
            errors.push(field(
                &format!("mapping[{i}].oldPage"),
                "duplicate",
                format!("page {} is mapped twice", m.old_page),
            ));
        }
        if let Some(n) = m.new_page
            && (n == 0 || n > new_count)
        {
            errors.push(field(
                &format!("mapping[{i}].newPage"),
                "out_of_range",
                format!("the new PDF has pages 1 to {new_count}"),
            ));
        }
    }
    if errors.is_empty() {
        Ok(map)
    } else {
        Err(LibraryError::Invalid(errors))
    }
}

/// The views of `doc` showing `old`, and the document with the views that have a counterpart
/// switched to `new` (`None` if no view switches).
pub(crate) fn remap_document(
    doc: &PageDocument,
    old: &AssetHash,
    new: &AssetHash,
    map: &dyn Fn(u32) -> Option<u32>,
) -> (Vec<ViewReplacement>, Option<PageDocument>) {
    let mut changed = doc.clone();
    let mut any = false;
    let mut views = Vec::new();
    for (bi, block) in changed.blocks.iter_mut().enumerate() {
        let Block::Canvas { elements } = block else {
            continue;
        };
        for (ei, el) in elements.iter_mut().enumerate() {
            let ElementKind::PdfView(view) = &mut el.kind else {
                continue;
            };
            if view.asset != *old {
                continue;
            }
            let (view_change, switched) = remap_view(view, new, map);
            any |= switched;
            views.push(ViewReplacement {
                block: Some(bi),
                element: Some(ei),
                ..view_change
            });
        }
    }
    (views, any.then_some(changed))
}

/// Switches `view` to `new` if every page has a counterpart.
pub(crate) fn remap_view(
    view: &mut PdfView,
    new: &AssetHash,
    map: &dyn Fn(u32) -> Option<u32>,
) -> (ViewReplacement, bool) {
    let before: Vec<u32> = view.pdf_pages.iter().map(|p| p.get()).collect();
    let after: Option<Vec<u32>> = before.iter().map(|&n| map(n)).collect();
    let mut switched = false;
    if let Some(pages) = &after {
        let pages: Vec<NonZeroU32> = pages.iter().filter_map(|&n| NonZeroU32::new(n)).collect();
        if pages.len() == before.len() {
            view.asset = new.clone();
            view.pdf_pages = pages;
            switched = true;
        }
    }
    (
        ViewReplacement {
            block: None,
            element: None,
            before,
            after: if switched { after } else { None },
        },
        switched,
    )
}

/// Computes the replacement on the current state.
fn replacement(
    r: &Reader<'_>,
    band: BandId,
    req: &ParsedReplacement,
) -> cs_store::Result<Checked<Plan>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    let old = match load_pdf(r, band, &req.old)? {
        Ok(a) => a,
        Err(e) => return Ok(Err(e)),
    };
    let new = match load_pdf(r, band, &req.new)? {
        Ok(a) => a,
        Err(e) => return Ok(Err(e)),
    };
    if let Some(a) = req.arrangement
        && r.get_arrangement(band, a)?.is_none()
    {
        return Ok(Err(LibraryError::NotFound(format!(
            "arrangement {a} is not in this band"
        ))));
    }
    let new_count = new.pdf_page_count.unwrap_or(0);
    let explicit = match mapping(&req.mapping, old.pdf_page_count.unwrap_or(0), new_count) {
        Ok(m) => m,
        Err(e) => return Ok(Err(e)),
    };
    let map = |n: u32| -> Option<u32> {
        match explicit.get(&n) {
            Some(target) => *target,
            None => (n <= new_count).then_some(n),
        }
    };

    let lib = r.load_library(band)?;
    let songs: BTreeMap<_, _> = lib.songs.iter().map(|s| (s.id, s)).collect();
    let pages: BTreeMap<_, _> = lib.pages.iter().map(|p| (p.id, p)).collect();
    let drafts: BTreeMap<PageId, i64> = r
        .list_page_drafts(band)?
        .into_iter()
        .map(|d| (d.draft.page.id, d.updated_at_ms))
        .collect();
    let mut ordered: Vec<&Arrangement> = lib
        .arrangements
        .iter()
        .filter(|a| req.arrangement.is_none_or(|only| only == a.id))
        .collect();
    let title = |a: &Arrangement| {
        songs
            .get(&a.song_id)
            .map(|s| s.title.to_lowercase())
            .unwrap_or_default()
    };
    ordered.sort_by(|a, b| {
        (title(a), a.song_id, a.name.to_lowercase(), a.id).cmp(&(
            title(b),
            b.song_id,
            b.name.to_lowercase(),
            b.id,
        ))
    });

    let mut page_rows = Vec::new();
    let mut changes = Vec::new();
    let mut blocking_drafts = Vec::new();
    let mut kept_views = 0;
    for a in ordered {
        let song_title = songs
            .get(&a.song_id)
            .map(|s| s.title.clone())
            .unwrap_or_default();
        for (i, id) in a.page_ids.iter().enumerate() {
            let Some(page) = pages.get(id) else { continue };
            let (views, doc) = remap_document(&page.document, &old.hash, &new.hash, &map);
            if views.is_empty() {
                continue;
            }
            kept_views += views.iter().filter(|v| v.after.is_none()).count();
            let number = u32::try_from(i + 1).unwrap_or(u32::MAX);
            let draft = drafts.get(id);
            if let Some(doc) = doc {
                let mut after = Page {
                    document: doc,
                    ..(*page).clone()
                };
                after.canonicalize();
                changes.push(((*page).clone(), after));
                if let Some(saved) = draft {
                    blocking_drafts.push(DraftRef {
                        page_id: id.to_string(),
                        arrangement_id: a.id.to_string(),
                        arrangement_name: Some(a.name.clone()),
                        page_number: Some(number),
                        saved_at_ms: *saved,
                    });
                }
            }
            page_rows.push(PageReplacement {
                page_id: id.to_string(),
                song_id: a.song_id.to_string(),
                song_title: song_title.clone(),
                arrangement_id: a.id.to_string(),
                arrangement_name: a.name.clone(),
                page_number: number,
                changes: views.iter().any(|v| v.after.is_some()),
                views,
                has_draft: draft.is_some(),
            });
        }
    }

    let mut personal = Vec::new();
    for c in &lib.personal_contents {
        if req.arrangement.is_some_and(|only| only != c.arrangement_id) {
            continue;
        }
        let (views, _) = remap_personal(&c.body, &old.hash, &new.hash, &map);
        if views.is_empty() {
            continue;
        }
        personal.push(personal_row(c, &lib, views));
    }

    let mut preview = ReplacementPreview {
        revision: String::new(),
        old_asset: (&old).into(),
        new_asset: (&new).into(),
        arrangement_id: req.arrangement.map(|a| a.to_string()),
        changed_pages: changes.len(),
        pages: page_rows,
        personal_contents: personal,
        blocking_drafts,
        kept_views,
    };
    preview.revision = json_revision(&(&preview, &req.mapping_key()))?;
    Ok(Ok(Plan {
        preview,
        old,
        changes,
    }))
}

/// The views of a personal body showing `old`, and the body with the views that have a
/// counterpart switched to `new` (`None` if no view switches).
pub(crate) fn remap_personal(
    body: &PersonalBody,
    old: &AssetHash,
    new: &AssetHash,
    map: &dyn Fn(u32) -> Option<u32>,
) -> (Vec<ViewReplacement>, Option<PersonalBody>) {
    match body {
        PersonalBody::PdfView(v) if v.asset == *old => {
            let mut copy = v.clone();
            let (view, switched) = remap_view(&mut copy, new, map);
            (vec![view], switched.then_some(PersonalBody::PdfView(copy)))
        }
        PersonalBody::RichText(doc) => {
            let (views, doc) = remap_document(doc, old, new, map);
            (views, doc.map(PersonalBody::RichText))
        }
        PersonalBody::Canvas(doc) => {
            let (views, doc) = remap_document(doc, old, new, map);
            (views, doc.map(PersonalBody::Canvas))
        }
        _ => (Vec::new(), None),
    }
}

/// Display row of personal content `c` (member, arrangement, song, scope, page number).
pub(crate) fn personal_row(
    c: &PersonalContent,
    lib: &BandLibrary,
    views: Vec<ViewReplacement>,
) -> PersonalReplacement {
    let a = lib.arrangements.iter().find(|a| a.id == c.arrangement_id);
    let (scope, page_id) = match c.scope {
        PersonalScope::Page { page_id } => ("page", Some(page_id)),
        PersonalScope::Song => ("song", None),
    };
    PersonalReplacement {
        id: c.id.to_string(),
        member_id: c.member_id.to_string(),
        member_name: lib
            .members
            .iter()
            .find(|m| m.id == c.member_id)
            .map(|m| m.display_name.clone()),
        arrangement_id: c.arrangement_id.to_string(),
        arrangement_name: a.map(|a| a.name.clone()),
        song_title: a
            .and_then(|a| lib.songs.iter().find(|s| s.id == a.song_id))
            .map(|s| s.title.clone()),
        scope,
        page_id: page_id.map(|p| p.to_string()),
        page_number: page_id
            .zip(a)
            .and_then(|(p, a)| a.page_number(p))
            .map(NonZeroU32::get),
        views,
    }
}

/// SHA-256 hex of `value`'s JSON (preview revisions).
pub(crate) fn json_revision<T: Serialize>(value: &T) -> cs_store::Result<String> {
    let bytes = serde_json::to_vec(value).map_err(|e| cs_store::StoreError::Codec {
        table: "pdf_preview",
        column: "preview",
        detail: e.to_string(),
    })?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

impl ParsedReplacement {
    /// The mapping as part of the preview revision (a different mapping is another preview).
    fn mapping_key(&self) -> Vec<(u32, Option<u32>)> {
        self.mapping
            .iter()
            .map(|m| (m.old_page, m.new_page))
            .collect()
    }
}

/// How often each asset is used.
#[derive(Debug, Default, Clone, Copy)]
struct Refs {
    pages: usize,
    personal_contents: usize,
    drafts: usize,
    history_entries: usize,
}

fn body_refs(body: &PersonalBody) -> BTreeSet<&AssetHash> {
    match body {
        PersonalBody::PdfView(v) => BTreeSet::from([&v.asset]),
        PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => {
            doc.asset_refs().into_iter().collect()
        }
        PersonalBody::ChordPro(_) => BTreeSet::new(),
    }
}

/// Uses of every asset of `band` (undo entry `skip` not counted).
fn refs(
    r: &Reader<'_>,
    band: BandId,
    known: &[Asset],
    skip: Option<i64>,
) -> cs_store::Result<BTreeMap<AssetHash, Refs>> {
    let mut out: BTreeMap<AssetHash, Refs> = known
        .iter()
        .map(|a| (a.hash.clone(), Refs::default()))
        .collect();
    for page in r.list_pages(band)? {
        for h in page
            .document
            .asset_refs()
            .into_iter()
            .collect::<BTreeSet<_>>()
        {
            if let Some(e) = out.get_mut(h) {
                e.pages += 1;
            }
        }
    }
    for c in r.list_personal_contents(band)? {
        for h in body_refs(&c.body) {
            if let Some(e) = out.get_mut(h) {
                e.personal_contents += 1;
            }
        }
    }
    for d in r.list_page_drafts(band)? {
        for h in d
            .draft
            .page
            .document
            .asset_refs()
            .into_iter()
            .collect::<BTreeSet<_>>()
        {
            if let Some(e) = out.get_mut(h) {
                e.drafts += 1;
            }
        }
    }
    // Personal content drafts (M3.9a) count as drafts too.
    for d in r.list_personal_drafts(band)? {
        for h in body_refs(&d.draft.content.body) {
            if let Some(e) = out.get_mut(h) {
                e.drafts += 1;
            }
        }
    }
    // A hash in the stored records of an undo/trash entry: that step may need the asset again
    // (conservative text search; a 64-hex hash does not occur by chance).
    for entry in r.list_undo(band, false, usize::MAX)? {
        if Some(entry.seq) == skip {
            continue;
        }
        for (h, e) in &mut out {
            if entry.record.before.contains(h.as_str()) || entry.record.after.contains(h.as_str()) {
                e.history_entries += 1;
            }
        }
    }
    Ok(out)
}

fn asset_uses(
    r: &Reader<'_>,
    band: BandId,
    dir: &Path,
    skip: Option<i64>,
) -> cs_store::Result<Vec<AssetUse>> {
    let known = r.list_assets(band)?;
    let counts = refs(r, band, &known, skip)?;
    let mut out: Vec<AssetUse> = known
        .iter()
        .map(|a| {
            let c = counts.get(&a.hash).copied().unwrap_or_default();
            let file = match fs::metadata(assets::path_for(dir, &a.hash)) {
                Ok(m) if m.is_file() && m.len() == a.size_bytes => "present",
                Ok(_) => "wrong_size",
                Err(_) => "missing",
            };
            AssetUse {
                asset: AssetSummary::from(a).with_image_size(dir),
                pages: c.pages,
                personal_contents: c.personal_contents,
                drafts: c.drafts,
                history_entries: c.history_entries,
                referenced: c.pages + c.personal_contents + c.drafts > 0,
                file,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        (a.asset.original_name.to_lowercase(), &a.asset.hash)
            .cmp(&(b.asset.original_name.to_lowercase(), &b.asset.hash))
    });
    Ok(out)
}

/// Refuses undoing `add_pdf` / `add_image` (entry `entry`, `after` = the added asset) while
/// anything uses the asset or another undo/trash step names it (that step could bring a use
/// back).
pub(crate) fn check_asset_unused(
    r: &Reader<'_>,
    band: BandId,
    entry: i64,
    after: &RecordSet,
) -> cs_store::Result<Checked<()>> {
    let counts = refs(r, band, &after.assets, Some(entry))?;
    for a in &after.assets {
        let c = counts.get(&a.hash).copied().unwrap_or_default();
        if c.pages + c.personal_contents + c.drafts + c.history_entries > 0 {
            let what = if a.mime.is_image() { "image" } else { "PDF" };
            return Ok(Err(LibraryError::UndoNotPossible(format!(
                "the {what} \"{}\" is still used ({} page(s), {} personal content(s), {} draft(s), \
                 {} other undo or trash step(s)); undo or remove those first",
                a.original_name, c.pages, c.personal_contents, c.drafts, c.history_entries
            ))));
        }
    }
    Ok(Ok(()))
}
