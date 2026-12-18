//! The data set exchanged with the repository: a band's library plus what the files carry
//! beyond the domain records (preserved top-level fields such as `_conflicts`, manifest
//! values).
//!
//! Device-local data (band accounts, page drafts, live state, device profiles) has no place in
//! this type: it holds a [`BandLibrary`] (synchronized records only) and plain JSON values
//! read from band repository files, so nothing device-local can reach an export.

use std::collections::BTreeMap;

use cs_domain::asset::AssetHash;
use cs_domain::id::{ArrangementId, MemberId, PageId, PersonalContentId, SetId, ShowId, SongId};
use cs_domain::library::BandLibrary;
use serde_json::Value;

use crate::manifest::{FORMAT_VERSION, MIN_READER_VERSION};

/// Top-level JSON fields of a record (or the manifest) that the domain model does not know,
/// kept verbatim so a rewrite never drops them. Includes `_conflicts` (ADR-0011).
pub type Fields = BTreeMap<String, Value>;

/// The `_conflicts` field name (ADR-0011).
pub const CONFLICTS_FIELD: &str = "_conflicts";

/// Identifies one record file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RecordKey {
    Band,
    Member(MemberId),
    Song(SongId),
    Arrangement(ArrangementId),
    Page(PageId),
    Set(SetId),
    Show(ShowId),
    PersonalContent(PersonalContentId),
    Asset(AssetHash),
}

impl std::fmt::Display for RecordKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordKey::Band => write!(f, "band"),
            RecordKey::Member(id) => write!(f, "member {id}"),
            RecordKey::Song(id) => write!(f, "song {id}"),
            RecordKey::Arrangement(id) => write!(f, "arrangement {id}"),
            RecordKey::Page(id) => write!(f, "page {id}"),
            RecordKey::Set(id) => write!(f, "set {id}"),
            RecordKey::Show(id) => write!(f, "show {id}"),
            RecordKey::PersonalContent(id) => write!(f, "personal content {id}"),
            RecordKey::Asset(hash) => write!(f, "asset {hash}"),
        }
    }
}

/// Manifest values that survive a round trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoMeta {
    /// `created_by` of the manifest: kept as found (so app updates do not rewrite the
    /// manifest); [`default_created_by`] for new repositories.
    pub created_by: String,
    /// `format_version` as found (never lowered by a rewrite); [`FORMAT_VERSION`] for new
    /// repositories.
    pub format_version: u32,
    /// `min_reader_version` as found (never lowered); [`MIN_READER_VERSION`] for new ones.
    pub min_reader_version: u32,
    /// Unknown top-level manifest fields, kept verbatim.
    pub preserved: Fields,
}

/// `centerstage-mk4/<crate version>`.
#[must_use]
pub fn default_created_by() -> String {
    format!("centerstage-mk4/{}", env!("CARGO_PKG_VERSION"))
}

impl Default for RepoMeta {
    fn default() -> Self {
        Self {
            created_by: default_created_by(),
            format_version: FORMAT_VERSION,
            min_reader_version: MIN_READER_VERSION,
            preserved: Fields::new(),
        }
    }
}

/// A band's full synchronized data set as stored in a band repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandData {
    /// The domain records.
    pub library: BandLibrary,
    /// Manifest values.
    pub repo: RepoMeta,
    /// Unknown top-level fields per record (including `_conflicts`). Entries with an empty
    /// map are equivalent to no entry.
    pub preserved: BTreeMap<RecordKey, Fields>,
}

impl BandData {
    /// A data set for a library with default manifest values and nothing preserved (e.g. a
    /// library loaded from the database for a first export).
    #[must_use]
    pub fn new(library: BandLibrary) -> Self {
        Self {
            library,
            repo: RepoMeta::default(),
            preserved: BTreeMap::new(),
        }
    }

    /// The `_conflicts` array of a record, if it has one.
    #[must_use]
    pub fn conflicts(&self, key: &RecordKey) -> Option<&Vec<Value>> {
        match self.preserved.get(key)?.get(CONFLICTS_FIELD)? {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// Canonical in-memory order, as produced by the importer and by `cs-store`'s
    /// `load_library`: every collection sorted by ID (assets by hash); empty preserved
    /// entries dropped. Ordered children (`page_ids`, set entries, show slots) are untouched –
    /// their order is data.
    pub fn normalize(&mut self) {
        let l = &mut self.library;
        l.members.sort_by_key(|r| r.id);
        l.songs.sort_by_key(|r| r.id);
        l.arrangements.sort_by_key(|r| r.id);
        l.pages.sort_by_key(|r| r.id);
        l.sets.sort_by_key(|r| r.id);
        l.shows.sort_by_key(|r| r.id);
        l.personal_contents.sort_by_key(|r| r.id);
        l.assets.sort_by(|a, b| a.hash.cmp(&b.hash));
        self.preserved.retain(|_, fields| !fields.is_empty());
    }
}
