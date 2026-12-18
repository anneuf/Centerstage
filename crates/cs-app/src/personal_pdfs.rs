//! Moving members' personal content to a new PDF (M3.5b; ADR-0007 amendment 2026-12-09: when
//! the band replaces a PDF, band pages switch and **each member decides for their own personal
//! content**; nobody changes another member's content). Until members and accounts exist on
//! the device (M4) the desktop has no "current member": it offers the move **per personal
//! content item**, explicitly, labelled with the member's name. One call changes exactly one
//! item.
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::preview_personal_pdf_move`] | before/after per view of one item, with a revision |
//! | [`Library::move_personal_pdf`] | applies a previewed move to that item (one undoable step) |
//! | [`Library::personal_on_replaced_pdfs`] | items still showing a PDF their arrangement's band pages no longer show |
//! | [`Library::asset`] | one asset record of the band (security review I5) |
//!
//! # Rules
//!
//! - **Same mapping rules as [`Library::replace_pdf`]**: old page → new page, by default the
//!   same number while the new PDF has it, explicit exceptions (`newPage: null` = no
//!   counterpart). A view switches only if every one of its pages has a counterpart; otherwise
//!   it stays on the old PDF (nothing is dropped). Views on other PDFs are untouched.
//! - **Explicit and stale-safe:** the preview has a `revision` (a hash of the preview, the
//!   mapping and the item's current record); [`Library::move_personal_pdf`] takes the same
//!   request and refuses another revision (`stale_record`). Journal: the item's
//!   `personal_content` outbox row and an undo entry (`move_personal_pdf`) in one transaction.
//! - **"Still on a replaced PDF"** (simple, explainable rule): an item is listed for PDF X when
//!   one of its views shows X, **no band page of its arrangement shows X**, and **at least one
//!   band page of that arrangement shows another PDF** (those PDFs are the `suggestedAssets`,
//!   the likely new version). Items of arrangements whose band pages show no PDF are the
//!   member's own sheets and are not listed. The rule needs no history (undo entries are
//!   pruned), so it also covers replacements made on another device and synced (M4).
//! - **Order of `suggestedAssets`** (M3.6a; the likely replacement first), a deterministic
//!   key per suggested PDF N for the old PDF X, using this device's edit journal where it
//!   helps:
//!   1. PDFs that **replaced X** on this device (a `replace_pdf` undo entry for X whose pages
//!      show N afterwards and not before), the most recent replacement first;
//!   2. then PDFs **added on this device**, the most recently added first (`add_pdf` undo
//!      entries);
//!   3. then the rest (imported or synced PDFs, or journal entries already pruned or undone)
//!      by file name (case-insensitive), then hash.
//!
//!   Journal order is the entry sequence (never reused, independent of the clock). Without
//!   journal entries (another device made the replacement, M4) the order falls back to step 3
//!   – the asset records carry no add time and no replacement history.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use cs_domain::asset::AssetHash;
use cs_domain::id::{BandId, PersonalContentId};
use cs_domain::personal::PersonalBody;
use serde::{Deserialize, Serialize};

use crate::edit::{
    Checked, EditAction, Edited, RecordSet, Subject, commit_edit, edit_error, read_error, revision,
    undo_entry,
};
use crate::library::{Library, LibraryError};
use crate::pdfs::{
    AssetSummary, PdfPageMap, PersonalReplacement, json_revision, load_pdf, mapping, parse_asset,
    personal_row, remap_personal,
};

/// A move of one personal content item to another PDF (JSON, camelCase; unknown fields
/// refused).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonalPdfMove {
    pub personal_content_id: String,
    pub old_asset: String,
    pub new_asset: String,
    /// Exceptions to "same page number" (as in [`crate::pdfs::PdfReplacement::mapping`]).
    #[serde(default)]
    pub mapping: Vec<PdfPageMap>,
}

/// What a move does (or did) to one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalMovePreview {
    /// Pass to [`Library::move_personal_pdf`].
    pub revision: String,
    pub old_asset: AssetSummary,
    pub new_asset: AssetSummary,
    /// The item (member, arrangement, scope, page) with its views on the old PDF.
    pub personal_content: PersonalReplacement,
    /// At least one view switches (`false`: a move changes nothing, `undo: null`).
    pub changes: bool,
    /// Views that stay on the old PDF (a page without counterpart).
    pub kept_views: usize,
}

/// One item still showing a replaced PDF, in [`Library::personal_on_replaced_pdfs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalOnReplacedPdf {
    /// The item; `views` are its views on `oldAsset` (`after: null`).
    pub personal_content: PersonalReplacement,
    pub old_asset: AssetSummary,
    /// PDFs the band pages of the arrangement show now, the likely new version first (order
    /// in the module documentation: replaced the old PDF on this device, then added on this
    /// device, then by file name).
    pub suggested_assets: Vec<AssetSummary>,
}

/// What this device's edit journal says about PDFs (for the order of suggestions).
#[derive(Debug, Default)]
struct PdfHistory {
    /// (old PDF, new PDF) → sequence of the newest `replace_pdf` entry that switched pages
    /// from the old to the new one.
    replaced: BTreeMap<(AssetHash, AssetHash), i64>,
    /// PDF → sequence of its newest `add_pdf` entry.
    added: BTreeMap<AssetHash, i64>,
}

impl PdfHistory {
    fn load(r: &cs_store::Reader<'_>, band: BandId) -> cs_store::Result<Self> {
        let mut out = Self::default();
        for stored in r.list_undo(band, false, usize::MAX)? {
            let action = stored.record.action.as_str();
            if action != EditAction::ReplacePdf.as_str() && action != EditAction::AddPdf.as_str() {
                continue;
            }
            // An unreadable entry only loses its hint (the list must not fail because of it).
            let Some(subject) = undo_entry(&stored)
                .ok()
                .and_then(|e| e.asset_hash)
                .and_then(|h| h.parse::<AssetHash>().ok())
            else {
                continue;
            };
            if action == EditAction::AddPdf.as_str() {
                let seq = out.added.entry(subject).or_insert(stored.seq);
                *seq = (*seq).max(stored.seq);
                continue;
            }
            // A replacement: the PDFs its pages show afterwards and did not show before.
            let refs = |json: &str| -> BTreeSet<AssetHash> {
                serde_json::from_str::<RecordSet>(json)
                    .map(|set| {
                        set.pages
                            .iter()
                            .flat_map(|p| p.document.asset_refs())
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let before = refs(&stored.record.before);
            for new in refs(&stored.record.after).difference(&before) {
                let seq = out
                    .replaced
                    .entry((subject.clone(), new.clone()))
                    .or_insert(stored.seq);
                *seq = (*seq).max(stored.seq);
            }
        }
        Ok(out)
    }

    /// Sort key of suggestion `a` for the old PDF `old` (smaller = first).
    fn rank(
        &self,
        old: &AssetHash,
        a: &AssetSummary,
    ) -> (bool, Reverse<i64>, bool, Reverse<i64>, String, String) {
        let hash = a.hash.parse::<AssetHash>().ok();
        let replaced = hash
            .as_ref()
            .and_then(|h| self.replaced.get(&(old.clone(), h.clone())))
            .copied();
        let added = hash.as_ref().and_then(|h| self.added.get(h)).copied();
        (
            replaced.is_none(),
            Reverse(replaced.unwrap_or(0)),
            added.is_none(),
            Reverse(added.unwrap_or(0)),
            a.original_name.to_lowercase(),
            a.hash.clone(),
        )
    }
}

struct ParsedMove {
    content: PersonalContentId,
    old: AssetHash,
    new: AssetHash,
    mapping: Vec<PdfPageMap>,
}

fn parse_move(request: &PersonalPdfMove) -> Result<ParsedMove, LibraryError> {
    let content = request
        .personal_content_id
        .parse()
        .map_err(|_| LibraryError::InvalidArgument("not a personal content ID".into()))?;
    let old = parse_asset(&request.old_asset)?;
    let new = parse_asset(&request.new_asset)?;
    if old == new {
        return Err(LibraryError::InvalidArgument(
            "the new PDF is the same as the old one".into(),
        ));
    }
    Ok(ParsedMove {
        content,
        old,
        new,
        mapping: request.mapping.clone(),
    })
}

struct MovePlan {
    preview: PersonalMovePreview,
    before: cs_domain::personal::PersonalContent,
    after: Option<cs_domain::personal::PersonalContent>,
    old: cs_domain::asset::Asset,
}

fn plan(
    r: &cs_store::Reader<'_>,
    band: BandId,
    req: &ParsedMove,
) -> cs_store::Result<Checked<MovePlan>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    let Some(current) = r.get_personal_content(band, req.content)? else {
        return Ok(Err(LibraryError::NotFound(format!(
            "personal content {} is not in this band",
            req.content
        ))));
    };
    let old = match load_pdf(r, band, &req.old)? {
        Ok(a) => a,
        Err(e) => return Ok(Err(e)),
    };
    let new = match load_pdf(r, band, &req.new)? {
        Ok(a) => a,
        Err(e) => return Ok(Err(e)),
    };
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
    let (views, body) = remap_personal(&current.body, &old.hash, &new.hash, &map);
    if views.is_empty() {
        return Ok(Err(LibraryError::InvalidArgument(format!(
            "this personal content does not show the PDF \"{}\"",
            old.original_name
        ))));
    }
    let after = body.map(|body| {
        let mut moved = cs_domain::personal::PersonalContent {
            body,
            ..current.clone()
        };
        moved.canonicalize();
        moved
    });
    let lib = r.load_library(band)?;
    let mut preview = PersonalMovePreview {
        revision: String::new(),
        old_asset: (&old).into(),
        new_asset: (&new).into(),
        changes: after.is_some(),
        kept_views: views.iter().filter(|v| v.after.is_none()).count(),
        personal_content: personal_row(&current, &lib, views),
    };
    let mapping_key: Vec<(u32, Option<u32>)> = req
        .mapping
        .iter()
        .map(|m| (m.old_page, m.new_page))
        .collect();
    preview.revision = json_revision(&(&preview, &mapping_key, revision(&current)?))?;
    Ok(Ok(MovePlan {
        preview,
        before: current,
        after,
        old,
    }))
}

impl Library {
    /// What moving one personal content item from `oldAsset` to `newAsset` would do (see the
    /// module documentation). Writes nothing. Refused: unknown item or PDF (`not_found`), the
    /// item does not show the old PDF or both PDFs are the same (`invalid_argument`), mapping
    /// errors (`invalid_input`, fields `mapping[i].oldPage` / `mapping[i].newPage`).
    pub fn preview_personal_pdf_move(
        &self,
        band: BandId,
        request: &PersonalPdfMove,
    ) -> Result<PersonalMovePreview, LibraryError> {
        let req = parse_move(request)?;
        self.store
            .read(|r| Ok(plan(r, band, &req)?.map(|p| p.preview)))
            .map_err(read_error)?
    }

    /// Applies a move previewed with revision `expected_revision` to that one item (outbox row
    /// and undo entry `move_personal_pdf`); returns the preview of what was done. Another
    /// revision → `stale_record`; no view switches → `undo: null`, nothing written. No other
    /// record (another member's content, band pages) is touched.
    pub fn move_personal_pdf(
        &self,
        band: BandId,
        request: &PersonalPdfMove,
        expected_revision: &str,
    ) -> Result<Edited<PersonalMovePreview>, LibraryError> {
        let req = parse_move(request)?;
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let p = match plan(w, band, &req)? {
                    Ok(p) => p,
                    Err(e) => return Ok(Err(e)),
                };
                if p.preview.revision != expected {
                    return Ok(Err(LibraryError::StaleRecord(
                        "the personal content or the PDFs changed since the preview; preview \
                         the move again"
                            .into(),
                    )));
                }
                let Some(after) = p.after else {
                    return Ok(Ok(Edited {
                        value: p.preview,
                        undo: None,
                    }));
                };
                let subject = match w.get_arrangement(band, p.before.arrangement_id)? {
                    Some(a) => match w.get_song(band, a.song_id)? {
                        Some(song) => Subject::arrangement(&song, &a),
                        None => Subject::asset(&p.old),
                    },
                    None => Subject::asset(&p.old),
                }
                .with_asset(&p.old);
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::MovePersonalPdf,
                    &subject,
                    RecordSet {
                        personal_contents: vec![p.before],
                        ..RecordSet::default()
                    },
                    RecordSet {
                        personal_contents: vec![after],
                        ..RecordSet::default()
                    },
                )?;
                Ok(Ok(Edited {
                    value: p.preview,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Personal content still showing a PDF its arrangement's band pages no longer show (the
    /// rule in the module documentation), by song title, arrangement, member and item ID.
    pub fn personal_on_replaced_pdfs(
        &self,
        band: BandId,
    ) -> Result<Vec<PersonalOnReplacedPdf>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let lib = r.load_library(band)?;
                let history = PdfHistory::load(r, band)?;
                let pdf = |h: &AssetHash| {
                    lib.assets
                        .iter()
                        .find(|a| &a.hash == h && a.mime == cs_domain::asset::AssetMime::Pdf)
                };
                let mut out = Vec::new();
                for c in &lib.personal_contents {
                    let Some(a) = lib.arrangements.iter().find(|a| a.id == c.arrangement_id) else {
                        continue;
                    };
                    let band_pdfs: BTreeSet<&AssetHash> = a
                        .page_ids
                        .iter()
                        .filter_map(|id| lib.pages.iter().find(|p| p.id == *id))
                        .flat_map(|p| p.document.asset_refs())
                        .filter(|h| pdf(h).is_some())
                        .collect();
                    if band_pdfs.is_empty() {
                        continue;
                    }
                    let mine: BTreeSet<&AssetHash> = match &c.body {
                        PersonalBody::PdfView(v) => BTreeSet::from([&v.asset]),
                        PersonalBody::RichText(d) | PersonalBody::Canvas(d) => {
                            d.asset_refs().into_iter().collect()
                        }
                        PersonalBody::ChordPro(_) => BTreeSet::new(),
                    };
                    for old in mine.into_iter().filter(|h| !band_pdfs.contains(h)) {
                        let Some(old_asset) = pdf(old) else { continue };
                        // The views on the old PDF (a mapping onto itself switches nothing).
                        let (views, _) = remap_personal(&c.body, old, old, &|_| None);
                        let mut suggested: Vec<AssetSummary> = band_pdfs
                            .iter()
                            .filter_map(|h| pdf(h))
                            .map(AssetSummary::from)
                            .collect();
                        suggested.sort_by_cached_key(|a| history.rank(old, a));
                        out.push(PersonalOnReplacedPdf {
                            personal_content: personal_row(c, &lib, views),
                            old_asset: old_asset.into(),
                            suggested_assets: suggested,
                        });
                    }
                }
                out.sort_by(|x, y| {
                    let k = |e: &PersonalOnReplacedPdf| {
                        (
                            e.personal_content
                                .song_title
                                .clone()
                                .unwrap_or_default()
                                .to_lowercase(),
                            e.personal_content
                                .arrangement_name
                                .clone()
                                .unwrap_or_default()
                                .to_lowercase(),
                            e.personal_content
                                .member_name
                                .clone()
                                .unwrap_or_default()
                                .to_lowercase(),
                            e.personal_content.id.clone(),
                            e.old_asset.hash.clone(),
                        )
                    };
                    k(x).cmp(&k(y))
                });
                Ok(Ok(out))
            })
            .map_err(read_error)?
    }

    /// One asset record of `band` (`None` if the band has no asset with this hash; another
    /// band's asset is `None` too), with the pixel size for an image (M3.6a). Unknown band →
    /// `unknown_band`.
    pub fn asset(
        &self,
        band: BandId,
        hash: &AssetHash,
    ) -> Result<Option<AssetSummary>, LibraryError> {
        let found = self
            .store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                Ok(Ok(r
                    .get_asset(band, hash)?
                    .as_ref()
                    .map(AssetSummary::from)))
            })
            .map_err(read_error)??;
        let dir = crate::assets::band_dir(self.data_dir(), band);
        Ok(found.map(|s| s.with_image_size(&dir)))
    }
}
