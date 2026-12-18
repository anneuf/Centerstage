//! Library editing (M3.2c): create, change and delete songs and arrangements, change band
//! settings (M3.2e: key notation, ADR-0018), with undo, a recoverable delete and a
//! pending-change outbox for the later Git export (M4). Pages (list, drafts, fit gate) are in
//! [`crate::pages`] (M3.3a) and use the same journal.
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::song_detail`] | a song with its arrangements and **revisions** (for an edit form) |
//! | [`Library::create_song`] | new song with one empty default arrangement (name from the UI, localized) |
//! | [`Library::update_song`] | song metadata incl. the default arrangement; unknown metadata (`extra`) is kept |
//! | [`Library::song_usage`] / [`Library::arrangement_usage`] | what a delete would affect or what blocks it (for the confirmation dialog) |
//! | [`Library::delete_song`] | song with all arrangements, pages and personal content → trash |
//! | [`Library::create_arrangement`] | new empty arrangement of a song |
//! | [`Library::update_arrangement`] | rename; key/BPM overrides, notes (page order unchanged) |
//! | [`Library::duplicate_arrangement`] | copy with new IDs for the arrangement and its pages (personal content is not copied: it belongs to the member and the original pages, ADR-0007) |
//! | [`Library::delete_arrangement`] | arrangement with its pages and personal content → trash |
//! | [`Library::band_settings`] | the band's settings with their **revision** (for the settings form) |
//! | [`Library::set_band_key_notation`] | band setting `key_notation` (`english` / `german`, ADR-0018) |
//! | [`Library::rename_voice`] | name of one palette voice (ID, colour and order unchanged) |
//! | [`Library::create_band`] / [`Library::rename_band`] | a new local band / its name (M3.3h, module [`crate::bands`]) |
//! | [`Library::undo_history`] / [`Library::undo`] | undo an edit (newest first) |
//! | [`Library::deleted_items`] / [`Library::undo`] / [`Library::purge_deleted`] | trash: restore or remove for good |
//! | [`Library::pending_changes`] | records waiting for export (outbox) |
//!
//! # Rules
//!
//! - **Validation** through `cs-domain` (`Song::validate`, `Arrangement::validate`, key/BPM/time
//!   signature parsers); failures come back field by field ([`LibraryError::Invalid`],
//!   [`FieldError`]); nothing is written.
//! - **One transaction per operation** (`cs-store` writer, ADR-0010): the records, their outbox
//!   rows and the undo entry are committed together or not at all; every check runs inside the
//!   same transaction, so nothing can change in between.
//! - **No lost updates:** update and delete take the `revision` the UI loaded
//!   ([`SongDetail::revision`], [`ArrangementDetail::revision`],
//!   [`BandSettingsDetail::revision`]); a different current revision
//!   (e.g. an import changed the song meanwhile) is refused with
//!   [`LibraryError::StaleRecord`] and nothing is overwritten.
//! - **Delete is refused while the record is in use** ([`LibraryError::InUse`] with a
//!   [`Usage`]): the default arrangement of its song, or anything with an unsaved local page
//!   draft (listed in [`Usage::drafts`]); an undo that would change or remove a page with a
//!   draft is refused as well. Pages and personal content of a deleted song or arrangement go
//!   to the trash with it (named in [`Usage`] so the dialog can say so).
//! - **Set entries go with a deleted song or arrangement** (owner decision, ADR-0017, from
//!   M3.4a): the entries of the song (or choosing the arrangement) are removed from their sets
//!   in the same undoable step; [`Usage::sets`] / [`Usage::shows`] / [`Usage::set_entries`]
//!   name them for the confirmation (domain-model invariant 3: the dependents are surfaced,
//!   never removed silently). Restoring the song or arrangement from the trash puts the
//!   entries back into their sets as these are now (see [`crate::sets`]).
//! - **Undo** ([`Library::undo`]): every edit stores the affected records before and after it.
//!   An entry can be undone while the records are still exactly as the edit left them; if
//!   anything changed since (a later edit, an import) the undo is refused
//!   ([`LibraryError::UndoNotPossible`]) – undo never overwrites a newer change. The undo
//!   itself is a new change (outbox); the entry is removed. There is no redo.
//! - **Trash:** deletions are undo entries marked as trash. They are never pruned (restore with
//!   [`Library::undo`] at any time, in any order, as long as the IDs are free and the song of
//!   an arrangement exists) and are only removed by [`Library::purge_deleted`] (the UI
//!   confirms). Other undo entries are kept for the newest [`MAX_UNDO_STEPS`] per band.
//! - **Outbox:** every created, changed or deleted record (band, song, arrangement, page,
//!   personal content) gets a pending-change row in the same transaction ([`Library::pending_changes`];
//!   `cs-store` schema v3). Imports do not write the outbox (their records come from the band
//!   repository).
//! - Every call is scoped to one band; IDs of another band are "not found".

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash};
/// Voice ID type of [`Library::rename_voice`]; parse UI input with
/// [`crate::library::parse_voice_id`].
pub use cs_domain::band::VoiceId;
use cs_domain::band::{Band, BandMember, Locale, Voice};
use cs_domain::id::{
    ArrangementId, BandId, MemberId, PageId, PersonalContentId, SetId, ShowId, SongId,
};
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::page::Page;
use cs_domain::personal::PersonalContent;
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::Show;
use cs_domain::song::{Bpm, Song, TimeSignature};
use cs_domain::{ValidationError, ValidationErrorKind};
use cs_store::{
    PendingChange, Reader, RecordRef, RecordType, StoreError, StoredUndo, UndoRecord, Writer,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::library::{Library, LibraryError};

/// Undo entries kept per band (newest first), not counting the trash.
pub const MAX_UNDO_STEPS: usize = 100;

// =============================================================================================
// Public types
// =============================================================================================

/// How a key typed by the musician is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyInputNotation {
    /// `B` = B natural, `Bb` = B flat.
    #[default]
    English,
    /// `H` = B natural, `B` = B flat (German/legacy notation).
    German,
}

impl From<KeyInputNotation> for KeyNotation {
    fn from(n: KeyInputNotation) -> Self {
        match n {
            KeyInputNotation::English => KeyNotation::English,
            KeyInputNotation::German => KeyNotation::German,
        }
    }
}

/// Song metadata from an edit form (create and update). `None` = unknown. Key, BPM and time
/// signature are text as typed (`"F#m"`, `"92.5"`, `"6/8"`); blank text counts as unknown.
/// Other texts are stored as given (send `null` for "unknown").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SongInput {
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    /// Seconds, 1–7200.
    #[serde(default)]
    pub duration_s: Option<u32>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub key_notation: KeyInputNotation,
    /// 20–400, at most two decimals, decimal point (`92.5`).
    #[serde(default)]
    pub bpm: Option<String>,
    #[serde(default)]
    pub time_signature: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Update only: the song's default arrangement (one of its own); `None` keeps it. Must be
    /// `None` when creating a song.
    #[serde(default)]
    pub default_arrangement_id: Option<String>,
}

/// Arrangement metadata from an edit form (create and update). The page order is not part of
/// it (page editor, M3.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArrangementInput {
    pub name: String,
    #[serde(default)]
    pub key_override: Option<String>,
    #[serde(default)]
    pub key_notation: KeyInputNotation,
    #[serde(default)]
    pub bpm_override: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// A song as shown in the edit form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongDetail {
    pub id: String,
    /// Pass back to [`Library::update_song`] / [`Library::delete_song`].
    pub revision: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration_s: Option<u32>,
    /// Canonical key text (`F#m`).
    pub key: Option<String>,
    /// Tempo text (`92.5`).
    pub bpm: Option<String>,
    pub time_signature: Option<String>,
    pub tags: Vec<String>,
    pub notes: Option<String>,
    /// Unknown metadata from other apps (read-only, kept on update).
    pub extra: BTreeMap<String, String>,
    pub default_arrangement_id: String,
    /// Default arrangement first, then by ID (creation order).
    pub arrangements: Vec<ArrangementDetail>,
}

/// An arrangement as shown in the song's edit form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrangementDetail {
    pub id: String,
    pub song_id: String,
    /// Pass back to [`Library::update_arrangement`] / [`Library::delete_arrangement`].
    pub revision: String,
    pub name: String,
    pub page_count: usize,
    pub key_override: Option<String>,
    pub bpm_override: Option<String>,
    pub notes: Option<String>,
    pub is_default: bool,
}

/// The band settings as shown in the settings form (ADR-0018).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BandSettingsDetail {
    pub band_id: String,
    /// Pass back to [`Library::set_band_key_notation`] (covers the whole band record).
    pub revision: String,
    pub name: String,
    pub locale: Locale,
    /// `"english"` / `"german"`.
    pub key_notation: KeyNotation,
    /// The band's voice palette in order: `[{ id, name, color: "#RRGGBB" }]`, the shape of the
    /// `Voice` contract type the renderer and editor take.
    pub voice_palette: Vec<Voice>,
}

/// The result of an edit and the undo entry it created (`None` if nothing changed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edited<T> {
    pub value: T,
    pub undo: Option<UndoEntry>,
}

/// What an undo entry did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EditAction {
    CreateSong,
    UpdateSong,
    DeleteSong,
    CreateArrangement,
    UpdateArrangement,
    DuplicateArrangement,
    DeleteArrangement,
    /// A band setting changed (M3.2e: key notation).
    UpdateBandSettings,
    /// A page was added to an arrangement (M3.3a: empty page, or a new page from a draft).
    CreatePage,
    /// A page was copied (library version) right after itself.
    DuplicatePage,
    /// A page was removed from its arrangement (trash).
    DeletePage,
    /// The page order of an arrangement changed.
    ReorderPages,
    /// A finished page draft became the library version (fit gate passed, ADR-0013).
    UpdatePage,
    /// Pages from a text or ChordPro import were added (M3.3d; the fitting pages – draft-only
    /// pages are not part of the step). `page_id`/`page_number`: the first added page.
    ImportText,
    /// A band was created in the app (M3.3h, [`Library::create_band`]). Undo deletes the band
    /// again, only while it is still empty ([`crate::bands`]).
    CreateBand,
    /// Sets and shows (M3.4a, [`crate::sets`]).
    CreateSet,
    /// A set was renamed.
    UpdateSet,
    DuplicateSet,
    /// A set went to the trash (its slots in shows were removed in the same step).
    DeleteSet,
    /// A song was added to a set (`song_*`: the entry's song).
    AddSetEntry,
    RemoveSetEntry,
    ReorderSetEntries,
    /// Arrangement, overrides or note of a set entry changed.
    UpdateSetEntry,
    CreateShow,
    /// Show metadata (name, date, venue, notes) changed.
    UpdateShow,
    DuplicateShow,
    /// A show went to the trash.
    DeleteShow,
    /// A set was added to a show (`set_*`: that set).
    AddShowSet,
    RemoveShowSet,
    ReorderShowSets,
    /// The label of a set slot in a show changed.
    UpdateShowSet,
    /// A PDF was added to the band's assets (M3.5a, [`crate::pdfs`]; `asset_*`: the PDF).
    /// Undo removes the asset record (never the file) while nothing uses the PDF.
    AddPdf,
    /// Pages showing PDF pages were added to an arrangement (M3.5a; `page_*`: the first one,
    /// `asset_*`: the PDF).
    AddPdfPages,
    /// Band pages were switched from one PDF to another (M3.5a; `asset_*`: the old PDF).
    ReplacePdf,
    /// One personal content item was moved from one PDF to another (M3.5b,
    /// [`crate::personal_pdfs`]; `song_*`/`arrangement_*`: its arrangement, `asset_*`: the old
    /// PDF).
    MovePersonalPdf,
    /// An image was added to the band's assets (M3.6a, [`crate::images`]; `asset_*`: the
    /// image). Undo removes the asset record (never the file) while nothing uses the image.
    AddImage,
    /// A band member was added (M3.9a, [`crate::members`]; `member_*`: the member).
    CreateMember,
    /// Name, instruments, role or `active` of a member changed.
    UpdateMember,
    /// A member went to the trash together with all their personal content.
    DeleteMember,
    /// Personal content was created (M3.9a, [`crate::personal`]: new item, "make my own
    /// version", or a finished draft-only item; `member_*`, `song_*`/`arrangement_*`,
    /// `page_*` for page-scoped items).
    CreatePersonalContent,
    /// A finished personal content draft became the library version.
    UpdatePersonalContent,
    /// Personal content went to the trash.
    DeletePersonalContent,
    /// Personal content was given another target (reassigned to a page, or page ↔ song-wide).
    RetargetPersonalContent,
    /// PDF pages were assigned to a range of stage pages as page-scoped PDF views (one step
    /// for all of them; `asset_*`: the PDF, `page_*`: the first stage page of the range).
    AssignPdf,
}

impl EditAction {
    const ALL: [Self; 44] = [
        Self::CreateSong,
        Self::UpdateSong,
        Self::DeleteSong,
        Self::CreateArrangement,
        Self::UpdateArrangement,
        Self::DuplicateArrangement,
        Self::DeleteArrangement,
        Self::UpdateBandSettings,
        Self::CreatePage,
        Self::DuplicatePage,
        Self::DeletePage,
        Self::ReorderPages,
        Self::UpdatePage,
        Self::ImportText,
        Self::CreateBand,
        Self::CreateSet,
        Self::UpdateSet,
        Self::DuplicateSet,
        Self::DeleteSet,
        Self::AddSetEntry,
        Self::RemoveSetEntry,
        Self::ReorderSetEntries,
        Self::UpdateSetEntry,
        Self::CreateShow,
        Self::UpdateShow,
        Self::DuplicateShow,
        Self::DeleteShow,
        Self::AddShowSet,
        Self::RemoveShowSet,
        Self::ReorderShowSets,
        Self::UpdateShowSet,
        Self::AddPdf,
        Self::AddPdfPages,
        Self::ReplacePdf,
        Self::MovePersonalPdf,
        Self::AddImage,
        Self::CreateMember,
        Self::UpdateMember,
        Self::DeleteMember,
        Self::CreatePersonalContent,
        Self::UpdatePersonalContent,
        Self::DeletePersonalContent,
        Self::RetargetPersonalContent,
        Self::AssignPdf,
    ];

    /// Stored and serialized name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CreateSong => "create_song",
            Self::UpdateSong => "update_song",
            Self::DeleteSong => "delete_song",
            Self::CreateArrangement => "create_arrangement",
            Self::UpdateArrangement => "update_arrangement",
            Self::DuplicateArrangement => "duplicate_arrangement",
            Self::DeleteArrangement => "delete_arrangement",
            Self::UpdateBandSettings => "update_band_settings",
            Self::CreatePage => "create_page",
            Self::DuplicatePage => "duplicate_page",
            Self::DeletePage => "delete_page",
            Self::ReorderPages => "reorder_pages",
            Self::UpdatePage => "update_page",
            Self::ImportText => "import_text",
            Self::CreateBand => "create_band",
            Self::CreateSet => "create_set",
            Self::UpdateSet => "update_set",
            Self::DuplicateSet => "duplicate_set",
            Self::DeleteSet => "delete_set",
            Self::AddSetEntry => "add_set_entry",
            Self::RemoveSetEntry => "remove_set_entry",
            Self::ReorderSetEntries => "reorder_set_entries",
            Self::UpdateSetEntry => "update_set_entry",
            Self::CreateShow => "create_show",
            Self::UpdateShow => "update_show",
            Self::DuplicateShow => "duplicate_show",
            Self::DeleteShow => "delete_show",
            Self::AddShowSet => "add_show_set",
            Self::RemoveShowSet => "remove_show_set",
            Self::ReorderShowSets => "reorder_show_sets",
            Self::UpdateShowSet => "update_show_set",
            Self::AddPdf => "add_pdf",
            Self::AddPdfPages => "add_pdf_pages",
            Self::ReplacePdf => "replace_pdf",
            Self::MovePersonalPdf => "move_personal_pdf",
            Self::AddImage => "add_image",
            Self::CreateMember => "create_member",
            Self::UpdateMember => "update_member",
            Self::DeleteMember => "delete_member",
            Self::CreatePersonalContent => "create_personal_content",
            Self::UpdatePersonalContent => "update_personal_content",
            Self::DeletePersonalContent => "delete_personal_content",
            Self::RetargetPersonalContent => "retarget_personal_content",
            Self::AssignPdf => "assign_pdf",
        }
    }

    /// A deletion (kept in the trash until purged).
    #[must_use]
    pub fn is_deletion(self) -> bool {
        matches!(
            self,
            Self::DeleteSong
                | Self::DeleteArrangement
                | Self::DeletePage
                | Self::DeleteSet
                | Self::DeleteShow
                | Self::DeleteMember
                | Self::DeletePersonalContent
        )
    }

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }
}

/// One undoable edit (or one trash item), for "Undo …" and the trash list. The UI builds the
/// localized text from `action` and the names (as they were at the time of the edit).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoEntry {
    /// Pass to [`Library::undo`] / [`Library::purge_deleted`].
    pub id: i64,
    pub action: EditAction,
    /// Set for song and arrangement actions; `None` for band settings.
    pub song_id: Option<String>,
    pub song_title: Option<String>,
    /// Set for arrangement actions.
    pub arrangement_id: Option<String>,
    pub arrangement_name: Option<String>,
    /// Set for band settings actions (the band name at the time of the edit).
    pub band_name: Option<String>,
    /// Set for page actions (M3.3a): the page and its number (1-based) at the time of the
    /// edit (for a reorder: `None`).
    pub page_id: Option<String>,
    pub page_number: Option<u32>,
    /// Set for set actions and for show actions naming a set (M3.4a): the set and its name at
    /// the time of the edit.
    pub set_id: Option<String>,
    pub set_name: Option<String>,
    /// Set for show actions (M3.4a).
    pub show_id: Option<String>,
    pub show_name: Option<String>,
    /// Set for PDF actions (M3.5a): the PDF's hash and file name (for `replace_pdf` the PDF
    /// that was replaced).
    pub asset_hash: Option<String>,
    pub asset_name: Option<String>,
    /// Set for member and personal content actions (M3.9a): the member and their name at
    /// the time of the edit.
    pub member_id: Option<String>,
    pub member_name: Option<String>,
    /// When the edit was made (UTC ms).
    pub at_ms: i64,
}

/// A set or show named in a [`Usage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedRef {
    pub id: String,
    pub name: String,
}

/// A local page draft named in a [`Usage`] (finish or discard it before deleting).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftRef {
    pub page_id: String,
    pub arrangement_id: String,
    /// `None` if the arrangement is not in the library (any more).
    pub arrangement_name: Option<String>,
    /// Page number (1-based); `None` if the page is not in the library.
    pub page_number: Option<u32>,
    /// Last autosave (UTC ms).
    pub saved_at_ms: i64,
}

/// What deleting a song, an arrangement or a page would affect, and what blocks it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// Sets using the song (any arrangement) or this arrangement explicitly. Does **not**
    /// block (owner decision, ADR-0017, from M3.4a): the delete removes those set entries in
    /// the same undoable step; the UI lists the sets and shows for the confirmation.
    pub sets: Vec<NamedRef>,
    /// Shows containing one of those sets (for the confirmation).
    pub shows: Vec<NamedRef>,
    /// Set entries the delete removes (counted over all `sets`; a song can be in a set
    /// several times). Omitted from the JSON when 0 (like `drafts`).
    #[serde(skip_serializing_if = "is_zero")]
    pub set_entries: usize,
    /// The arrangement is its song's default arrangement. **Blocks** (choose another default
    /// first).
    pub is_default_arrangement: bool,
    /// Unsaved local page drafts in the song/arrangement/page. **Blocks** (never lose edits).
    pub page_drafts: usize,
    /// The drafts counted in `page_drafts` (M3.3a), ordered by arrangement and page number
    /// (pages not in the library last). Omitted from the JSON when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub drafts: Vec<DraftRef>,
    /// Arrangements that go to the trash with it.
    pub arrangements: usize,
    /// Pages that go to the trash with it.
    pub pages: usize,
    /// Personal content (of any member) that goes to the trash with it.
    pub personal_contents: usize,
    /// Unsaved local personal content drafts (M3.9a) in the song/arrangement, or of the
    /// member / item being deleted. **Blocks** (never lose edits). Omitted when 0.
    #[serde(skip_serializing_if = "is_zero")]
    pub personal_drafts: usize,
    /// The member being deleted is this device's own band account (M3.9a). **Blocks**.
    /// Omitted when `false`.
    #[serde(skip_serializing_if = "is_false")]
    pub device_account: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's `skip_serializing_if` passes a reference
fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's `skip_serializing_if` passes a reference
fn is_false(b: &bool) -> bool {
    !*b
}

impl Usage {
    /// Whether a delete is refused.
    #[must_use]
    pub fn blocks_delete(&self) -> bool {
        self.is_default_arrangement
            || self.page_drafts > 0
            || self.personal_drafts > 0
            || self.device_account
    }
}

/// One field of an edit input that failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldError {
    /// Input field (camelCase as in [`SongInput`] / [`ArrangementInput`], list items as
    /// `tags[2]`).
    pub field: String,
    /// `empty`, `too_long`, `out_of_range`, `duplicate`, `unparsable`, `not_allowed` or
    /// `invalid` (for the UI's translation).
    pub code: &'static str,
    /// English detail.
    pub problem: String,
}

/// A record waiting for export (outbox row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRecord {
    /// Order of the changes (higher = later; never reused).
    pub seq: i64,
    /// `song`, `arrangement`, `page`, `personal_content`, …
    pub record_type: &'static str,
    pub record_id: String,
    /// `upsert` or `delete`.
    pub change: &'static str,
    pub changed_at_ms: i64,
}

// =============================================================================================
// Library methods
// =============================================================================================

/// Inner result of a write closure: `Err` = refused before anything was written.
///
/// Rule for every closure below: a refusal (`Ok(Err(..))`) is only returned **before** the
/// first write of the transaction, because returning `Ok` commits. Failures after the first
/// write are `StoreError`s, which roll the transaction back.
pub(crate) type Checked<T> = Result<T, LibraryError>;

impl Library {
    /// A song of `band` with its arrangements and revisions.
    pub fn song_detail(&self, band: BandId, song: SongId) -> Result<SongDetail, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_song(r, band, song)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(song_detail(r, band, &current)?))
            })
            .map_err(read_error)?
    }

    /// Creates a song from `input` with one empty default arrangement called
    /// `arrangement_name` (the UI's localized "Standard").
    pub fn create_song(
        &self,
        band: BandId,
        input: &SongInput,
        arrangement_name: &str,
    ) -> Result<Edited<SongDetail>, LibraryError> {
        let song_id = SongId::new_v7();
        let arrangement_id = ArrangementId::new_v7();
        let mut errors = Vec::new();
        if input.default_arrangement_id.is_some() {
            errors.push(FieldError {
                field: "defaultArrangementId".into(),
                code: "not_allowed",
                problem: "a new song gets its default arrangement automatically".into(),
            });
        }
        let song = build_song(
            song_id,
            band,
            input,
            arrangement_id,
            BTreeMap::new(),
            &mut errors,
        );
        let arrangement = Arrangement {
            id: arrangement_id,
            band_id: band,
            song_id,
            name: arrangement_name.to_owned(),
            page_ids: Vec::new(),
            key_override: None,
            bpm_override: None,
            notes: None,
        };
        if let Err(errs) = arrangement.validate() {
            errors.extend(errs.iter().map(|e| FieldError {
                field: "arrangementName".into(),
                ..field_error(e)
            }));
        }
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
                    EditAction::CreateSong,
                    &Subject::song(&song),
                    RecordSet::default(),
                    RecordSet {
                        songs: vec![song.clone()],
                        arrangements: vec![arrangement],
                        ..RecordSet::default()
                    },
                )?;
                Ok(Ok(Edited {
                    value: song_detail(w, band, &song)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Replaces the metadata of `song` with `input` if its current revision is
    /// `expected_revision` ([`LibraryError::StaleRecord`] otherwise). Unknown metadata
    /// (`extra`) is kept. No change → no undo entry.
    pub fn update_song(
        &self,
        band: BandId,
        song: SongId,
        expected_revision: &str,
        input: &SongInput,
    ) -> Result<Edited<SongDetail>, LibraryError> {
        let input = input.clone();
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_song(w, band, song)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "song")? {
                    return Ok(Err(e));
                }
                let mut errors = Vec::new();
                let default = match input.default_arrangement_id.as_deref() {
                    None => current.default_arrangement_id,
                    Some(text) => {
                        let own = w.list_song_arrangement_ids(band, song)?;
                        match text.parse::<ArrangementId>() {
                            Ok(id) if own.contains(&id) => id,
                            _ => {
                                errors.push(FieldError {
                                    field: "defaultArrangementId".into(),
                                    code: "invalid",
                                    problem: "not an arrangement of this song".into(),
                                });
                                current.default_arrangement_id
                            }
                        }
                    }
                };
                let updated = build_song(
                    song,
                    band,
                    &input,
                    default,
                    current.extra.clone(),
                    &mut errors,
                );
                if !errors.is_empty() {
                    return Ok(Err(LibraryError::Invalid(errors)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::UpdateSong,
                    &Subject::song(&updated),
                    RecordSet::songs(vec![current]),
                    RecordSet::songs(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: song_detail(w, band, &updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// What deleting `song` would affect and whether it is blocked.
    pub fn song_usage(&self, band: BandId, song: SongId) -> Result<Usage, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_song(r, band, song)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(song_usage(r, band, &current)?))
            })
            .map_err(read_error)?
    }

    /// Moves `song` with its arrangements, pages and personal content to the trash (undo
    /// entry). Set entries of the song are removed in the same step (owner decision,
    /// ADR-0017; [`Library::song_usage`] lists the sets and shows for the confirmation);
    /// restoring the song puts them back ([`Library::undo`]). Refused with
    /// [`LibraryError::InUse`] while a page draft exists; [`LibraryError::StaleRecord`] if
    /// it changed since `expected_revision`.
    pub fn delete_song(
        &self,
        band: BandId,
        song: SongId,
        expected_revision: &str,
    ) -> Result<UndoEntry, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_song(w, band, song)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "song")? {
                    return Ok(Err(e));
                }
                let usage = song_usage(w, band, &current)?;
                if usage.blocks_delete() {
                    return Ok(Err(in_use(
                        &format!("the song \"{}\"", current.title),
                        usage,
                    )));
                }
                let mut before = song_subtree(w, band, &current)?;
                let (sets_before, sets_after) = sets_without(w, band, |e| e.song_id == song)?;
                before.sets = sets_before;
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DeleteSong,
                    &Subject::song(&current),
                    before,
                    RecordSet::sets(sets_after),
                )?;
                Ok(undo.ok_or_else(nothing_written))
            })
            .map_err(edit_error)?
    }

    /// Creates an empty arrangement of `song` from `input`.
    pub fn create_arrangement(
        &self,
        band: BandId,
        song: SongId,
        input: &ArrangementInput,
    ) -> Result<Edited<ArrangementDetail>, LibraryError> {
        let mut errors = Vec::new();
        let arrangement = build_arrangement(
            ArrangementId::new_v7(),
            band,
            song,
            Vec::new(),
            input,
            &mut errors,
        );
        if !errors.is_empty() {
            return Err(LibraryError::Invalid(errors));
        }
        self.store
            .write(move |w| {
                let owner = match load_song(w, band, song)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::CreateArrangement,
                    &Subject::arrangement(&owner, &arrangement),
                    RecordSet::default(),
                    RecordSet::arrangements(vec![arrangement.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: arrangement_detail(&owner, &arrangement)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Replaces name, overrides and notes of `arrangement` with `input` if its current
    /// revision is `expected_revision`. The page order stays. No change → no undo entry.
    pub fn update_arrangement(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        expected_revision: &str,
        input: &ArrangementInput,
    ) -> Result<Edited<ArrangementDetail>, LibraryError> {
        let input = input.clone();
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let (owner, current) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "arrangement")? {
                    return Ok(Err(e));
                }
                let mut errors = Vec::new();
                let updated = build_arrangement(
                    current.id,
                    band,
                    current.song_id,
                    current.page_ids.clone(),
                    &input,
                    &mut errors,
                );
                if !errors.is_empty() {
                    return Ok(Err(LibraryError::Invalid(errors)));
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::UpdateArrangement,
                    &Subject::arrangement(&owner, &updated),
                    RecordSet::arrangements(vec![current]),
                    RecordSet::arrangements(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: arrangement_detail(&owner, &updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Copies `arrangement` (overrides, notes and every page, with new IDs) as a new
    /// arrangement of the same song called `name`. Personal content is not copied.
    pub fn duplicate_arrangement(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        name: &str,
    ) -> Result<Edited<ArrangementDetail>, LibraryError> {
        let name = name.to_owned();
        self.store
            .write(move |w| {
                let (owner, source) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                let copy_id = ArrangementId::new_v7();
                let mut pages = Vec::with_capacity(source.page_ids.len());
                for page_id in &source.page_ids {
                    let page = w.get_page(band, *page_id)?.ok_or_else(|| {
                        StoreError::NotFound(RecordRef::new(RecordType::Page, page_id))
                    })?;
                    pages.push(Page {
                        id: PageId::new_v7(),
                        arrangement_id: copy_id,
                        ..page
                    });
                }
                let copy = Arrangement {
                    id: copy_id,
                    name: name.clone(),
                    page_ids: pages.iter().map(|p| p.id).collect(),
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
                    EditAction::DuplicateArrangement,
                    &Subject::arrangement(&owner, &copy),
                    RecordSet::default(),
                    RecordSet {
                        arrangements: vec![copy.clone()],
                        pages,
                        ..RecordSet::default()
                    },
                )?;
                Ok(Ok(Edited {
                    value: arrangement_detail(&owner, &copy)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// What deleting `arrangement` would affect and whether it is blocked.
    pub fn arrangement_usage(
        &self,
        band: BandId,
        arrangement: ArrangementId,
    ) -> Result<Usage, LibraryError> {
        self.store
            .read(|r| {
                let (owner, current) = match load_arrangement(r, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(arrangement_usage(r, band, &owner, &current)?))
            })
            .map_err(read_error)?
    }

    /// Moves `arrangement` with its pages and personal content to the trash (undo entry).
    /// Set entries choosing it are removed in the same step (like [`Library::delete_song`]).
    /// Refused with [`LibraryError::InUse`] for the song's default arrangement or while a
    /// page draft exists; [`LibraryError::StaleRecord`] if it changed since
    /// `expected_revision`.
    pub fn delete_arrangement(
        &self,
        band: BandId,
        arrangement: ArrangementId,
        expected_revision: &str,
    ) -> Result<UndoEntry, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let (owner, current) = match load_arrangement(w, band, arrangement)? {
                    Ok(v) => v,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "arrangement")? {
                    return Ok(Err(e));
                }
                let usage = arrangement_usage(w, band, &owner, &current)?;
                if usage.blocks_delete() {
                    return Ok(Err(in_use(
                        &format!("the arrangement \"{}\"", current.name),
                        usage,
                    )));
                }
                let mut before = arrangement_subtree(w, band, &current)?;
                let (sets_before, sets_after) =
                    sets_without(w, band, |e| e.arrangement_id == Some(arrangement))?;
                before.sets = sets_before;
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::DeleteArrangement,
                    &Subject::arrangement(&owner, &current),
                    before,
                    RecordSet::sets(sets_after),
                )?;
                Ok(undo.ok_or_else(nothing_written))
            })
            .map_err(edit_error)?
    }

    /// The settings of `band` with the revision for [`Library::set_band_key_notation`].
    pub fn band_settings(&self, band: BandId) -> Result<BandSettingsDetail, LibraryError> {
        self.store
            .read(|r| {
                let current = match load_band(r, band)? {
                    Ok(b) => b,
                    Err(e) => return Ok(Err(e)),
                };
                Ok(Ok(band_settings_detail(&current)?))
            })
            .map_err(read_error)?
    }

    /// Sets the band setting `key_notation` (ADR-0018) if the band record's current revision
    /// is `expected_revision` ([`LibraryError::StaleRecord`] otherwise). A band edit: outbox
    /// row for the band record and an undo entry; no change → no undo entry.
    pub fn set_band_key_notation(
        &self,
        band: BandId,
        expected_revision: &str,
        notation: KeyNotation,
    ) -> Result<Edited<BandSettingsDetail>, LibraryError> {
        let expected = expected_revision.to_owned();
        self.store
            .write(move |w| {
                let current = match load_band(w, band)? {
                    Ok(b) => b,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "band")? {
                    return Ok(Err(e));
                }
                let mut updated = current.clone();
                updated.settings.key_notation = notation;
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::UpdateBandSettings,
                    &Subject::band(&updated),
                    RecordSet::bands(vec![current]),
                    RecordSet::bands(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: band_settings_detail(&updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Renames the voice `voice` of the band palette to `name` (trimmed) if the band record's
    /// current revision is `expected_revision` ([`LibraryError::StaleRecord`] otherwise). Only
    /// the name changes: voice IDs (which pages refer to), colours and the palette order stay.
    /// Errors: a name the domain rules refuse (`Band::validate`: blank) →
    /// [`LibraryError::Invalid`] with field `name`; a voice not in the palette →
    /// [`LibraryError::NotFound`]. A band edit like [`Library::set_band_key_notation`] (outbox
    /// row, undo entry `update_band_settings`); the same name → no undo entry.
    pub fn rename_voice(
        &self,
        band: BandId,
        expected_revision: &str,
        voice: &VoiceId,
        name: &str,
    ) -> Result<Edited<BandSettingsDetail>, LibraryError> {
        let expected = expected_revision.to_owned();
        let voice = voice.clone();
        let name = name.trim().to_owned();
        self.store
            .write(move |w| {
                let current = match load_band(w, band)? {
                    Ok(b) => b,
                    Err(e) => return Ok(Err(e)),
                };
                if let Err(e) = check_revision(&current, &expected, "band")? {
                    return Ok(Err(e));
                }
                let mut updated = current.clone();
                let Some(index) = updated
                    .settings
                    .voice_palette
                    .iter()
                    .position(|v| v.id == voice)
                else {
                    return Ok(Err(LibraryError::NotFound(format!(
                        "voice {voice} is not in this band's palette"
                    ))));
                };
                updated.settings.voice_palette[index].name = name;
                // Domain rules for this voice's name only; other (imported) palette problems
                // are not this edit's concern.
                let path = format!("band.settings.voice_palette[{index}].name");
                if let Err(errs) = updated.validate() {
                    let errors: Vec<FieldError> = errs
                        .iter()
                        .filter(|e| e.path == path)
                        .map(|e| FieldError {
                            field: "name".into(),
                            ..field_error(e)
                        })
                        .collect();
                    if !errors.is_empty() {
                        return Ok(Err(LibraryError::Invalid(errors)));
                    }
                }
                let undo = commit_edit(
                    w,
                    band,
                    EditAction::UpdateBandSettings,
                    &Subject::band(&updated),
                    RecordSet::bands(vec![current]),
                    RecordSet::bands(vec![updated.clone()]),
                )?;
                Ok(Ok(Edited {
                    value: band_settings_detail(&updated)?,
                    undo,
                }))
            })
            .map_err(edit_error)?
    }

    /// Undo entries of `band` (trash included), newest first, at most `limit`. "Undo" in the
    /// UI is the first one.
    pub fn undo_history(&self, band: BandId, limit: usize) -> Result<Vec<UndoEntry>, LibraryError> {
        self.list_entries(band, false, limit)
    }

    /// The trash of `band`: deleted songs, arrangements, pages, sets, shows, members and
    /// personal content, newest first.
    /// Restore one with
    /// [`Library::undo`].
    pub fn deleted_items(&self, band: BandId) -> Result<Vec<UndoEntry>, LibraryError> {
        self.list_entries(band, true, usize::MAX)
    }

    fn list_entries(
        &self,
        band: BandId,
        trash_only: bool,
        limit: usize,
    ) -> Result<Vec<UndoEntry>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let entries = r
                    .list_undo(band, trash_only, limit)?
                    .iter()
                    .map(undo_entry)
                    .collect::<cs_store::Result<Vec<_>>>()?;
                Ok(Ok(entries))
            })
            .map_err(read_error)?
    }

    /// Undoes entry `entry` of `band`: restores the records as they were before the edit
    /// (a deleted song or arrangement comes back with the same IDs). Refused with
    /// [`LibraryError::UndoNotPossible`] if the records changed after the edit, restoring
    /// them would break a reference, or it would change or remove a page that has a local
    /// draft (finish or discard the draft first); nothing is written then and the entry
    /// stays.
    ///
    /// A deleted **page** (trash, M3.3a) is restored into its arrangement as the arrangement
    /// is now (other page edits since the delete are kept), at its old position or at the end
    /// if the arrangement has fewer pages now; refused while the arrangement is not in the
    /// library or the page ID is taken.
    pub fn undo(&self, band: BandId, entry: i64) -> Result<UndoEntry, LibraryError> {
        self.store
            .write(move |w| {
                let stored = match load_entry(w, band, entry)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                let view = undo_entry(&stored)?;
                let (Ok(before), Ok(after)) = (
                    serde_json::from_str::<RecordSet>(&stored.record.before),
                    serde_json::from_str::<RecordSet>(&stored.record.after),
                ) else {
                    return Ok(Err(LibraryError::UndoNotPossible(
                        "this step was saved in a format this version cannot read".into(),
                    )));
                };
                if view.action == EditAction::CreateBand {
                    // Removes the band itself: only while it is still empty.
                    return crate::bands::undo_create_band(w, band, entry, &view, &after);
                }
                if matches!(view.action, EditAction::AddPdf | EditAction::AddImage)
                    && let Err(e) = crate::pdfs::check_asset_unused(w, band, entry, &after)?
                {
                    return Ok(Err(e));
                }
                // Personal content (M3.9a): never change an item with a local draft, and only
                // restore items whose member and arrangement are there.
                if let Err(e) = crate::personal::check_undo_personal(w, band, &before, &after)? {
                    return Ok(Err(e));
                }
                if view.action == EditAction::DeletePage {
                    // A page in the trash goes back into its arrangement as it is now.
                    return Ok(match crate::pages::restore_page(w, band, &before)? {
                        Ok(()) => {
                            w.remove_undo(band, entry)?;
                            Ok(view)
                        }
                        Err(e) => Err(e),
                    });
                }
                if matches!(
                    view.action,
                    EditAction::DeleteSong
                        | EditAction::DeleteArrangement
                        | EditAction::DeleteSet
                        | EditAction::DeleteShow
                ) {
                    // Trash: the records come back, the references removed with them go back
                    // into their sets/shows as these are now (M3.4a).
                    return Ok(
                        match crate::sets::restore_deleted(w, band, &view, before, &after)? {
                            Ok(()) => {
                                w.remove_undo(band, entry)?;
                                Ok(view)
                            }
                            Err(e) => Err(e),
                        },
                    );
                }
                if let Err(e) = crate::pages::check_no_draft_changes(w, band, &before, &after)? {
                    return Ok(Err(e));
                }
                let keys = Keys::of(&before).union(Keys::of(&after));
                if load_current(w, band, &keys)? != after.clone().sorted() {
                    return Ok(Err(LibraryError::UndoNotPossible(format!(
                        "{} was changed after this step (by a later edit or an import); \
                         undo the later steps first",
                        subject_text(&view)
                    ))));
                }
                // From here on every failure is a `StoreError` (rolled back).
                let changes = apply(w, band, &after, &before)?;
                record_changes(w, band, &changes)?;
                w.remove_undo(band, entry)?;
                Ok(Ok(view))
            })
            .map_err(undo_error)?
    }

    /// Removes a trash item for good (its records cannot be restored afterwards; the UI
    /// confirms). Other undo entries are refused.
    pub fn purge_deleted(&self, band: BandId, entry: i64) -> Result<(), LibraryError> {
        self.store
            .write(move |w| {
                let stored = match load_entry(w, band, entry)? {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(e)),
                };
                if !stored.record.trash {
                    return Ok(Err(LibraryError::InvalidArgument(
                        "only deleted songs, arrangements, pages, sets, shows, members and personal \
                         content can be removed for good"
                            .into(),
                    )));
                }
                w.remove_undo(band, entry)?;
                Ok(Ok(()))
            })
            .map_err(edit_error)?
    }

    /// Records of `band` changed locally and not yet exported (outbox), oldest first.
    pub fn pending_changes(&self, band: BandId) -> Result<Vec<PendingRecord>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                Ok(Ok(r
                    .list_pending_changes(band)?
                    .into_iter()
                    .map(|row| PendingRecord {
                        seq: row.seq,
                        record_type: record_type_name(row.record.kind),
                        record_id: row.record.id,
                        change: match row.change {
                            PendingChange::Upsert => "upsert",
                            PendingChange::Delete => "delete",
                        },
                        changed_at_ms: row.changed_at_ms,
                    })
                    .collect()))
            })
            .map_err(read_error)?
    }
}

// =============================================================================================
// Loading and checks
// =============================================================================================

pub(crate) fn load_band(r: &Reader<'_>, band: BandId) -> cs_store::Result<Checked<Band>> {
    Ok(r.get_band(band)?.ok_or(LibraryError::UnknownBand(band)))
}

pub(crate) fn band_settings_detail(band: &Band) -> cs_store::Result<BandSettingsDetail> {
    Ok(BandSettingsDetail {
        band_id: band.id.to_string(),
        revision: revision(band)?,
        name: band.name.clone(),
        locale: band.settings.locale,
        key_notation: band.settings.key_notation,
        voice_palette: band.settings.voice_palette.clone(),
    })
}

pub(crate) fn load_song(
    r: &Reader<'_>,
    band: BandId,
    song: SongId,
) -> cs_store::Result<Checked<Song>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    Ok(r.get_song(band, song)?
        .ok_or_else(|| LibraryError::NotFound(format!("song {song} is not in this band"))))
}

/// An arrangement with its song.
pub(crate) fn load_arrangement(
    r: &Reader<'_>,
    band: BandId,
    arrangement: ArrangementId,
) -> cs_store::Result<Checked<(Song, Arrangement)>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    let Some(current) = r.get_arrangement(band, arrangement)? else {
        return Ok(Err(LibraryError::NotFound(format!(
            "arrangement {arrangement} is not in this band"
        ))));
    };
    let owner = r
        .get_song(band, current.song_id)?
        .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Song, current.song_id)))?;
    Ok(Ok((owner, current)))
}

fn load_entry(r: &Reader<'_>, band: BandId, entry: i64) -> cs_store::Result<Checked<StoredUndo>> {
    if r.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    Ok(r.get_undo(band, entry)?
        .ok_or_else(|| LibraryError::NotFound(format!("undo entry {entry} is not in this band"))))
}

/// Revision of a record: SHA-256 of its JSON (changes with every field).
pub(crate) fn revision<T: Serialize>(record: &T) -> cs_store::Result<String> {
    let bytes = serde_json::to_vec(record).map_err(|e| StoreError::Codec {
        table: "revision",
        column: "record",
        detail: e.to_string(),
    })?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

pub(crate) fn check_revision<T: Serialize>(
    current: &T,
    expected: &str,
    what: &str,
) -> cs_store::Result<Checked<()>> {
    Ok(if revision(current)? == expected {
        Ok(())
    } else {
        Err(LibraryError::StaleRecord(format!(
            "the {what} was changed since it was loaded; load it again"
        )))
    })
}

fn song_detail(r: &Reader<'_>, band: BandId, song: &Song) -> cs_store::Result<SongDetail> {
    let mut arrangements = Vec::new();
    for id in r.list_song_arrangement_ids(band, song.id)? {
        if let Some(a) = r.get_arrangement(band, id)? {
            arrangements.push(arrangement_detail(song, &a)?);
        }
    }
    // Default first, then by ID (stable sort keeps the ID order of the query).
    arrangements.sort_by_key(|a| !a.is_default);
    Ok(SongDetail {
        id: song.id.to_string(),
        revision: revision(song)?,
        title: song.title.clone(),
        artist: song.artist.clone(),
        duration_s: song.duration_s,
        key: song.key.map(|k| k.to_string()),
        bpm: song.bpm.map(|b| b.to_string()),
        time_signature: song.time_signature.map(|t| t.to_string()),
        tags: song.tags.clone(),
        notes: song.notes.clone(),
        extra: song.extra.clone(),
        default_arrangement_id: song.default_arrangement_id.to_string(),
        arrangements,
    })
}

fn arrangement_detail(song: &Song, a: &Arrangement) -> cs_store::Result<ArrangementDetail> {
    Ok(ArrangementDetail {
        id: a.id.to_string(),
        song_id: a.song_id.to_string(),
        revision: revision(a)?,
        name: a.name.clone(),
        page_count: a.page_ids.len(),
        key_override: a.key_override.map(|k| k.to_string()),
        bpm_override: a.bpm_override.map(|b| b.to_string()),
        notes: a.notes.clone(),
        is_default: song.default_arrangement_id == a.id,
    })
}

/// Sets with an entry matching `uses`, the shows containing them (each sorted by name) and the
/// number of matching entries.
fn sets_and_shows(
    r: &Reader<'_>,
    band: BandId,
    uses: impl Fn(&SetEntry) -> bool,
) -> cs_store::Result<(Vec<NamedRef>, Vec<NamedRef>, usize)> {
    let sets: Vec<_> = r
        .list_sets(band)?
        .into_iter()
        .filter(|s| s.entries.iter().any(&uses))
        .collect();
    let entries = sets
        .iter()
        .map(|s| s.entries.iter().filter(|e| uses(e)).count())
        .sum();
    let ids: BTreeSet<_> = sets.iter().map(|s| s.id).collect();
    let shows: Vec<_> = r
        .list_shows(band)?
        .into_iter()
        .filter(|s| s.sets.iter().any(|e| ids.contains(&e.set_id)))
        .map(|s| NamedRef {
            id: s.id.to_string(),
            name: s.name,
        })
        .collect();
    let sets = sets
        .into_iter()
        .map(|s| NamedRef {
            id: s.id.to_string(),
            name: s.name,
        })
        .collect();
    Ok((sorted_by_name(sets), sorted_by_name(shows), entries))
}

/// The sets of `band` that have an entry matching `uses`, before and after removing those
/// entries (the `before`/`after` parts of a delete that takes set entries with it).
fn sets_without(
    r: &Reader<'_>,
    band: BandId,
    uses: impl Fn(&SetEntry) -> bool,
) -> cs_store::Result<(Vec<Set>, Vec<Set>)> {
    let before: Vec<Set> = r
        .list_sets(band)?
        .into_iter()
        .filter(|s| s.entries.iter().any(&uses))
        .collect();
    let after = before
        .iter()
        .map(|s| Set {
            entries: s.entries.iter().filter(|e| !uses(e)).cloned().collect(),
            ..s.clone()
        })
        .collect();
    Ok((before, after))
}

pub(crate) fn sorted_by_name(mut refs: Vec<NamedRef>) -> Vec<NamedRef> {
    refs.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    refs
}

/// The drafts whose page belongs to one of `arrangements` (or is `page`, if given).
pub(crate) fn drafts_in(
    r: &Reader<'_>,
    band: BandId,
    arrangements: &BTreeSet<ArrangementId>,
    page: Option<PageId>,
) -> cs_store::Result<Vec<DraftRef>> {
    let mut out = Vec::new();
    for d in r.list_page_drafts(band)? {
        let p = &d.draft.page;
        if !arrangements.contains(&p.arrangement_id) && page != Some(p.id) {
            continue;
        }
        let arrangement = r.get_arrangement(band, p.arrangement_id)?;
        out.push(DraftRef {
            page_id: p.id.to_string(),
            arrangement_id: p.arrangement_id.to_string(),
            arrangement_name: arrangement.as_ref().map(|a| a.name.clone()),
            page_number: arrangement
                .as_ref()
                .and_then(|a| a.page_number(p.id))
                .map(std::num::NonZeroU32::get),
            saved_at_ms: d.updated_at_ms,
        });
    }
    out.sort_by(|a, b| {
        (
            &a.arrangement_id,
            a.page_number.is_none(),
            a.page_number,
            &a.page_id,
        )
            .cmp(&(
                &b.arrangement_id,
                b.page_number.is_none(),
                b.page_number,
                &b.page_id,
            ))
    });
    Ok(out)
}

fn song_usage(r: &Reader<'_>, band: BandId, song: &Song) -> cs_store::Result<Usage> {
    let arrangement_ids: BTreeSet<_> = r
        .list_song_arrangement_ids(band, song.id)?
        .into_iter()
        .collect();
    let mut pages = 0;
    let mut personal_contents = 0;
    for id in &arrangement_ids {
        if let Some(a) = r.get_arrangement(band, *id)? {
            pages += a.page_ids.len();
        }
        personal_contents += r.list_arrangement_personal_contents(band, *id)?.len();
    }
    let (sets, shows, set_entries) = sets_and_shows(r, band, |e| e.song_id == song.id)?;
    let drafts = drafts_in(r, band, &arrangement_ids, None)?;
    Ok(Usage {
        sets,
        shows,
        set_entries,
        is_default_arrangement: false,
        page_drafts: drafts.len(),
        drafts,
        arrangements: arrangement_ids.len(),
        pages,
        personal_contents,
        personal_drafts: personal_drafts_in(r, band, |c| {
            arrangement_ids.contains(&c.arrangement_id)
        })?,
        device_account: false,
    })
}

fn arrangement_usage(
    r: &Reader<'_>,
    band: BandId,
    song: &Song,
    a: &Arrangement,
) -> cs_store::Result<Usage> {
    let (sets, shows, set_entries) = sets_and_shows(r, band, |e| e.arrangement_id == Some(a.id))?;
    let drafts = drafts_in(r, band, &BTreeSet::from([a.id]), None)?;
    Ok(Usage {
        sets,
        shows,
        set_entries,
        is_default_arrangement: song.default_arrangement_id == a.id,
        page_drafts: drafts.len(),
        drafts,
        arrangements: 1,
        pages: a.page_ids.len(),
        personal_contents: r.list_arrangement_personal_contents(band, a.id)?.len(),
        personal_drafts: personal_drafts_in(r, band, |c| c.arrangement_id == a.id)?,
        device_account: false,
    })
}

/// Number of local personal content drafts whose record matches `which`.
pub(crate) fn personal_drafts_in(
    r: &Reader<'_>,
    band: BandId,
    which: impl Fn(&PersonalContent) -> bool,
) -> cs_store::Result<usize> {
    Ok(r.list_personal_drafts(band)?
        .iter()
        .filter(|d| which(&d.draft.content))
        .count())
}

pub(crate) fn in_use(what: &str, usage: Usage) -> LibraryError {
    let mut reasons = Vec::new();
    if usage.is_default_arrangement {
        reasons.push("it is the song's default arrangement (choose another one first)".into());
    }
    if usage.page_drafts > 0 {
        reasons.push(format!(
            "it has {} unsaved page draft(s) (finish or discard them first)",
            usage.page_drafts
        ));
    }
    if usage.personal_drafts > 0 {
        reasons.push(format!(
            "it has {} unsaved personal content draft(s) (finish or discard them first)",
            usage.personal_drafts
        ));
    }
    if usage.device_account {
        reasons.push("it is this device's own band account".into());
    }
    LibraryError::InUse {
        message: format!("{what} cannot be deleted: {}", reasons.join("; ")),
        usage: Box::new(usage),
    }
}

/// An arrangement with its pages and personal content.
fn arrangement_subtree(
    r: &Reader<'_>,
    band: BandId,
    a: &Arrangement,
) -> cs_store::Result<RecordSet> {
    let mut set = RecordSet::arrangements(vec![a.clone()]);
    for page_id in &a.page_ids {
        let page = r
            .get_page(band, *page_id)?
            .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Page, page_id)))?;
        set.pages.push(page);
    }
    set.personal_contents = r.list_arrangement_personal_contents(band, a.id)?;
    Ok(set)
}

/// A song with all its arrangements, pages and personal content.
fn song_subtree(r: &Reader<'_>, band: BandId, song: &Song) -> cs_store::Result<RecordSet> {
    let mut set = RecordSet::songs(vec![song.clone()]);
    for id in r.list_song_arrangement_ids(band, song.id)? {
        let a = r
            .get_arrangement(band, id)?
            .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Arrangement, id)))?;
        let part = arrangement_subtree(r, band, &a)?;
        set.arrangements.extend(part.arrangements);
        set.pages.extend(part.pages);
        set.personal_contents.extend(part.personal_contents);
    }
    Ok(set)
}

// =============================================================================================
// Input conversion
// =============================================================================================

/// Trimmed text, `None` when absent or blank.
pub(crate) fn blank_to_none(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

pub(crate) fn parse_field<T>(
    field: &str,
    value: Option<&str>,
    errors: &mut Vec<FieldError>,
    parse: impl FnOnce(&str) -> Result<T, cs_domain::ParseError>,
) -> Option<T> {
    match blank_to_none(value).map(parse) {
        None => None,
        Some(Ok(v)) => Some(v),
        Some(Err(e)) => {
            errors.push(FieldError {
                field: field.into(),
                code: "unparsable",
                problem: e.reason,
            });
            None
        }
    }
}

fn build_song(
    id: SongId,
    band: BandId,
    input: &SongInput,
    default_arrangement_id: ArrangementId,
    extra: BTreeMap<String, String>,
    errors: &mut Vec<FieldError>,
) -> Song {
    let notation = KeyNotation::from(input.key_notation);
    let song = Song {
        id,
        band_id: band,
        title: input.title.clone(),
        artist: input.artist.clone(),
        duration_s: input.duration_s,
        key: parse_field("key", input.key.as_deref(), errors, |s| {
            MusicalKey::parse(s, notation)
        }),
        bpm: parse_field("bpm", input.bpm.as_deref(), errors, str::parse::<Bpm>),
        time_signature: parse_field(
            "timeSignature",
            input.time_signature.as_deref(),
            errors,
            str::parse::<TimeSignature>,
        ),
        tags: input.tags.clone(),
        notes: input.notes.clone(),
        default_arrangement_id,
        extra,
    };
    if let Err(errs) = song.validate() {
        errors.extend(errs.iter().map(field_error));
    }
    song
}

fn build_arrangement(
    id: ArrangementId,
    band: BandId,
    song: SongId,
    page_ids: Vec<PageId>,
    input: &ArrangementInput,
    errors: &mut Vec<FieldError>,
) -> Arrangement {
    let notation = KeyNotation::from(input.key_notation);
    let a = Arrangement {
        id,
        band_id: band,
        song_id: song,
        name: input.name.clone(),
        page_ids,
        key_override: parse_field("keyOverride", input.key_override.as_deref(), errors, |s| {
            MusicalKey::parse(s, notation)
        }),
        bpm_override: parse_field(
            "bpmOverride",
            input.bpm_override.as_deref(),
            errors,
            str::parse::<Bpm>,
        ),
        notes: input.notes.clone(),
    };
    if let Err(errs) = a.validate() {
        errors.extend(errs.iter().map(field_error));
    }
    a
}

/// `song.duration_s` → `durationS`, `song.tags[2]` → `tags[2]`.
pub(crate) fn field_error(e: &ValidationError) -> FieldError {
    let path = e
        .path
        .split_once('.')
        .map_or(e.path.as_str(), |(_, rest)| rest);
    let mut field = String::with_capacity(path.len());
    let mut upper = false;
    for c in path.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            field.extend(c.to_uppercase());
            upper = false;
        } else {
            field.push(c);
        }
    }
    let code = match e.kind {
        ValidationErrorKind::Empty => "empty",
        ValidationErrorKind::TooLong { .. } => "too_long",
        ValidationErrorKind::OutOfRange { .. } => "out_of_range",
        ValidationErrorKind::Duplicate { .. } => "duplicate",
        _ => "invalid",
    };
    FieldError {
        field,
        code,
        problem: e.kind.to_string(),
    }
}

// =============================================================================================
// Record sets, transitions and the journal
// =============================================================================================

/// The records an edit touches, before or after it. Stored as JSON in the undo log
/// (`cs-domain` record serialization, field names in `snake_case`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RecordSet {
    /// The band record (band settings edits; `create_band` adds it, its undo is special-cased).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) bands: Vec<Band>,
    /// Band members (M3.9a); omitted when empty, so older entries read the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) members: Vec<BandMember>,
    #[serde(default)]
    pub(crate) songs: Vec<Song>,
    #[serde(default)]
    pub(crate) arrangements: Vec<Arrangement>,
    #[serde(default)]
    pub(crate) pages: Vec<Page>,
    #[serde(default)]
    pub(crate) personal_contents: Vec<PersonalContent>,
    /// Sets (M3.4a); omitted when empty, so entries written before M3.4a read the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) sets: Vec<Set>,
    /// Shows (M3.4a); omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) shows: Vec<Show>,
    /// Asset records (M3.5a, `add_pdf`); omitted when empty. Only the metadata: asset files
    /// are never removed by an undo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) assets: Vec<Asset>,
}

impl RecordSet {
    pub(crate) fn bands(bands: Vec<Band>) -> Self {
        Self {
            bands,
            ..Self::default()
        }
    }

    pub(crate) fn sets(sets: Vec<Set>) -> Self {
        Self {
            sets,
            ..Self::default()
        }
    }

    pub(crate) fn shows(shows: Vec<Show>) -> Self {
        Self {
            shows,
            ..Self::default()
        }
    }

    fn songs(songs: Vec<Song>) -> Self {
        Self {
            songs,
            ..Self::default()
        }
    }

    pub(crate) fn arrangements(arrangements: Vec<Arrangement>) -> Self {
        Self {
            arrangements,
            ..Self::default()
        }
    }

    pub(crate) fn members(members: Vec<BandMember>) -> Self {
        Self {
            members,
            ..Self::default()
        }
    }

    pub(crate) fn personal(personal_contents: Vec<PersonalContent>) -> Self {
        Self {
            personal_contents,
            ..Self::default()
        }
    }

    /// Every list ordered by ID (the comparable form).
    pub(crate) fn sorted(mut self) -> Self {
        self.bands.sort_by_key(|b| b.id);
        self.members.sort_by_key(|m| m.id);
        self.songs.sort_by_key(|s| s.id);
        self.arrangements.sort_by_key(|a| a.id);
        self.pages.sort_by_key(|p| p.id);
        self.personal_contents.sort_by_key(|c| c.id);
        self.sets.sort_by_key(|s| s.id);
        self.shows.sort_by_key(|s| s.id);
        self.assets.sort_by(|a, b| a.hash.cmp(&b.hash));
        self
    }
}

#[derive(Debug, Default)]
pub(crate) struct Keys {
    bands: BTreeSet<BandId>,
    members: BTreeSet<MemberId>,
    songs: BTreeSet<SongId>,
    arrangements: BTreeSet<ArrangementId>,
    pages: BTreeSet<PageId>,
    personal_contents: BTreeSet<PersonalContentId>,
    sets: BTreeSet<SetId>,
    shows: BTreeSet<ShowId>,
    assets: BTreeSet<AssetHash>,
}

impl Keys {
    pub(crate) fn of(set: &RecordSet) -> Self {
        Self {
            bands: set.bands.iter().map(|b| b.id).collect(),
            members: set.members.iter().map(|m| m.id).collect(),
            songs: set.songs.iter().map(|s| s.id).collect(),
            arrangements: set.arrangements.iter().map(|a| a.id).collect(),
            pages: set.pages.iter().map(|p| p.id).collect(),
            personal_contents: set.personal_contents.iter().map(|c| c.id).collect(),
            sets: set.sets.iter().map(|s| s.id).collect(),
            shows: set.shows.iter().map(|s| s.id).collect(),
            assets: set.assets.iter().map(|a| a.hash.clone()).collect(),
        }
    }

    pub(crate) fn union(mut self, other: Self) -> Self {
        self.bands.extend(other.bands);
        self.members.extend(other.members);
        self.songs.extend(other.songs);
        self.arrangements.extend(other.arrangements);
        self.pages.extend(other.pages);
        self.personal_contents.extend(other.personal_contents);
        self.sets.extend(other.sets);
        self.shows.extend(other.shows);
        self.assets.extend(other.assets);
        self
    }
}

/// The current state of the records named by `keys` (absent ones are left out), sorted.
pub(crate) fn load_current(
    r: &Reader<'_>,
    band: BandId,
    keys: &Keys,
) -> cs_store::Result<RecordSet> {
    let mut set = RecordSet::default();
    // Only the band the call is scoped to.
    if keys.bands.contains(&band) {
        set.bands.extend(r.get_band(band)?);
    }
    for id in &keys.members {
        set.members.extend(r.get_member(band, *id)?);
    }
    for id in &keys.songs {
        set.songs.extend(r.get_song(band, *id)?);
    }
    for id in &keys.arrangements {
        set.arrangements.extend(r.get_arrangement(band, *id)?);
    }
    for id in &keys.pages {
        set.pages.extend(r.get_page(band, *id)?);
    }
    for id in &keys.personal_contents {
        set.personal_contents
            .extend(r.get_personal_content(band, *id)?);
    }
    for id in &keys.sets {
        set.sets.extend(r.get_set(band, *id)?);
    }
    for id in &keys.shows {
        set.shows.extend(r.get_show(band, *id)?);
    }
    for hash in &keys.assets {
        set.assets.extend(r.get_asset(band, hash)?);
    }
    Ok(set)
}

/// `true` if `new` is not in `old` with exactly this content.
fn differs<K: Ord, T: PartialEq>(old: &BTreeMap<K, &T>, key: &K, new: &T) -> bool {
    !matches!(old.get(key), Some(o) if *o == new)
}

/// Turns the stored state `from` into `to`: deletes what is only in `from`, writes what is
/// new or changed in `to`. Returns the changed records for the outbox. Deletes go through the
/// `cs-store` delete functions, which refuse to cascade ([`StoreError::StillReferenced`]);
/// a song is only deleted together with all its stored arrangements.
///
/// Order: page/personal content deletes, then every upsert (sets and shows after the records
/// they name; foreign keys are checked at commit), then show, set, arrangement and song
/// deletes – so a set that loses its entries of a song is written before the song is
/// deleted, and a show that loses a set before the set.
pub(crate) fn apply(
    w: &Writer<'_>,
    band: BandId,
    from: &RecordSet,
    to: &RecordSet,
) -> cs_store::Result<Vec<(RecordRef, PendingChange)>> {
    let keep = Keys::of(to);
    let mut changes = Vec::new();
    let mut deleted = |kind: RecordType, id: &dyn fmt::Display| {
        changes.push((RecordRef::new(kind, id), PendingChange::Delete));
    };
    for c in &from.personal_contents {
        if !keep.personal_contents.contains(&c.id) {
            w.delete_personal_content(band, c.id)?;
            deleted(RecordType::PersonalContent, &c.id);
        }
    }
    for p in &from.pages {
        if !keep.pages.contains(&p.id) {
            w.delete_page(band, p.id)?;
            deleted(RecordType::Page, &p.id);
        }
    }
    let removed_songs: BTreeSet<SongId> = from
        .songs
        .iter()
        .map(|s| s.id)
        .filter(|id| !keep.songs.contains(id))
        .collect();
    let removed_arrangements: BTreeSet<ArrangementId> = from
        .arrangements
        .iter()
        .map(|a| a.id)
        .filter(|id| !keep.arrangements.contains(id))
        .collect();

    // Upserts (only what is new or changed). Only the band the call is scoped to is written;
    // a band record is created by `create_band` (M3.3h) but never deleted here (undoing a
    // band creation is `bands::undo_create_band`).
    let old_bands: BTreeMap<_, _> = from.bands.iter().map(|b| (b.id, b)).collect();
    let old_songs: BTreeMap<_, _> = from.songs.iter().map(|s| (s.id, s)).collect();
    let old_arrangements: BTreeMap<_, _> = from.arrangements.iter().map(|a| (a.id, a)).collect();
    let old_pages: BTreeMap<_, _> = from.pages.iter().map(|p| (p.id, p)).collect();
    let old_contents: BTreeMap<_, _> = from.personal_contents.iter().map(|c| (c.id, c)).collect();
    let mut upserted = Vec::new();
    let old_assets: BTreeMap<_, _> = from.assets.iter().map(|a| (a.hash.clone(), a)).collect();
    for a in &to.assets {
        if differs(&old_assets, &a.hash, a) {
            w.upsert_asset(band, a)?;
            upserted.push(RecordRef::new(RecordType::Asset, &a.hash));
        }
    }
    for b in &to.bands {
        if b.id != band {
            return Err(StoreError::NotFound(RecordRef::new(RecordType::Band, b.id)));
        }
        if differs(&old_bands, &b.id, b) {
            w.upsert_band(b)?;
            upserted.push(RecordRef::new(RecordType::Band, b.id));
        }
    }
    let old_members: BTreeMap<_, _> = from.members.iter().map(|m| (m.id, m)).collect();
    for m in &to.members {
        if differs(&old_members, &m.id, m) {
            w.upsert_member(band, m)?;
            upserted.push(RecordRef::new(RecordType::Member, m.id));
        }
    }
    for s in &to.songs {
        if differs(&old_songs, &s.id, s) {
            w.upsert_song(band, s)?;
            upserted.push(RecordRef::new(RecordType::Song, s.id));
        }
    }
    for a in &to.arrangements {
        if differs(&old_arrangements, &a.id, a) {
            w.upsert_arrangement(band, a)?;
            upserted.push(RecordRef::new(RecordType::Arrangement, a.id));
        }
    }
    for p in &to.pages {
        if differs(&old_pages, &p.id, p) {
            w.upsert_page(band, p)?;
            upserted.push(RecordRef::new(RecordType::Page, p.id));
        }
    }
    for c in &to.personal_contents {
        if differs(&old_contents, &c.id, c) {
            w.upsert_personal_content(band, c)?;
            upserted.push(RecordRef::new(RecordType::PersonalContent, c.id));
        }
    }
    let old_sets: BTreeMap<_, _> = from.sets.iter().map(|s| (s.id, s)).collect();
    let old_shows: BTreeMap<_, _> = from.shows.iter().map(|s| (s.id, s)).collect();
    for s in &to.sets {
        if differs(&old_sets, &s.id, s) {
            w.upsert_set(band, s)?;
            upserted.push(RecordRef::new(RecordType::Set, s.id));
        }
    }
    for s in &to.shows {
        if differs(&old_shows, &s.id, s) {
            w.upsert_show(band, s)?;
            upserted.push(RecordRef::new(RecordType::Show, s.id));
        }
    }
    for s in &from.shows {
        if !keep.shows.contains(&s.id) {
            w.delete_show(band, s.id)?;
            deleted(RecordType::Show, &s.id);
        }
    }
    for s in &from.sets {
        if !keep.sets.contains(&s.id) {
            w.delete_set(band, s.id)?;
            deleted(RecordType::Set, &s.id);
        }
    }

    for a in &from.arrangements {
        if removed_arrangements.contains(&a.id) {
            // A removed song takes its arrangements with it (below).
            if !removed_songs.contains(&a.song_id) {
                w.delete_arrangement(band, a.id)?;
            }
            deleted(RecordType::Arrangement, &a.id);
        }
    }
    for s in &from.songs {
        if !removed_songs.contains(&s.id) {
            continue;
        }
        // `delete_song` drops the song's arrangements; never one this transition does not
        // know (e.g. created after the step being undone).
        let unknown: Vec<RecordRef> = w
            .list_song_arrangement_ids(band, s.id)?
            .into_iter()
            .filter(|a| !removed_arrangements.contains(a))
            .map(|a| RecordRef::new(RecordType::Arrangement, a))
            .collect();
        if !unknown.is_empty() {
            return Err(StoreError::StillReferenced {
                record: RecordRef::new(RecordType::Song, s.id),
                dependents: unknown,
            });
        }
        w.delete_song(band, s.id)?;
        deleted(RecordType::Song, &s.id);
    }
    // Members after their personal content (deleted first, above); the store refuses while
    // any of it is left.
    for m in &from.members {
        if !keep.members.contains(&m.id) {
            w.delete_member(band, m.id)?;
            deleted(RecordType::Member, &m.id);
        }
    }
    // Asset records last (after the pages that used them); the store refuses while anything
    // still uses the asset. The file stays in the asset store.
    for a in &from.assets {
        if !keep.assets.contains(&a.hash) {
            w.delete_asset(band, &a.hash)?;
            deleted(RecordType::Asset, &a.hash);
        }
    }
    changes.extend(upserted.into_iter().map(|r| (r, PendingChange::Upsert)));
    Ok(changes)
}

pub(crate) fn record_changes(
    w: &Writer<'_>,
    band: BandId,
    changes: &[(RecordRef, PendingChange)],
) -> cs_store::Result<()> {
    for (record, change) in changes {
        w.record_pending_change(band, record, *change)?;
    }
    Ok(())
}

fn to_json<T: Serialize>(value: &T, column: &'static str) -> cs_store::Result<String> {
    serde_json::to_string(value).map_err(|e| StoreError::Codec {
        table: "undo_log",
        column,
        detail: e.to_string(),
    })
}

/// Applies an edit (`before` → `after`), records the outbox rows and the undo entry, and
/// prunes old undo entries – all in the caller's transaction. `None` if nothing changed.
pub(crate) fn commit_edit(
    w: &Writer<'_>,
    band: BandId,
    action: EditAction,
    subject: &Subject,
    before: RecordSet,
    after: RecordSet,
) -> cs_store::Result<Option<UndoEntry>> {
    let before = before.sorted();
    let after = after.sorted();
    if before == after {
        return Ok(None);
    }
    let changes = apply(w, band, &before, &after)?;
    record_changes(w, band, &changes)?;
    let seq = w.push_undo(
        band,
        &UndoRecord {
            action: action.as_str().into(),
            subject: to_json(subject, "subject")?,
            trash: action.is_deletion(),
            before: to_json(&before, "before")?,
            after: to_json(&after, "after")?,
        },
    )?;
    w.prune_undo(band, MAX_UNDO_STEPS)?;
    let stored = w
        .get_undo(band, seq)?
        .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::UndoEntry, seq)))?;
    undo_entry(&stored).map(Some)
}

/// Display data of an undo entry (names at the time of the edit). Song fields are absent for
/// band settings edits (entries stored before M3.2e always have them).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Subject {
    #[serde(default)]
    song_id: Option<SongId>,
    #[serde(default)]
    song_title: Option<String>,
    #[serde(default)]
    arrangement_id: Option<ArrangementId>,
    #[serde(default)]
    arrangement_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    band_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page_id: Option<PageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set_id: Option<SetId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    show_id: Option<ShowId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    show_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_hash: Option<AssetHash>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    member_id: Option<MemberId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    member_name: Option<String>,
    /// Trash entries of records removed by another member and applied by sync (M4.2b,
    /// ADR-0019 §4.2 "Removed by <member>, <date>"): that member's name and the time of
    /// their change (Unix seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    removed_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    removed_at_unix_s: Option<i64>,
}

impl Subject {
    pub(crate) fn empty() -> Self {
        Self {
            song_id: None,
            song_title: None,
            arrangement_id: None,
            arrangement_name: None,
            band_name: None,
            page_id: None,
            page_number: None,
            set_id: None,
            set_name: None,
            show_id: None,
            show_name: None,
            asset_hash: None,
            asset_name: None,
            member_id: None,
            member_name: None,
            removed_by: None,
            removed_at_unix_s: None,
        }
    }

    /// Marks a trash entry written by sync: removed by `name` at `at_unix_s` (M4.2b).
    pub(crate) fn removed_by(self, name: Option<&str>, at_unix_s: i64) -> Self {
        Self {
            removed_by: name.map(str::to_owned),
            removed_at_unix_s: Some(at_unix_s),
            ..self
        }
    }

    /// A member action (M3.9a), alone or added to an arrangement/page subject.
    pub(crate) fn with_member(self, member: &BandMember) -> Self {
        Self {
            member_id: Some(member.id),
            member_name: Some(member.display_name.clone()),
            ..self
        }
    }

    pub(crate) fn member(member: &BandMember) -> Self {
        Self::empty().with_member(member)
    }

    /// A PDF action (M3.5a): `asset` alone, or added to a page/arrangement subject.
    pub(crate) fn with_asset(self, asset: &Asset) -> Self {
        Self {
            asset_hash: Some(asset.hash.clone()),
            asset_name: Some(asset.original_name.clone()),
            ..self
        }
    }

    pub(crate) fn asset(asset: &Asset) -> Self {
        Self::empty().with_asset(asset)
    }

    pub(crate) fn song(song: &Song) -> Self {
        Self {
            song_id: Some(song.id),
            song_title: Some(song.title.clone()),
            ..Self::empty()
        }
    }

    pub(crate) fn band(band: &Band) -> Self {
        Self {
            band_name: Some(band.name.clone()),
            ..Self::empty()
        }
    }

    /// A set action; `song`: the song of the entry it concerns (if any).
    pub(crate) fn set(set: &Set, song: Option<&Song>) -> Self {
        let base = song.map_or_else(Self::empty, Self::song);
        Self {
            set_id: Some(set.id),
            set_name: Some(set.name.clone()),
            ..base
        }
    }

    /// A show action; `set`: the set of the slot it concerns (if any).
    pub(crate) fn show(show: &Show, set: Option<&Set>) -> Self {
        let base = set.map_or_else(Self::empty, |s| Self::set(s, None));
        Self {
            show_id: Some(show.id),
            show_name: Some(show.name.clone()),
            ..base
        }
    }

    /// A page action: the page and its number in `a` (`None` = not listed, e.g. a reorder).
    pub(crate) fn page(song: &Song, a: &Arrangement, page: Option<PageId>) -> Self {
        Self {
            page_id: page,
            page_number: page
                .and_then(|p| a.page_number(p))
                .map(std::num::NonZeroU32::get),
            ..Self::arrangement(song, a)
        }
    }

    pub(crate) fn arrangement(song: &Song, a: &Arrangement) -> Self {
        Self {
            arrangement_id: Some(a.id),
            arrangement_name: Some(a.name.clone()),
            ..Self::song(song)
        }
    }
}

pub(crate) fn undo_entry(stored: &StoredUndo) -> cs_store::Result<UndoEntry> {
    let codec = |column: &'static str, detail: String| StoreError::Codec {
        table: "undo_log",
        column,
        detail,
    };
    let action = EditAction::parse(&stored.record.action).ok_or_else(|| {
        codec(
            "action",
            format!("unknown action {:?}", stored.record.action),
        )
    })?;
    let subject: Subject = serde_json::from_str(&stored.record.subject)
        .map_err(|e| codec("subject", e.to_string()))?;
    Ok(UndoEntry {
        id: stored.seq,
        action,
        song_id: subject.song_id.map(|s| s.to_string()),
        song_title: subject.song_title,
        arrangement_id: subject.arrangement_id.map(|a| a.to_string()),
        arrangement_name: subject.arrangement_name,
        band_name: subject.band_name,
        page_id: subject.page_id.map(|p| p.to_string()),
        page_number: subject.page_number,
        set_id: subject.set_id.map(|s| s.to_string()),
        set_name: subject.set_name,
        show_id: subject.show_id.map(|s| s.to_string()),
        show_name: subject.show_name,
        asset_hash: subject.asset_hash.map(|h| h.to_string()),
        asset_name: subject.asset_name,
        member_id: subject.member_id.map(|m| m.to_string()),
        member_name: subject.member_name,
        at_ms: stored.created_at_ms,
    })
}

pub(crate) fn subject_text(e: &UndoEntry) -> String {
    let song = e.song_title.as_deref().unwrap_or_default();
    if let Some(member) = &e.member_name {
        match e.action {
            EditAction::CreateMember | EditAction::UpdateMember | EditAction::DeleteMember => {
                return format!("the member \"{member}\"");
            }
            EditAction::AssignPdf => {
                return format!("the PDF pages assigned to \"{member}\"");
            }
            _ if e.arrangement_name.is_some() => {
                let name = e.arrangement_name.as_deref().unwrap_or_default();
                return match e.page_number {
                    Some(n) => format!(
                        "the personal content of \"{member}\" on page {n} of the arrangement \
                         \"{name}\" of \"{song}\""
                    ),
                    None => format!(
                        "the personal content of \"{member}\" for the arrangement \"{name}\" \
                         of \"{song}\""
                    ),
                };
            }
            _ => return format!("the personal content of \"{member}\""),
        }
    }
    if let Some(name) = &e.asset_name {
        match e.action {
            EditAction::AddPdf => return format!("the PDF \"{name}\""),
            EditAction::AddImage => return format!("the image \"{name}\""),
            EditAction::ReplacePdf => return format!("the pages showing the PDF \"{name}\""),
            EditAction::MovePersonalPdf => {
                return format!("the personal content showing the PDF \"{name}\"");
            }
            _ => {}
        }
    }
    if let Some(show) = &e.show_name {
        return format!("the show \"{show}\"");
    }
    if let Some(set) = &e.set_name {
        return format!("the set \"{set}\"");
    }
    match (&e.arrangement_name, &e.band_name) {
        (Some(name), _) if e.page_id.is_some() => match e.page_number {
            Some(n) => format!("page {n} of the arrangement \"{name}\" of \"{song}\""),
            None => format!("a page of the arrangement \"{name}\" of \"{song}\""),
        },
        (Some(name), _) if e.action == EditAction::ReorderPages => {
            format!("the page order of the arrangement \"{name}\" of \"{song}\"")
        }
        (Some(name), _) => format!("the arrangement \"{name}\" of \"{song}\""),
        (None, Some(band)) if e.action == EditAction::CreateBand => {
            format!("the band \"{band}\"")
        }
        (None, Some(band)) => format!("the settings of the band \"{band}\""),
        (None, None) => format!("the song \"{song}\""),
    }
}

fn record_type_name(kind: RecordType) -> &'static str {
    match kind {
        RecordType::Band => "band",
        RecordType::Member => "member",
        RecordType::Song => "song",
        RecordType::Arrangement => "arrangement",
        RecordType::Page => "page",
        RecordType::Set => "set",
        RecordType::Show => "show",
        RecordType::PersonalContent => "personal_content",
        RecordType::Asset => "asset",
        RecordType::PageDraft => "page_draft",
        RecordType::PersonalDraft => "personal_draft",
        RecordType::BandAccount => "band_account",
        RecordType::UndoEntry => "undo_entry",
    }
}

// =============================================================================================
// Error mapping
// =============================================================================================

pub(crate) fn nothing_written() -> LibraryError {
    LibraryError::Failed("nothing to delete".into())
}

pub(crate) fn read_error(e: StoreError) -> LibraryError {
    LibraryError::Failed(format!("cannot read the library database: {e}"))
}

/// A store failure while saving an edit (the checks before it passed, so a refusal here means
/// the database is inconsistent or failed).
pub(crate) fn edit_error(e: StoreError) -> LibraryError {
    match e {
        StoreError::Validation(errs) => {
            LibraryError::Invalid(errs.iter().map(field_error).collect())
        }
        other => LibraryError::Failed(format!("cannot save the change: {other}")),
    }
}

/// A store failure while undoing: a rule of the store refused the restored state.
fn undo_error(e: StoreError) -> LibraryError {
    match e {
        StoreError::StillReferenced { .. }
        | StoreError::ForeignKeyViolation(_)
        | StoreError::Integrity(_)
        | StoreError::Validation(_)
        | StoreError::NotFound(_) => {
            LibraryError::UndoNotPossible(format!("this step cannot be undone: {e}"))
        }
        other => LibraryError::Failed(format!("cannot undo: {other}")),
    }
}
