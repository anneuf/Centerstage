//! Sets and shows (M3.4a): set lists with their entries, shows with their sets, duration
//! totals and the show readiness check. The set builder UI follows separately; every edit goes
//! through the edit journal of [`crate::edit`] (one transaction with outbox rows and an undo
//! entry, revision checks, band scoping).
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::set_list`] | every set of the band with entry count, duration total and the number of shows using it |
//! | [`Library::set_detail`] | a set with its entries resolved (song, arrangement, pages, duration, fit) and its **revision** |
//! | [`Library::create_set`] / [`Library::rename_set`] | new empty set / its name |
//! | [`Library::duplicate_set`] | copy with new entry IDs (same songs, arrangements, overrides, notes) |
//! | [`Library::set_usage`] / [`Library::delete_set`] | shows using the set / set → trash, its slots in shows removed in the same step |
//! | [`Library::add_set_entry`] | a song (any number of times) at a position, arrangement default = the song's default |
//! | [`Library::update_set_entry`] | arrangement, key/BPM overrides and note of an entry |
//! | [`Library::remove_set_entry`] / [`Library::reorder_set_entries`] | remove one entry / explicit full order |
//! | [`Library::show_list`] / [`Library::show_detail`] | shows with totals / a show with its set slots and **revision** |
//! | [`Library::create_show`] / [`Library::update_show`] | new show / name, date, venue, notes |
//! | [`Library::duplicate_show`] / [`Library::delete_show`] | copy (same sets, new slot IDs) / show → trash |
//! | [`Library::add_show_set`] / [`Library::update_show_set`] | a set slot (a set may appear several times and in several shows) / its label |
//! | [`Library::remove_show_set`] / [`Library::reorder_show_sets`] | remove one slot / explicit full order |
//! | [`Library::check_show`] | what would block loading the show on stage, plus warnings |
//!
//! # Rules
//!
//! - **Model** (domain model, ADR-0006): a set is a band-level record shared by any number of
//!   shows; a show lists set *slots* (`ShowSetEntry`: own ID, set, optional label). A set lists
//!   *entries* (`SetEntry`: own ID, song, optional arrangement = `null` follows the song's
//!   default arrangement, key/BPM overrides, note); the same song may appear several times.
//! - **Revisions:** every set or show edit takes the revision of the whole set/show record
//!   ([`SetDetail::revision`], [`ShowDetail::revision`]) and returns the new detail with the
//!   next revision. A different current revision → [`LibraryError::StaleRecord`]. An edit that
//!   changes nothing → `undo: null`.
//! - **Names** of sets and shows are trimmed; blank → [`LibraryError::Invalid`] field `name`
//!   code `empty`. Slot labels are trimmed, blank = no label (the stage shows the set name).
//!   Notes, venue and entry notes are stored as given (`null` = none).
//! - **Durations** come from the songs (`duration_s`; arrangements and entries have none).
//!   Totals ([`DurationTotal`]) add the known durations and count the entries without one
//!   separately – unknown durations are never guessed. A show counts a set as often as it
//!   appears.
//! - **Fit:** an entry `fits` when every page of its arrangement passes the stage compliance
//!   check of `cs-snapshot` (`page_problems`: structure + fit with the production metrics,
//!   ADR-0013); an arrangement without pages fits (ADR-0006: one empty page). Local page
//!   drafts are not part of the stage content; they are counted (`draftPages`) because the
//!   stage shows the library version.
//! - **Deleting** a set removes its slots from every show in the same undoable step
//!   ([`Library::set_usage`] lists the shows for the confirmation; the same rule as for songs,
//!   owner decision in ADR-0017). Deleting a show affects nothing else. Both go to the trash
//!   ([`Library::deleted_items`]) and are restored with [`Library::undo`].
//! - **Restoring from the trash** (song, arrangement, set): the removed set entries / show
//!   slots go back into their sets / shows **as these are now**, each right after the entry
//!   that preceded it before the delete (or first), so later edits of the set are kept; a set
//!   or show deleted in the meantime is skipped. A set or show whose songs, arrangements or
//!   sets are no longer in the library is not restored ([`LibraryError::UndoNotPossible`]:
//!   restore those first).
//! - **Show readiness** ([`Library::check_show`]) builds the show snapshot exactly as the
//!   stage does (`cs_snapshot::build_snapshot` on the band's library records): pages failing
//!   the compliance check (each page once, with problems) and any other reason the snapshot
//!   cannot be built block loading. Empty sets, empty arrangements and a show without sets do
//!   **not** block (ADR-0006 amendment); they come back as warnings, like pages with an unsaved
//!   local draft.

use std::collections::{BTreeMap, BTreeSet};

use cs_domain::arrangement::Arrangement;
use cs_domain::id::{
    ArrangementId, BandId, PageId, SetEntryId, SetId, ShowId, ShowSetEntryId, SongId,
};
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::library::BandLibrary;
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowDate, ShowSetEntry};
use cs_domain::song::{Bpm, Song};
use cs_snapshot::{BuildOptions, SnapshotError, build_snapshot, page_problems};
use cs_store::{PendingChange, Reader, RecordRef, RecordType, StoreError, Writer};
use serde::{Deserialize, Serialize};

use crate::edit::{
    Checked, EditAction, Edited, FieldError, KeyInputNotation, Keys, NamedRef, RecordSet, Subject,
    UndoEntry, apply, blank_to_none, check_revision, commit_edit, edit_error, field_error,
    load_current, parse_field, read_error, record_changes, revision, sorted_by_name, subject_text,
};
use crate::library::{Library, LibraryError};

// =============================================================================================
// Public types
// =============================================================================================

/// Sum of song durations: the known ones added up, the unknown ones counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DurationTotal {
    /// Seconds: sum of the known song durations.
    pub known_s: u64,
    /// Entries whose song has no duration (not in `known_s`; never guessed).
    pub unknown_count: usize,
}

impl DurationTotal {
    fn add_song(&mut self, duration_s: Option<u32>) {
        match duration_s {
            Some(d) => self.known_s += u64::from(d),
            None => self.unknown_count += 1,
        }
    }

    fn add(&mut self, other: Self) {
        self.known_s += other.known_s;
        self.unknown_count += other.unknown_count;
    }
}

/// One row of the set list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRow {
    pub id: String,
    pub name: String,
    pub entry_count: usize,
    pub duration: DurationTotal,
    /// Shows using the set (each show once).
    pub show_count: usize,
}

/// One entry of a set, resolved for the set builder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetEntryDetail {
    pub id: String,
    pub song_id: String,
    pub song_title: String,
    pub artist: Option<String>,
    /// The arrangement played: the entry's choice, else the song's default arrangement.
    pub arrangement_id: String,
    pub arrangement_name: String,
    /// `true` = the entry has no arrangement of its own and follows the song's default (it
    /// changes when the default changes).
    pub follows_default: bool,
    pub page_count: usize,
    /// The song's duration (seconds); `None` = unknown.
    pub duration_s: Option<u32>,
    /// Key and tempo on stage: entry override, else arrangement override, else the song's
    /// (canonical text, `F#m` / `92.5`, as the snapshot resolves them).
    pub key: Option<String>,
    pub bpm: Option<String>,
    /// The entry's own overrides and note (edit form; `null` = none).
    pub key_override: Option<String>,
    pub bpm_override: Option<String>,
    pub note: Option<String>,
    /// Every page passes the stage compliance check (also `true` without pages).
    pub fits: bool,
    /// Numbers (1-based) of the pages that fail it.
    pub unfit_pages: Vec<u32>,
    /// Pages of the arrangement with an unsaved local draft (the stage shows the library
    /// version).
    pub draft_pages: usize,
}

/// A set for the set builder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetDetail {
    pub id: String,
    /// Pass back to every set edit.
    pub revision: String,
    pub name: String,
    pub entries: Vec<SetEntryDetail>,
    pub duration: DurationTotal,
    /// Every entry fits.
    pub fits: bool,
    /// Shows using the set, by name.
    pub shows: Vec<NamedRef>,
}

/// The fields of a set entry from the set builder. `arrangementId: null` = follow the song's
/// default arrangement. Key and BPM are text as typed (blank = no override).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetEntryInput {
    #[serde(default)]
    pub arrangement_id: Option<String>,
    #[serde(default)]
    pub key_override: Option<String>,
    #[serde(default)]
    pub key_notation: KeyInputNotation,
    #[serde(default)]
    pub bpm_override: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// What deleting a set affects (for the confirmation).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetUsage {
    /// Shows using the set, by name; the delete removes the set from them.
    pub shows: Vec<NamedRef>,
    /// Slots removed (a show may use the set more than once).
    pub slots: usize,
}

/// One row of the show list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowRow {
    pub id: String,
    pub name: String,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
    pub venue: Option<String>,
    /// Set slots (a repeated set counts each time).
    pub set_count: usize,
    pub duration: DurationTotal,
}

/// One set slot of a show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowSlotDetail {
    pub slot_id: String,
    pub set_id: String,
    pub set_name: String,
    /// The slot's own label (`null` = the stage shows the set name).
    pub label: Option<String>,
    pub entry_count: usize,
    pub duration: DurationTotal,
    /// Every entry of the set fits.
    pub fits: bool,
}

/// A show for the show editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowDetail {
    pub id: String,
    /// Pass back to every show edit.
    pub revision: String,
    pub name: String,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
    pub venue: Option<String>,
    pub notes: Option<String>,
    pub sets: Vec<ShowSlotDetail>,
    /// Over all slots.
    pub duration: DurationTotal,
    /// Every slot fits (pages only; [`Library::check_show`] is the full check).
    pub fits: bool,
}

/// Show metadata from the show form. `date` is `YYYY-MM-DD` (blank = none).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShowInput {
    pub name: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub venue: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// One problem of a page (as `cs_snapshot::PageProblem`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageProblemView {
    /// `invalid`, `line_too_wide`, `too_tall`, `chords_overlap`, `chord_past_right_edge`,
    /// `outside_frame`.
    pub code: &'static str,
    pub path: String,
    /// English detail.
    pub detail: String,
}

/// A page of the show that fails the stage compliance check (blocks loading).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnfitShowPage {
    pub song_id: String,
    pub song_title: String,
    pub arrangement_id: String,
    pub arrangement_name: String,
    pub page_id: String,
    pub page_number: u32,
    pub problems: Vec<PageProblemView>,
    /// The page has a local draft (perhaps already fixed there: finish it).
    pub has_draft: bool,
}

/// Why the show snapshot cannot be built, other than unfit pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowCheckError {
    /// `missing_record`, `invalid_record`, `invalid_asset_reference`, `unknown_voice` or
    /// `other`.
    pub code: &'static str,
    /// English detail.
    pub message: String,
}

/// Something worth a look that does **not** block loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowWarning {
    /// `no_sets` (the show is one empty page), `empty_set` (one empty page with the set
    /// label), `empty_arrangement` (one empty page with the song's title), `page_draft` (the
    /// stage shows the library version, not the local draft).
    pub code: &'static str,
    pub slot_id: Option<String>,
    pub set_id: Option<String>,
    pub set_name: Option<String>,
    pub entry_id: Option<String>,
    pub song_title: Option<String>,
    pub arrangement_name: Option<String>,
    pub page_id: Option<String>,
    pub page_number: Option<u32>,
}

/// The result of [`Library::check_show`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowCheck {
    pub show_id: String,
    /// The stage would accept the show as it is now.
    pub loadable: bool,
    /// Pages to fix first (show order, each page once). May be incomplete while `error` is
    /// set (the snapshot builder stops at such an error).
    pub unfit_pages: Vec<UnfitShowPage>,
    pub error: Option<ShowCheckError>,
    pub warnings: Vec<ShowWarning>,
}

// =============================================================================================
// Library methods: sets
// =============================================================================================

impl Library {
    /// Every set of `band`, by name (case-insensitive), then ID.
    pub fn set_list(&self, band: BandId) -> Result<Vec<SetRow>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let songs: BTreeMap<SongId, Option<u32>> = r
                    .list_songs(band)?
                    .into_iter()
                    .map(|s| (s.id, s.duration_s))
                    .collect();
                let mut shows_per_set: BTreeMap<SetId, usize> = BTreeMap::new();
                for show in r.list_shows(band)? {
                    let ids: BTreeSet<SetId> = show.sets.iter().map(|s| s.set_id).collect();
                    for id in ids {
                        *shows_per_set.entry(id).or_default() += 1;
                    }
                }
                let mut rows: Vec<SetRow> = r
                    .list_sets(band)?
                    .into_iter()
                    .map(|set| SetRow {
                        id: set.id.to_string(),
                        entry_count: set.entries.len(),
                        duration: set_duration(&set, &songs),
                        show_count: shows_per_set.get(&set.id).copied().unwrap_or(0),
                        name: set.name,
                    })
                    .collect();
                rows.sort_by(|a, b| {
                    a.name
                        .to_lowercase()
                        .cmp(&b.name.to_lowercase())
                        .then_with(|| a.id.cmp(&b.id))
                });
                Ok(Ok(rows))
            })
            .map_err(read_error)?
    }

    /// A set of `band` with its entries resolved and its revision.
    pub fn set_detail(&self, band: BandId, set: SetId) -> Result<SetDetail, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_set(r, band, set)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(set_detail(r, band, &current)?))
            })
            .map_err(read_error)?
    }

    /// Creates an empty set called `name` (trimmed).
    pub fn create_set(&self, band: BandId, name: &str) -> Result<Edited<SetDetail>, LibraryError> {
        let set = Set {
            id: SetId::new_v7(),
            band_id: band,
            name: name.trim().to_owned(),
            entries: Vec::new(),
        };
        validate_set(&set)?;
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::CreateSet,
                    &Subject::set(&set, None),
                    RecordSet::default(),
                    RecordSet::sets(vec![set.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: set_detail(w, band, &set)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Renames `set` to `name` (trimmed). Same name → `undo: null`.
    pub fn rename_set(
        &self,
        band: BandId,
        set: SetId,
        expected_revision: &str,
        name: &str,
    ) -> Result<Edited<SetDetail>, LibraryError> {
        let name = name.trim().to_owned();
        self.modify_set(
            band,
            set,
            expected_revision,
            EditAction::UpdateSet,
            move |_, current| {
                let updated = Set {
                    name,
                    ..current.clone()
                };
                Ok(match set_errors(&updated) {
                    errors if errors.is_empty() => Ok((updated, None)),
                    errors => Err(LibraryError::Invalid(errors)),
                })
            },
        )
    }

    /// Copies `set` as a new set called `name` (trimmed): the same entries (songs,
    /// arrangement choices, overrides, notes) with new entry IDs. Shows are not changed.
    pub fn duplicate_set(
        &self,
        band: BandId,
        set: SetId,
        name: &str,
    ) -> Result<Edited<SetDetail>, LibraryError> {
        let name = name.trim().to_owned();
        self.store
            .write(move |w| {
                let source = match load_set(w, band, set)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                let copy = Set {
                    id: SetId::new_v7(),
                    band_id: band,
                    name,
                    entries: source
                        .entries
                        .iter()
                        .map(|e| SetEntry {
                            id: SetEntryId::new_v7(),
                            ..e.clone()
                        })
                        .collect(),
                };
                let errors = set_errors(&copy);
                if !errors.is_empty() {
                    return Ok(Err(LibraryError::Invalid(errors)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DuplicateSet,
                    &Subject::set(&copy, None),
                    RecordSet::default(),
                    RecordSet::sets(vec![copy.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: set_detail(w, band, &copy)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// The shows a delete of `set` would change.
    pub fn set_usage(&self, band: BandId, set: SetId) -> Result<SetUsage, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_set(r, band, set)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                let shows: Vec<Show> = shows_using(r, band, current.id)?;
                Ok(Ok(SetUsage {
                    slots: shows
                        .iter()
                        .map(|s| s.sets.iter().filter(|x| x.set_id == set).count())
                        .sum(),
                    shows: named_shows(&shows),
                }))
            })
            .map_err(read_error)?
    }

    /// Moves `set` to the trash and removes its slots from every show in the same step
    /// ([`Library::set_usage`] lists them for the confirmation; [`Library::undo`] restores
    /// the set and puts the slots back).
    pub fn delete_set(
        &self,
        band: BandId,
        set: SetId,
        expected_revision: &str,
    ) -> Result<UndoEntry, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_set(w, band, set)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "set")? {
                    return Ok(Err(e));
                }
                let shows_before = shows_using(w, band, set)?;
                let shows_after: Vec<Show> = shows_before
                    .iter()
                    .map(|s| Show {
                        sets: s.sets.iter().filter(|x| x.set_id != set).cloned().collect(),
                        ..s.clone()
                    })
                    .collect();
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DeleteSet,
                    &Subject::set(&current, None),
                    RecordSet {
                        sets: vec![current.clone()],
                        shows: shows_before,
                        ..RecordSet::default()
                    },
                    RecordSet::shows(shows_after),
                )?;
                Ok(undo.ok_or_else(crate::edit::nothing_written))
            })
            .map_err(edit_error)?
    }

    /// Adds `song` to `set` at `position` (0-based; `None` = at the end) with the fields of
    /// `input` (`arrangementId: null` = the song's default arrangement). The same song may be
    /// in a set several times (each entry has its own ID).
    pub fn add_set_entry(
        &self,
        band: BandId,
        set: SetId,
        expected_revision: &str,
        song: SongId,
        input: &SetEntryInput,
        position: Option<usize>,
    ) -> Result<Edited<SetDetail>, LibraryError> {
        let input = input.clone();
        self.modify_set(
            band,
            set,
            expected_revision,
            EditAction::AddSetEntry,
            move |w, current| {
                let count = current.entries.len();
                let at = position.unwrap_or(count);
                if at > count {
                    return Ok(Err(LibraryError::InvalidArgument(format!(
                        "position {at} is past the end of the set ({count} entries)"
                    ))));
                }
                let Some(owner) = w.get_song(band, song)? else {
                    return Ok(Err(LibraryError::NotFound(format!(
                        "song {song} is not in this band"
                    ))));
                };
                let entry = match build_entry(w, band, SetEntryId::new_v7(), &owner, &input)? {
                    Ok(e) => e,
                    Err(e) => return Ok(Err(e)),
                };
                let mut updated = current.clone();
                updated.entries.insert(at, entry);
                Ok(Ok((updated, Some(owner))))
            },
        )
    }

    /// Replaces arrangement choice, overrides and note of entry `entry` of `set` with
    /// `input` (the song stays). No change → `undo: null`.
    pub fn update_set_entry(
        &self,
        band: BandId,
        set: SetId,
        expected_revision: &str,
        entry: SetEntryId,
        input: &SetEntryInput,
    ) -> Result<Edited<SetDetail>, LibraryError> {
        let input = input.clone();
        self.modify_set(
            band,
            set,
            expected_revision,
            EditAction::UpdateSetEntry,
            move |w, current| {
                let Some(index) = current.entries.iter().position(|e| e.id == entry) else {
                    return Ok(Err(entry_not_found(entry)));
                };
                let owner = existing_song(w, band, current.entries[index].song_id)?;
                let new = match build_entry(w, band, entry, &owner, &input)? {
                    Ok(e) => e,
                    Err(e) => return Ok(Err(e)),
                };
                let mut updated = current.clone();
                updated.entries[index] = new;
                Ok(Ok((updated, Some(owner))))
            },
        )
    }

    /// Removes entry `entry` from `set` (undo puts it back).
    pub fn remove_set_entry(
        &self,
        band: BandId,
        set: SetId,
        expected_revision: &str,
        entry: SetEntryId,
    ) -> Result<Edited<SetDetail>, LibraryError> {
        self.modify_set(
            band,
            set,
            expected_revision,
            EditAction::RemoveSetEntry,
            move |w, current| {
                let Some(index) = current.entries.iter().position(|e| e.id == entry) else {
                    return Ok(Err(entry_not_found(entry)));
                };
                let owner = existing_song(w, band, current.entries[index].song_id)?;
                let mut updated = current.clone();
                updated.entries.remove(index);
                Ok(Ok((updated, Some(owner))))
            },
        )
    }

    /// Puts the entries of `set` in the order `order` (every entry exactly once,
    /// [`LibraryError::InvalidArgument`] otherwise). Same order → `undo: null`.
    pub fn reorder_set_entries(
        &self,
        band: BandId,
        set: SetId,
        expected_revision: &str,
        order: &[SetEntryId],
    ) -> Result<Edited<SetDetail>, LibraryError> {
        let order = order.to_vec();
        self.modify_set(
            band,
            set,
            expected_revision,
            EditAction::ReorderSetEntries,
            move |_, current| {
                let Some(entries) = reordered(&current.entries, &order, |e| e.id) else {
                    return Ok(Err(LibraryError::InvalidArgument(
                        "the new order must list every entry of the set exactly once".into(),
                    )));
                };
                Ok(Ok((
                    Set {
                        entries,
                        ..current.clone()
                    },
                    None,
                )))
            },
        )
    }

    /// Loads `set`, checks the revision, lets `change` build the new version (and the song an
    /// entry action concerns) and commits it as `action`.
    fn modify_set<F>(
        &self,
        band: BandId,
        set: SetId,
        expected_revision: &str,
        action: EditAction,
        change: F,
    ) -> Result<Edited<SetDetail>, LibraryError>
    where
        F: FnOnce(&Writer<'_>, &Set) -> cs_store::Result<Checked<(Set, Option<Song>)>>
            + Send
            + 'static,
    {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_set(w, band, set)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "set")? {
                    return Ok(Err(e));
                }
                let (updated, song) = match change(w, &current)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                let undo = commit_edit(
                    w,
                    band,
                    action,
                    &Subject::set(&updated, song.as_ref()),
                    RecordSet::sets(vec![current]),
                    RecordSet::sets(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: set_detail(w, band, &updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }
}

// =============================================================================================
// Library methods: shows
// =============================================================================================

impl Library {
    /// Every show of `band`: dated shows by date, then the undated ones; ties by name
    /// (case-insensitive), then ID.
    pub fn show_list(&self, band: BandId) -> Result<Vec<ShowRow>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let songs: BTreeMap<SongId, Option<u32>> = r
                    .list_songs(band)?
                    .into_iter()
                    .map(|s| (s.id, s.duration_s))
                    .collect();
                let sets: BTreeMap<SetId, DurationTotal> = r
                    .list_sets(band)?
                    .iter()
                    .map(|s| (s.id, set_duration(s, &songs)))
                    .collect();
                let mut shows = r.list_shows(band)?;
                shows.sort_by(|a, b| {
                    (a.date.is_none(), a.date, a.name.to_lowercase(), a.id).cmp(&(
                        b.date.is_none(),
                        b.date,
                        b.name.to_lowercase(),
                        b.id,
                    ))
                });
                let rows = shows
                    .into_iter()
                    .map(|show| {
                        let mut duration = DurationTotal::default();
                        for slot in &show.sets {
                            duration.add(sets.get(&slot.set_id).copied().unwrap_or_default());
                        }
                        ShowRow {
                            id: show.id.to_string(),
                            date: show.date.map(|d| d.to_string()),
                            venue: show.venue,
                            set_count: show.sets.len(),
                            duration,
                            name: show.name,
                        }
                    })
                    .collect();
                Ok(Ok(rows))
            })
            .map_err(read_error)?
    }

    /// A show of `band` with its set slots, totals and revision.
    pub fn show_detail(&self, band: BandId, show: ShowId) -> Result<ShowDetail, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_show(r, band, show)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(show_detail(r, band, &current)?))
            })
            .map_err(read_error)?
    }

    /// Creates a show without sets from `input`.
    pub fn create_show(
        &self,
        band: BandId,
        input: &ShowInput,
    ) -> Result<Edited<ShowDetail>, LibraryError> {
        let mut errors = Vec::new();
        let show = build_show(ShowId::new_v7(), band, input, Vec::new(), &mut errors);
        if !errors.is_empty() {
            return Err(LibraryError::Invalid(errors));
        }
        self.store
            .write(move |w| {
                if w.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::CreateShow,
                    &Subject::show(&show, None),
                    RecordSet::default(),
                    RecordSet::shows(vec![show.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: show_detail(w, band, &show)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Replaces name, date, venue and notes of `show` with `input` (the sets stay). No change
    /// → `undo: null`.
    pub fn update_show(
        &self,
        band: BandId,
        show: ShowId,
        expected_revision: &str,
        input: &ShowInput,
    ) -> Result<Edited<ShowDetail>, LibraryError> {
        let input = input.clone();
        self.modify_show(
            band,
            show,
            expected_revision,
            EditAction::UpdateShow,
            move |_, current| {
                let mut errors = Vec::new();
                let updated = build_show(
                    current.id,
                    current.band_id,
                    &input,
                    current.sets.clone(),
                    &mut errors,
                );
                Ok(if errors.is_empty() {
                    Ok((updated, None))
                } else {
                    Err(LibraryError::Invalid(errors))
                })
            },
        )
    }

    /// Copies `show` as a new show called `name` (trimmed): date, venue, notes and the same
    /// sets (shared, not copied) in new slots with their labels.
    pub fn duplicate_show(
        &self,
        band: BandId,
        show: ShowId,
        name: &str,
    ) -> Result<Edited<ShowDetail>, LibraryError> {
        let name = name.trim().to_owned();
        self.store
            .write(move |w| {
                let source = match load_show(w, band, show)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                let copy = Show {
                    id: ShowId::new_v7(),
                    name,
                    sets: source
                        .sets
                        .iter()
                        .map(|s| ShowSetEntry {
                            id: ShowSetEntryId::new_v7(),
                            ..s.clone()
                        })
                        .collect(),
                    ..source
                };
                if let Err(errs) = copy.validate() {
                    return Ok(Err(LibraryError::Invalid(
                        errs.iter().map(field_error).collect(),
                    )));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DuplicateShow,
                    &Subject::show(&copy, None),
                    RecordSet::default(),
                    RecordSet::shows(vec![copy.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: show_detail(w, band, &copy)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Moves `show` to the trash (nothing else references a show; its sets stay).
    pub fn delete_show(
        &self,
        band: BandId,
        show: ShowId,
        expected_revision: &str,
    ) -> Result<UndoEntry, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_show(w, band, show)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "show")? {
                    return Ok(Err(e));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DeleteShow,
                    &Subject::show(&current, None),
                    RecordSet::shows(vec![current.clone()]),
                    RecordSet::default(),
                )?;
                Ok(undo.ok_or_else(crate::edit::nothing_written))
            })
            .map_err(edit_error)?
    }

    /// Adds `set` to `show` at `position` (0-based; `None` = at the end) with `label`
    /// (trimmed, blank = none). A set may be in a show more than once and in any number of
    /// shows.
    pub fn add_show_set(
        &self,
        band: BandId,
        show: ShowId,
        expected_revision: &str,
        set: SetId,
        label: Option<&str>,
        position: Option<usize>,
    ) -> Result<Edited<ShowDetail>, LibraryError> {
        let label = blank_to_none(label).map(str::to_owned);
        self.modify_show(
            band,
            show,
            expected_revision,
            EditAction::AddShowSet,
            move |w, current| {
                let count = current.sets.len();
                let at = position.unwrap_or(count);
                if at > count {
                    return Ok(Err(LibraryError::InvalidArgument(format!(
                        "position {at} is past the end of the show ({count} sets)"
                    ))));
                }
                let Some(added) = w.get_set(band, set)? else {
                    return Ok(Err(LibraryError::NotFound(format!(
                        "set {set} is not in this band"
                    ))));
                };
                let mut updated = current.clone();
                updated.sets.insert(
                    at,
                    ShowSetEntry {
                        id: ShowSetEntryId::new_v7(),
                        set_id: set,
                        label,
                    },
                );
                Ok(Ok((updated, Some(added))))
            },
        )
    }

    /// Sets the label of slot `slot` of `show` (trimmed, blank = none: the stage shows the set
    /// name). Same label → `undo: null`.
    pub fn update_show_set(
        &self,
        band: BandId,
        show: ShowId,
        expected_revision: &str,
        slot: ShowSetEntryId,
        label: Option<&str>,
    ) -> Result<Edited<ShowDetail>, LibraryError> {
        let label = blank_to_none(label).map(str::to_owned);
        self.modify_show(
            band,
            show,
            expected_revision,
            EditAction::UpdateShowSet,
            move |w, current| {
                let Some(index) = current.sets.iter().position(|s| s.id == slot) else {
                    return Ok(Err(slot_not_found(slot)));
                };
                let set = existing_set(w, band, current.sets[index].set_id)?;
                let mut updated = current.clone();
                updated.sets[index].label = label;
                Ok(Ok((updated, Some(set))))
            },
        )
    }

    /// Removes slot `slot` from `show` (the set itself stays).
    pub fn remove_show_set(
        &self,
        band: BandId,
        show: ShowId,
        expected_revision: &str,
        slot: ShowSetEntryId,
    ) -> Result<Edited<ShowDetail>, LibraryError> {
        self.modify_show(
            band,
            show,
            expected_revision,
            EditAction::RemoveShowSet,
            move |w, current| {
                let Some(index) = current.sets.iter().position(|s| s.id == slot) else {
                    return Ok(Err(slot_not_found(slot)));
                };
                let set = existing_set(w, band, current.sets[index].set_id)?;
                let mut updated = current.clone();
                updated.sets.remove(index);
                Ok(Ok((updated, Some(set))))
            },
        )
    }

    /// Puts the slots of `show` in the order `order` (every slot exactly once,
    /// [`LibraryError::InvalidArgument`] otherwise). Same order → `undo: null`.
    pub fn reorder_show_sets(
        &self,
        band: BandId,
        show: ShowId,
        expected_revision: &str,
        order: &[ShowSetEntryId],
    ) -> Result<Edited<ShowDetail>, LibraryError> {
        let order = order.to_vec();
        self.modify_show(
            band,
            show,
            expected_revision,
            EditAction::ReorderShowSets,
            move |_, current| {
                let Some(sets) = reordered(&current.sets, &order, |s| s.id) else {
                    return Ok(Err(LibraryError::InvalidArgument(
                        "the new order must list every set slot of the show exactly once".into(),
                    )));
                };
                Ok(Ok((
                    Show {
                        sets,
                        ..current.clone()
                    },
                    None,
                )))
            },
        )
    }

    /// What would block loading `show` on stage now, and warnings that do not block (see the
    /// module rules). Reads only.
    pub fn check_show(&self, band: BandId, show: ShowId) -> Result<ShowCheck, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_show(r, band, show)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                let lib = r.load_library(band)?;
                let drafts: BTreeSet<PageId> = r
                    .list_page_drafts(band)?
                    .iter()
                    .map(|d| d.draft.page.id)
                    .collect();
                Ok(Ok(show_check(&lib, &current, &drafts)))
            })
            .map_err(read_error)?
    }

    /// Like [`Library::modify_set`] for shows (`Option<Set>`: the set of the slot concerned).
    fn modify_show<F>(
        &self,
        band: BandId,
        show: ShowId,
        expected_revision: &str,
        action: EditAction,
        change: F,
    ) -> Result<Edited<ShowDetail>, LibraryError>
    where
        F: FnOnce(&Writer<'_>, &Show) -> cs_store::Result<Checked<(Show, Option<Set>)>>
            + Send
            + 'static,
    {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_show(w, band, show)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "show")? {
                    return Ok(Err(e));
                }
                let (updated, set) = match change(w, &current)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                let undo = commit_edit(
                    w,
                    band,
                    action,
                    &Subject::show(&updated, set.as_ref()),
                    RecordSet::shows(vec![current]),
                    RecordSet::shows(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: show_detail(w, band, &updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }
}

// =============================================================================================
// Loading, building and resolving
// =============================================================================================

fn load_set(r: &Reader<'_>, band: BandId, set: SetId) -> cs_store::Result<Checked<Set>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    Ok(r.get_set(band, set)?
        .ok_or_else(|| LibraryError::NotFound(format!("set {set} is not in this band"))))
}

fn load_show(r: &Reader<'_>, band: BandId, show: ShowId) -> cs_store::Result<Checked<Show>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    Ok(r.get_show(band, show)?
        .ok_or_else(|| LibraryError::NotFound(format!("show {show} is not in this band"))))
}

/// A song a stored set entry names (present: foreign key).
fn existing_song(r: &Reader<'_>, band: BandId, song: SongId) -> cs_store::Result<Song> {
    r.get_song(band, song)?
        .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Song, song)))
}

/// A set a stored show slot names (present: foreign key).
fn existing_set(r: &Reader<'_>, band: BandId, set: SetId) -> cs_store::Result<Set> {
    r.get_set(band, set)?
        .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Set, set)))
}

fn entry_not_found(entry: SetEntryId) -> LibraryError {
    LibraryError::NotFound(format!("entry {entry} is not in this set"))
}

fn slot_not_found(slot: ShowSetEntryId) -> LibraryError {
    LibraryError::NotFound(format!("set slot {slot} is not in this show"))
}

fn shows_using(r: &Reader<'_>, band: BandId, set: SetId) -> cs_store::Result<Vec<Show>> {
    Ok(r.list_shows(band)?
        .into_iter()
        .filter(|s| s.sets.iter().any(|x| x.set_id == set))
        .collect())
}

fn named_shows(shows: &[Show]) -> Vec<NamedRef> {
    sorted_by_name(
        shows
            .iter()
            .map(|s| NamedRef {
                id: s.id.to_string(),
                name: s.name.clone(),
            })
            .collect(),
    )
}

fn set_errors(set: &Set) -> Vec<FieldError> {
    set.validate()
        .err()
        .map(|errs| errs.iter().map(field_error).collect())
        .unwrap_or_default()
}

fn validate_set(set: &Set) -> Result<(), LibraryError> {
    let errors = set_errors(set);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(LibraryError::Invalid(errors))
    }
}

/// `items` in the order of `order` if that lists every item exactly once.
fn reordered<T: Clone, K: Ord + Copy>(
    items: &[T],
    order: &[K],
    key: impl Fn(&T) -> K,
) -> Option<Vec<T>> {
    let by_key: BTreeMap<K, &T> = items.iter().map(|i| (key(i), i)).collect();
    let unique: BTreeSet<K> = order.iter().copied().collect();
    if order.len() != items.len() || unique.len() != order.len() {
        return None;
    }
    order
        .iter()
        .map(|k| by_key.get(k).map(|i| (*i).clone()))
        .collect()
}

/// A set entry for `song` from the set builder's input; the arrangement must be one of the
/// song's.
fn build_entry(
    r: &Reader<'_>,
    band: BandId,
    id: SetEntryId,
    song: &Song,
    input: &SetEntryInput,
) -> cs_store::Result<Checked<SetEntry>> {
    let mut errors = Vec::new();
    let arrangement_id = match input.arrangement_id.as_deref() {
        None => None,
        Some(text) => match text.parse::<ArrangementId>() {
            Ok(a)
                if r.get_arrangement(band, a)?
                    .is_some_and(|x| x.song_id == song.id) =>
            {
                Some(a)
            }
            _ => {
                errors.push(FieldError {
                    field: "arrangementId".into(),
                    code: "invalid",
                    problem: "not an arrangement of this song".into(),
                });
                None
            }
        },
    };
    let notation = KeyNotation::from(input.key_notation);
    let entry = SetEntry {
        id,
        song_id: song.id,
        arrangement_id,
        key_override: parse_field(
            "keyOverride",
            input.key_override.as_deref(),
            &mut errors,
            |s| MusicalKey::parse(s, notation),
        ),
        bpm_override: parse_field(
            "bpmOverride",
            input.bpm_override.as_deref(),
            &mut errors,
            str::parse::<Bpm>,
        ),
        note: input.note.clone(),
    };
    Ok(if errors.is_empty() {
        Ok(entry)
    } else {
        Err(LibraryError::Invalid(errors))
    })
}

fn build_show(
    id: ShowId,
    band: BandId,
    input: &ShowInput,
    sets: Vec<ShowSetEntry>,
    errors: &mut Vec<FieldError>,
) -> Show {
    let show = Show {
        id,
        band_id: band,
        name: input.name.trim().to_owned(),
        date: parse_field(
            "date",
            input.date.as_deref(),
            errors,
            str::parse::<ShowDate>,
        ),
        venue: input.venue.clone(),
        notes: input.notes.clone(),
        sets,
    };
    if let Err(errs) = show.validate() {
        errors.extend(errs.iter().map(field_error));
    }
    show
}

fn set_duration(set: &Set, songs: &BTreeMap<SongId, Option<u32>>) -> DurationTotal {
    let mut total = DurationTotal::default();
    for e in &set.entries {
        total.add_song(songs.get(&e.song_id).copied().flatten());
    }
    total
}

/// An arrangement with the stage check of its pages.
struct ArrangementInfo {
    arrangement: Arrangement,
    unfit_pages: Vec<u32>,
    draft_pages: usize,
}

/// Resolves set entries with caches (a song or arrangement used several times is loaded and
/// checked once per call).
struct Resolver<'a, 'b> {
    r: &'a Reader<'b>,
    band: BandId,
    drafts: BTreeSet<PageId>,
    songs: BTreeMap<SongId, Song>,
    arrangements: BTreeMap<ArrangementId, ArrangementInfo>,
    sets: BTreeMap<SetId, (Set, Vec<SetEntryDetail>)>,
}

impl<'a, 'b> Resolver<'a, 'b> {
    fn new(r: &'a Reader<'b>, band: BandId) -> cs_store::Result<Self> {
        Ok(Self {
            r,
            band,
            drafts: r
                .list_page_drafts(band)?
                .iter()
                .map(|d| d.draft.page.id)
                .collect(),
            songs: BTreeMap::new(),
            arrangements: BTreeMap::new(),
            sets: BTreeMap::new(),
        })
    }

    fn song(&mut self, id: SongId) -> cs_store::Result<Song> {
        if let Some(s) = self.songs.get(&id) {
            return Ok(s.clone());
        }
        let song = existing_song(self.r, self.band, id)?;
        self.songs.insert(id, song.clone());
        Ok(song)
    }

    fn arrangement(&mut self, id: ArrangementId) -> cs_store::Result<&ArrangementInfo> {
        if !self.arrangements.contains_key(&id) {
            let arrangement = self
                .r
                .get_arrangement(self.band, id)?
                .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Arrangement, id)))?;
            let mut unfit_pages = Vec::new();
            let mut draft_pages = 0;
            for (i, page_id) in arrangement.page_ids.iter().enumerate() {
                let page = self.r.get_page(self.band, *page_id)?.ok_or_else(|| {
                    StoreError::NotFound(RecordRef::new(RecordType::Page, page_id))
                })?;
                if !page_problems(&page).is_empty() {
                    unfit_pages.push(u32::try_from(i + 1).unwrap_or(u32::MAX));
                }
                if self.drafts.contains(page_id) {
                    draft_pages += 1;
                }
            }
            self.arrangements.insert(
                id,
                ArrangementInfo {
                    arrangement,
                    unfit_pages,
                    draft_pages,
                },
            );
        }
        self.arrangements
            .get(&id)
            .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Arrangement, id)))
    }

    fn entry(&mut self, e: &SetEntry) -> cs_store::Result<SetEntryDetail> {
        let song = self.song(e.song_id)?;
        let info = self.arrangement(e.arrangement_id.unwrap_or(song.default_arrangement_id))?;
        let a = &info.arrangement;
        Ok(SetEntryDetail {
            id: e.id.to_string(),
            song_id: song.id.to_string(),
            arrangement_id: a.id.to_string(),
            arrangement_name: a.name.clone(),
            follows_default: e.arrangement_id.is_none(),
            page_count: a.page_ids.len(),
            duration_s: song.duration_s,
            key: e
                .key_override
                .or(a.key_override)
                .or(song.key)
                .map(|k| k.to_string()),
            bpm: e
                .bpm_override
                .or(a.bpm_override)
                .or(song.bpm)
                .map(|b| b.to_string()),
            key_override: e.key_override.map(|k| k.to_string()),
            bpm_override: e.bpm_override.map(|b| b.to_string()),
            note: e.note.clone(),
            fits: info.unfit_pages.is_empty(),
            unfit_pages: info.unfit_pages.clone(),
            draft_pages: info.draft_pages,
            song_title: song.title,
            artist: song.artist,
        })
    }

    fn entries(&mut self, set: &Set) -> cs_store::Result<Vec<SetEntryDetail>> {
        set.entries.iter().map(|e| self.entry(e)).collect()
    }

    /// The set `id` (stored) with its resolved entries.
    fn set(&mut self, id: SetId) -> cs_store::Result<&(Set, Vec<SetEntryDetail>)> {
        if !self.sets.contains_key(&id) {
            let set = existing_set(self.r, self.band, id)?;
            let entries = self.entries(&set)?;
            self.sets.insert(id, (set, entries));
        }
        self.sets
            .get(&id)
            .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Set, id)))
    }
}

fn totals(entries: &[SetEntryDetail]) -> (DurationTotal, bool) {
    let mut duration = DurationTotal::default();
    for e in entries {
        duration.add_song(e.duration_s);
    }
    (duration, entries.iter().all(|e| e.fits))
}

pub(crate) fn set_detail(r: &Reader<'_>, band: BandId, set: &Set) -> cs_store::Result<SetDetail> {
    let entries = Resolver::new(r, band)?.entries(set)?;
    let (duration, fits) = totals(&entries);
    Ok(SetDetail {
        id: set.id.to_string(),
        revision: revision(set)?,
        name: set.name.clone(),
        entries,
        duration,
        fits,
        shows: named_shows(&shows_using(r, band, set.id)?),
    })
}

fn show_detail(r: &Reader<'_>, band: BandId, show: &Show) -> cs_store::Result<ShowDetail> {
    let mut resolver = Resolver::new(r, band)?;
    let mut sets = Vec::with_capacity(show.sets.len());
    let mut duration = DurationTotal::default();
    for slot in &show.sets {
        let (set, entries) = resolver.set(slot.set_id)?;
        let (set_total, fits) = totals(entries);
        duration.add(set_total);
        sets.push(ShowSlotDetail {
            slot_id: slot.id.to_string(),
            set_id: set.id.to_string(),
            set_name: set.name.clone(),
            label: slot.label.clone(),
            entry_count: entries.len(),
            duration: set_total,
            fits,
        });
    }
    Ok(ShowDetail {
        id: show.id.to_string(),
        revision: revision(show)?,
        name: show.name.clone(),
        date: show.date.map(|d| d.to_string()),
        venue: show.venue.clone(),
        notes: show.notes.clone(),
        fits: sets.iter().all(|s| s.fits),
        sets,
        duration,
    })
}

// =============================================================================================
// Show readiness
// =============================================================================================

fn snapshot_error_code(e: &SnapshotError) -> &'static str {
    match e {
        SnapshotError::UnknownShow(_)
        | SnapshotError::UnknownSet(_)
        | SnapshotError::UnknownSong(_)
        | SnapshotError::UnknownArrangement(_)
        | SnapshotError::UnknownPage(_)
        | SnapshotError::UnknownAsset(_)
        | SnapshotError::UnknownMember(_) => "missing_record",
        SnapshotError::ForeignBand { .. }
        | SnapshotError::ArrangementOfOtherSong { .. }
        | SnapshotError::PageOfOtherArrangement { .. }
        | SnapshotError::Invalid { .. } => "invalid_record",
        SnapshotError::AssetTypeMismatch { .. } | SnapshotError::PdfPageOutOfRange { .. } => {
            "invalid_asset_reference"
        }
        SnapshotError::UnknownVoice(_) => "unknown_voice",
        _ => "other",
    }
}

fn warning(code: &'static str) -> ShowWarning {
    ShowWarning {
        code,
        slot_id: None,
        set_id: None,
        set_name: None,
        entry_id: None,
        song_title: None,
        arrangement_name: None,
        page_id: None,
        page_number: None,
    }
}

/// The readiness of `show` against the band's records `lib` (`drafts`: pages with a local
/// draft). Pure.
pub(crate) fn show_check(lib: &BandLibrary, show: &Show, drafts: &BTreeSet<PageId>) -> ShowCheck {
    let mut check = ShowCheck {
        show_id: show.id.to_string(),
        loadable: false,
        unfit_pages: Vec::new(),
        error: None,
        warnings: Vec::new(),
    };
    match build_snapshot(lib, show.id, &BuildOptions::default()) {
        Ok(_) => check.loadable = true,
        Err(SnapshotError::PagesNotCompliant(pages)) => {
            check.unfit_pages = pages
                .into_iter()
                .map(|p| UnfitShowPage {
                    song_id: p.song_id.to_string(),
                    song_title: p.song_title,
                    arrangement_id: p.arrangement_id.to_string(),
                    arrangement_name: p.arrangement_name,
                    has_draft: drafts.contains(&p.page_id),
                    page_id: p.page_id.to_string(),
                    page_number: p.page_number,
                    problems: p
                        .problems
                        .into_iter()
                        .map(|x| PageProblemView {
                            code: x.code,
                            path: x.path,
                            detail: x.detail,
                        })
                        .collect(),
                })
                .collect();
        }
        Err(e) => {
            check.error = Some(ShowCheckError {
                code: snapshot_error_code(&e),
                message: e.to_string(),
            });
        }
    }

    // Warnings (never blocking), in show order.
    if show.sets.is_empty() {
        check.warnings.push(warning("no_sets"));
    }
    let sets: BTreeMap<SetId, &Set> = lib.sets.iter().map(|s| (s.id, s)).collect();
    let songs: BTreeMap<SongId, &Song> = lib.songs.iter().map(|s| (s.id, s)).collect();
    let arrangements: BTreeMap<ArrangementId, &Arrangement> =
        lib.arrangements.iter().map(|a| (a.id, a)).collect();
    let mut warned_pages = BTreeSet::new();
    for slot in &show.sets {
        let Some(set) = sets.get(&slot.set_id) else {
            continue;
        };
        let at_slot = |code| ShowWarning {
            slot_id: Some(slot.id.to_string()),
            set_id: Some(set.id.to_string()),
            set_name: Some(set.name.clone()),
            ..warning(code)
        };
        if set.entries.is_empty() {
            check.warnings.push(at_slot("empty_set"));
        }
        for e in &set.entries {
            let Some(song) = songs.get(&e.song_id) else {
                continue;
            };
            let Some(a) =
                arrangements.get(&e.arrangement_id.unwrap_or(song.default_arrangement_id))
            else {
                continue;
            };
            let at_entry = |code| ShowWarning {
                entry_id: Some(e.id.to_string()),
                song_title: Some(song.title.clone()),
                arrangement_name: Some(a.name.clone()),
                ..at_slot(code)
            };
            if a.page_ids.is_empty() {
                check.warnings.push(at_entry("empty_arrangement"));
            }
            for (i, page) in a.page_ids.iter().enumerate() {
                if drafts.contains(page) && warned_pages.insert(*page) {
                    check.warnings.push(ShowWarning {
                        page_id: Some(page.to_string()),
                        page_number: u32::try_from(i + 1).ok(),
                        ..at_entry("page_draft")
                    });
                }
            }
        }
    }
    check
}

// =============================================================================================
// Trash restore with references (used by `Library::undo`)
// =============================================================================================

/// Puts the items of `old` whose key is in `removed` back into `current` (unless present),
/// each right after the nearest item that preceded it in `old` and is in `current`, else
/// first. Returns whether anything was inserted.
fn reinsert<T: Clone, K: Ord + Copy>(
    current: &mut Vec<T>,
    old: &[T],
    removed: &BTreeSet<K>,
    key: impl Fn(&T) -> K,
) -> bool {
    let mut changed = false;
    for (i, item) in old.iter().enumerate() {
        let k = key(item);
        if !removed.contains(&k) || current.iter().any(|c| key(c) == k) {
            continue;
        }
        let at = old[..i]
            .iter()
            .rev()
            .find_map(|p| current.iter().position(|c| key(c) == key(p)))
            .map_or(0, |p| p + 1);
        current.insert(at, item.clone());
        changed = true;
    }
    changed
}

/// Restores a trash entry (delete of a song, arrangement, set or show): `before` = the deleted
/// records plus the sets/shows that lost references to them as they were, `after` = those
/// sets/shows as the delete left them. The deleted records come back with their IDs; the
/// removed set entries / show slots go back into the sets / shows as they are now (see the
/// module rules). Refusals come before the first write.
pub(crate) fn restore_deleted(
    w: &Writer<'_>,
    band: BandId,
    view: &UndoEntry,
    before: RecordSet,
    after: &RecordSet,
) -> cs_store::Result<Checked<()>> {
    let refuse = |why: String| Ok(Err(LibraryError::UndoNotPossible(why)));
    let only_references = RecordSet {
        sets: Vec::new(),
        shows: Vec::new(),
        ..after.clone()
    } == RecordSet::default();
    if !only_references {
        return refuse("this step was saved in a format this version cannot read".into());
    }
    let changed_sets: BTreeSet<SetId> = after.sets.iter().map(|s| s.id).collect();
    let changed_shows: BTreeSet<ShowId> = after.shows.iter().map(|s| s.id).collect();
    let (referring_sets, deleted_sets): (Vec<Set>, Vec<Set>) = before
        .sets
        .iter()
        .cloned()
        .partition(|s| changed_sets.contains(&s.id));
    let (referring_shows, deleted_shows): (Vec<Show>, Vec<Show>) = before
        .shows
        .iter()
        .cloned()
        .partition(|s| changed_shows.contains(&s.id));
    let deleted = RecordSet {
        sets: deleted_sets,
        shows: deleted_shows,
        ..before
    };

    let subject = subject_text(view);
    if load_current(w, band, &Keys::of(&deleted))? != RecordSet::default() {
        return refuse(format!(
            "{subject} (or a part of it) is in the library again (e.g. from an import); it \
             cannot be restored over it"
        ));
    }
    for set in &deleted.sets {
        for e in &set.entries {
            let song_ok = w.get_song(band, e.song_id)?.is_some();
            let arrangement_ok = match e.arrangement_id {
                None => true,
                Some(a) => w.get_arrangement(band, a)?.is_some(),
            };
            if !song_ok || !arrangement_ok {
                return refuse(format!(
                    "the set \"{}\" uses a song or arrangement that is no longer in the \
                     library; restore it from the trash first",
                    set.name
                ));
            }
        }
    }
    for show in &deleted.shows {
        for slot in &show.sets {
            if w.get_set(band, slot.set_id)?.is_none() {
                return refuse(format!(
                    "the show \"{}\" uses a set that is no longer in the library; restore it \
                     from the trash first",
                    show.name
                ));
            }
        }
    }

    // From here on every failure is a `StoreError` (rolled back).
    let mut changes = apply(w, band, &RecordSet::default(), &deleted)?;
    for old in &referring_sets {
        let Some(left) = after.sets.iter().find(|s| s.id == old.id) else {
            continue;
        };
        let kept: BTreeSet<SetEntryId> = left.entries.iter().map(|e| e.id).collect();
        let removed: BTreeSet<SetEntryId> = old
            .entries
            .iter()
            .map(|e| e.id)
            .filter(|id| !kept.contains(id))
            .collect();
        // A set deleted in the meantime is skipped (its own trash entry restores it).
        let Some(mut current) = w.get_set(band, old.id)? else {
            continue;
        };
        if reinsert(&mut current.entries, &old.entries, &removed, |e| e.id) {
            w.upsert_set(band, &current)?;
            changes.push((
                RecordRef::new(RecordType::Set, current.id),
                PendingChange::Upsert,
            ));
        }
    }
    for old in &referring_shows {
        let Some(left) = after.shows.iter().find(|s| s.id == old.id) else {
            continue;
        };
        let kept: BTreeSet<ShowSetEntryId> = left.sets.iter().map(|s| s.id).collect();
        let removed: BTreeSet<ShowSetEntryId> = old
            .sets
            .iter()
            .map(|s| s.id)
            .filter(|id| !kept.contains(id))
            .collect();
        let Some(mut current) = w.get_show(band, old.id)? else {
            continue;
        };
        if reinsert(&mut current.sets, &old.sets, &removed, |s| s.id) {
            w.upsert_show(band, &current)?;
            changes.push((
                RecordRef::new(RecordType::Show, current.id),
                PendingChange::Upsert,
            ));
        }
    }
    record_changes(w, band, &changes)?;
    Ok(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reinsert_anchors_on_the_preceding_item() {
        let old = [1, 2, 3, 4, 5];
        let removed = BTreeSet::from([2, 5]);
        // The set changed since: 4 moved to the front, 6 was added. 2 follows 1, 5 follows 4
        // (wherever 4 is now).
        let mut current = vec![4, 1, 3, 6];
        assert!(reinsert(&mut current, &old, &removed, |x| *x));
        assert_eq!(current, vec![4, 5, 1, 2, 3, 6]);
        // Present items are not added twice.
        assert!(!reinsert(&mut current, &old, &removed, |x| *x));
    }

    #[test]
    fn reinsert_puts_items_without_a_present_predecessor_first() {
        let old = [1, 2, 3];
        let removed = BTreeSet::from([1, 2]);
        let mut current = vec![9, 3];
        assert!(reinsert(&mut current, &old, &removed, |x| *x));
        assert_eq!(current, vec![1, 2, 9, 3]);
    }

    #[test]
    fn reordered_requires_every_item_exactly_once() {
        let items = [1, 2, 3];
        assert_eq!(reordered(&items, &[3, 1, 2], |x| *x), Some(vec![3, 1, 2]));
        assert_eq!(reordered(&items, &[3, 1], |x| *x), None);
        assert_eq!(reordered(&items, &[3, 1, 1], |x| *x), None);
        assert_eq!(reordered(&items, &[3, 1, 4], |x| *x), None);
    }

    #[test]
    fn duration_totals_count_unknown_durations_separately() {
        let mut t = DurationTotal::default();
        t.add_song(Some(200));
        t.add_song(None);
        t.add_song(Some(100));
        assert_eq!(
            t,
            DurationTotal {
                known_s: 300,
                unknown_count: 1
            }
        );
        let mut sum = t;
        sum.add(t);
        assert_eq!(sum.known_s, 600);
        assert_eq!(sum.unknown_count, 2);
    }
}
