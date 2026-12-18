//! Serialized types of `cs-snapshot v1` (contract `docs/architecture/contracts/show-snapshot.md`).
//!
//! Every list has a defined order (show order or sorted by ID/hash); no maps with
//! platform-dependent order. Unknown fields are rejected at the top level; nested unknown
//! fields are dropped by the domain types and then fail the content-hash check.

use cs_domain::asset::{AssetHash, AssetMime};
use cs_domain::band::{Locale, Voice};
use cs_domain::id::{
    ArrangementId, BandId, MemberId, PageId, SetEntryId, SetId, ShowId, ShowSetEntryId, SongId,
};
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::page::Page;
use cs_domain::personal::PersonalContent;
use cs_domain::show::ShowDate;
use cs_domain::song::{Bpm, TimeSignature};
use serde::{Deserialize, Serialize};

/// Format name of the shared snapshot.
pub const FORMAT: &str = "cs-snapshot";
/// Format name of the per-member personal layer.
pub const PERSONAL_FORMAT: &str = "cs-snapshot-personal";
/// The only format version this crate writes and reads.
pub const FORMAT_VERSION: u32 = 1;

/// Everything of a snapshot except its `snapshot_id` (the hashed body).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotBody {
    /// Always [`FORMAT`].
    pub format: String,
    /// Always [`FORMAT_VERSION`].
    pub format_version: u32,
    /// Producer, e.g. `centerstage-mk4`. Part of the hash.
    pub created_by: String,
    pub band: SnapshotBand,
    pub show: SnapshotShow,
    /// Set occurrences in show order (a set may occur several times).
    pub sets: Vec<SnapshotSet>,
    /// Every page used by an entry, once, sorted by page ID (full `page/1` records with their
    /// `cs.page/1` documents).
    pub pages: Vec<Page>,
    /// Metadata of every asset used by a page, sorted by hash. Bytes travel separately.
    pub assets: Vec<SnapshotAsset>,
}

/// Band identity and render settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotBand {
    pub id: BandId,
    pub name: String,
    pub voice_palette: Vec<Voice>,
    pub locale: Locale,
    /// The band's key notation for showing keys (ADR-0018). Omitted when `english` (missing =
    /// `english`), so snapshots of English bands keep the bytes and IDs they had before the
    /// field existed.
    #[serde(default, skip_serializing_if = "KeyNotation::is_english")]
    pub key_notation: KeyNotation,
}

/// Show metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotShow {
    pub id: ShowId,
    pub name: String,
    pub date: Option<ShowDate>,
    pub venue: Option<String>,
    pub notes: Option<String>,
}

/// One set occurrence of the show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotSet {
    /// The show slot (`ShowSetEntry.id`), unique per show.
    pub slot_id: ShowSetEntryId,
    pub set_id: SetId,
    /// Slot label, else the set name (what the stage shows).
    pub label: String,
    pub set_name: String,
    pub entries: Vec<SnapshotEntry>,
}

/// One resolved set entry: song metadata with overrides applied and the pages of the effective
/// arrangement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotEntry {
    pub entry_id: SetEntryId,
    pub song_id: SongId,
    /// The entry's arrangement, else the song's default arrangement.
    pub arrangement_id: ArrangementId,
    pub arrangement_name: String,
    pub title: String,
    pub artist: Option<String>,
    /// Set entry override, else arrangement override, else song key.
    pub key: Option<MusicalKey>,
    /// Set entry override, else arrangement override, else song BPM.
    pub bpm: Option<Bpm>,
    pub time_signature: Option<TimeSignature>,
    pub duration_s: Option<u32>,
    /// The set entry's note.
    pub note: Option<String>,
    /// Pages of the arrangement in order (may be empty; navigated as one empty page).
    pub page_ids: Vec<PageId>,
}

/// Asset metadata (no bytes, no original file name).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotAsset {
    pub hash: AssetHash,
    pub mime: AssetMime,
    pub size_bytes: u64,
    pub pdf_page_count: Option<u32>,
}

/// Everything of a personal layer except its `layer_id` (the hashed body).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonalLayerBody {
    /// Always [`PERSONAL_FORMAT`].
    pub format: String,
    /// Always [`FORMAT_VERSION`].
    pub format_version: u32,
    pub band_id: BandId,
    pub member_id: MemberId,
    /// The snapshot this layer belongs to.
    pub snapshot_id: String,
    /// The member's referenced personal content for arrangements of the snapshot, sorted by ID.
    pub items: Vec<PersonalContent>,
    /// Metadata of assets used by the items, sorted by hash.
    pub assets: Vec<SnapshotAsset>,
}
