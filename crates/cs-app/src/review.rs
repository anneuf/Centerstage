//! "Review changes" (M4.6, ADR-0011, ADR-0019 §4.2–4.3): items of a band that need the
//! musician's decision after a sync, and the decisions.
//!
//! - **Different versions:** two members changed the same thing (`_conflicts` entries of the
//!   band library, field-level as the record merge creates them). The sync keeps one version
//!   active and stores both; after every sync [`Library::sync_band`] lists them in `cs-store`
//!   (`sync_review_items`) with who made each version and when. [`Library::resolve_versions`]
//!   keeps *mine*, *theirs* or *both* (a copy holding the other version) – one transaction with
//!   the record changes, their outbox rows (an outbox row for the item's record even when
//!   nothing else changes) and an undo entry; a removed record goes to the trash. The next
//!   sync leaves the resolved entry out of the band library ([`cs_sync::review`]), so every
//!   device sees it resolved.
//! - **Many removals:** a sync stopped by the mass deletion guard (ADR-0019 §4.2). The stop is
//!   stored (`sync_deletion_review`) with who removed what. [`Library::resolve_removals`]
//!   records *accept* (the records go to the trash, restorable) or *restore* (the records stay
//!   and are sent back to the band library); the next sync carries it out.
//!
//! "Mine" is the version made by this device's member (the member of the sync identity); if
//! neither or both versions are theirs, "mine" is the version that is active on this device.
//! *Keep both* keeps the active version in the item and puts the other one into the copy.
//!
//! Every resolution is idempotent: resolving an item again (or one that is gone) changes
//! nothing and reports `already_resolved`.

use std::collections::{BTreeMap, BTreeSet};

use cs_domain::arrangement::Arrangement;
use cs_domain::id::{
    ArrangementId, BandId, PageId, SetEntryId, SetId, ShowId, ShowSetEntryId, SongId,
};
use cs_domain::library::BandLibrary;
use cs_domain::page::Page;
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowSetEntry};
use cs_domain::song::Song;
use cs_repo_format::RecordKey;
use cs_store::{
    DeletionDecision, PendingChange, Reader, RecordRef, RecordType, StoreError, Writer,
};
use cs_sync::{
    CommitIdentity, ConflictKind, DeletionReview, OpenConflict, RecordCounts, ReviewError,
    VersionAuthor, with_other_version,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::edit::{EditAction, RecordSet, Subject, UndoEntry, commit_edit, edit_error, read_error};
use crate::library::{Library, LibraryError};

// ---------------------------------------------------------------------------------- UI types

/// The musician's choice for a "different versions" item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionChoice {
    KeepMine,
    KeepTheirs,
    /// Keep the active version and a copy with the other one.
    KeepBoth,
}

impl VersionChoice {
    fn code(self) -> &'static str {
        match self {
            Self::KeepMine => "keep_mine",
            Self::KeepTheirs => "keep_theirs",
            Self::KeepBoth => "keep_both",
        }
    }
}

/// The musician's decision about many removals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalChoice {
    /// Remove them here too (they go to the trash).
    Accept,
    /// Keep them and send them back to the band.
    Restore,
}

/// What kind of difference an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difference {
    /// Both changed the same value.
    Changed,
    /// One removed what the other changed.
    RemovedAndChanged,
    /// Both moved the same item in a list.
    Moved,
}

/// One version of an item.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    /// The value (band repository JSON of the field or record); `None` = removed.
    pub value: Option<Value>,
    /// Who made it (display name), if known.
    pub by: Option<String>,
    /// When (UTC ms), if known.
    pub at_ms: Option<i64>,
    /// Whether this version is the one in use on this device now.
    pub active: bool,
}

/// One record that has different versions.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionItem {
    /// Pass to [`Library::resolve_versions`].
    pub id: String,
    /// `song`, `arrangement`, `page`, `set`, `show`, `member`, `band`, `personal_content`,
    /// `asset`.
    pub record_type: String,
    pub record_id: String,
    /// Display name of the record (song title, set name, …).
    pub name: String,
    pub song_title: Option<String>,
    pub arrangement_name: Option<String>,
    pub page_number: Option<u32>,
    /// Field path in the record (`bpm`, `key/tonic`; empty = the whole item).
    pub field: String,
    pub difference: Difference,
    pub mine: Version,
    pub theirs: Version,
    /// Whether "mine" was made by this device's member (else it is just the active version).
    pub mine_is_own: bool,
    /// Whether [`VersionChoice::KeepBoth`] is possible.
    pub can_keep_both: bool,
}

/// Counts per record type.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeCounts {
    pub members: usize,
    pub songs: usize,
    pub arrangements: usize,
    pub pages: usize,
    pub sets: usize,
    pub shows: usize,
    pub personal_contents: usize,
}

impl From<RecordCounts> for TypeCounts {
    fn from(c: RecordCounts) -> Self {
        Self {
            members: c.members,
            songs: c.songs,
            arrangements: c.arrangements,
            pages: c.pages,
            sets: c.sets,
            shows: c.shows,
            personal_contents: c.personal_contents,
        }
    }
}

/// A named record (removal lists).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedRecord {
    pub record_type: String,
    pub record_id: String,
    pub name: String,
}

/// A sync stopped before removing many records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovalReview {
    /// Pass to [`Library::resolve_removals`].
    pub id: String,
    /// Who removed them (display name) and when (UTC ms).
    pub removed_by: String,
    pub removed_at_ms: i64,
    /// Records that would be removed, per type.
    pub removed: TypeCounts,
    /// Records of each type before.
    pub before: TypeCounts,
    /// The members, songs, sets and shows that would be removed (by name).
    pub records: Vec<NamedRecord>,
    /// The decision, once made (carried out by the next sync).
    pub decision: Option<RemovalChoice>,
}

/// Everything of a band that needs review.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewList {
    pub versions: Vec<VersionItem>,
    pub removals: Option<RemovalReview>,
}

/// Counts for the sync status ("2 songs have different versions – Review changes").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCounts {
    /// Records with different versions per type (a record counts once).
    pub versions: TypeCounts,
    /// Records with different versions in total (including the band record and assets).
    pub records_with_versions: usize,
    /// A sync stopped before removing many records and waits for a decision.
    pub removals_waiting: bool,
    /// The decision is made; the next sync carries it out.
    pub removals_decided: bool,
}

impl ReviewCounts {
    /// Whether anything waits for the musician.
    #[must_use]
    pub fn needs_review(&self) -> bool {
        self.records_with_versions > 0 || self.removals_waiting
    }
}

/// Result of [`Library::resolve_versions`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionResolution {
    /// The item was resolved before (or is gone): nothing changed.
    pub already_resolved: bool,
    /// The copy created by [`VersionChoice::KeepBoth`] (`record_type`, `record_id`).
    pub copy: Option<NamedRecord>,
    /// The undo entry of the change (`None`: no record changed).
    pub undo: Option<UndoEntry>,
}

// ------------------------------------------------------------------------------ stored JSON

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredAuthor {
    name: String,
    email: String,
    at_unix_s: i64,
}

impl From<&VersionAuthor> for StoredAuthor {
    fn from(a: &VersionAuthor) -> Self {
        Self {
            name: a.name.clone(),
            email: a.email.clone(),
            at_unix_s: a.at_unix_s,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Local,
    Remote,
}

/// `sync_review_items.item` (format owned by this module).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct StoredItem {
    record_type: String,
    record_id: String,
    path: String,
    difference: Difference,
    base: Option<Value>,
    local: Option<Value>,
    remote: Option<Value>,
    local_by: Option<StoredAuthor>,
    remote_by: Option<StoredAuthor>,
    /// Which side is this member's ("mine").
    mine: Side,
    mine_is_own: bool,
    entry: Value,
}

/// `sync_deletion_review.review` (format owned by this module).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredRemoval {
    removed_by: String,
    removed_at_unix_s: i64,
    removed: StoredCounts,
    before: StoredCounts,
    records: Vec<NamedRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct StoredCounts([usize; 7]);

impl From<RecordCounts> for StoredCounts {
    fn from(c: RecordCounts) -> Self {
        Self([
            c.members,
            c.songs,
            c.arrangements,
            c.pages,
            c.sets,
            c.shows,
            c.personal_contents,
        ])
    }
}

impl From<StoredCounts> for TypeCounts {
    fn from(StoredCounts(c): StoredCounts) -> Self {
        Self {
            members: c[0],
            songs: c[1],
            arrangements: c[2],
            pages: c[3],
            sets: c[4],
            shows: c[5],
            personal_contents: c[6],
        }
    }
}

fn codec(table: &'static str, column: &'static str, e: impl std::fmt::Display) -> StoreError {
    StoreError::Codec {
        table,
        column,
        detail: e.to_string(),
    }
}

fn to_json<T: Serialize>(
    v: &T,
    table: &'static str,
    column: &'static str,
) -> cs_store::Result<String> {
    serde_json::to_string(v).map_err(|e| codec(table, column, e))
}

// ------------------------------------------------------------------------------ record keys

fn key_type(key: &RecordKey) -> (&'static str, String) {
    match key {
        RecordKey::Band => ("band", String::new()),
        RecordKey::Member(id) => ("member", id.to_string()),
        RecordKey::Song(id) => ("song", id.to_string()),
        RecordKey::Arrangement(id) => ("arrangement", id.to_string()),
        RecordKey::Page(id) => ("page", id.to_string()),
        RecordKey::Set(id) => ("set", id.to_string()),
        RecordKey::Show(id) => ("show", id.to_string()),
        RecordKey::PersonalContent(id) => ("personal_content", id.to_string()),
        RecordKey::Asset(h) => ("asset", h.to_string()),
    }
}

fn parse_key(kind: &str, id: &str) -> Option<RecordKey> {
    Some(match kind {
        "band" => RecordKey::Band,
        "member" => RecordKey::Member(id.parse().ok()?),
        "song" => RecordKey::Song(id.parse().ok()?),
        "arrangement" => RecordKey::Arrangement(id.parse().ok()?),
        "page" => RecordKey::Page(id.parse().ok()?),
        "set" => RecordKey::Set(id.parse().ok()?),
        "show" => RecordKey::Show(id.parse().ok()?),
        "personal_content" => RecordKey::PersonalContent(id.parse().ok()?),
        "asset" => RecordKey::Asset(id.parse().ok()?),
        _ => return None,
    })
}

/// The outbox reference of a record (`None` for the band record: its ID is the band).
fn record_ref(band: BandId, key: &RecordKey) -> RecordRef {
    match key {
        RecordKey::Band => RecordRef::new(RecordType::Band, band),
        RecordKey::Member(id) => RecordRef::new(RecordType::Member, id),
        RecordKey::Song(id) => RecordRef::new(RecordType::Song, id),
        RecordKey::Arrangement(id) => RecordRef::new(RecordType::Arrangement, id),
        RecordKey::Page(id) => RecordRef::new(RecordType::Page, id),
        RecordKey::Set(id) => RecordRef::new(RecordType::Set, id),
        RecordKey::Show(id) => RecordRef::new(RecordType::Show, id),
        RecordKey::PersonalContent(id) => RecordRef::new(RecordType::PersonalContent, id),
        RecordKey::Asset(h) => RecordRef::new(RecordType::Asset, h),
    }
}

fn exists(lib: &BandLibrary, key: &RecordKey) -> bool {
    match key {
        RecordKey::Band => true,
        RecordKey::Member(id) => lib.members.iter().any(|r| r.id == *id),
        RecordKey::Song(id) => lib.songs.iter().any(|r| r.id == *id),
        RecordKey::Arrangement(id) => lib.arrangements.iter().any(|r| r.id == *id),
        RecordKey::Page(id) => lib.pages.iter().any(|r| r.id == *id),
        RecordKey::Set(id) => lib.sets.iter().any(|r| r.id == *id),
        RecordKey::Show(id) => lib.shows.iter().any(|r| r.id == *id),
        RecordKey::PersonalContent(id) => lib.personal_contents.iter().any(|r| r.id == *id),
        RecordKey::Asset(h) => lib.assets.iter().any(|r| r.hash == *h),
    }
}

/// Display names of a record in `lib` (name, song title, arrangement name, page number).
struct Names {
    name: String,
    song_title: Option<String>,
    arrangement_name: Option<String>,
    page_number: Option<u32>,
}

fn song_of(lib: &BandLibrary, id: SongId) -> Option<&Song> {
    lib.songs.iter().find(|s| s.id == id)
}

fn arrangement_of(lib: &BandLibrary, id: ArrangementId) -> Option<&Arrangement> {
    lib.arrangements.iter().find(|a| a.id == id)
}

fn names(lib: &BandLibrary, key: &RecordKey) -> Names {
    let plain = |name: String| Names {
        name,
        song_title: None,
        arrangement_name: None,
        page_number: None,
    };
    match key {
        RecordKey::Band => plain(lib.band.name.clone()),
        RecordKey::Member(id) => plain(
            lib.members
                .iter()
                .find(|m| m.id == *id)
                .map(|m| m.display_name.clone())
                .unwrap_or_default(),
        ),
        RecordKey::Song(id) => plain(
            song_of(lib, *id)
                .map(|s| s.title.clone())
                .unwrap_or_default(),
        ),
        RecordKey::Arrangement(id) => {
            let a = arrangement_of(lib, *id);
            let song = a
                .and_then(|a| song_of(lib, a.song_id))
                .map(|s| s.title.clone());
            Names {
                name: a.map(|a| a.name.clone()).unwrap_or_default(),
                song_title: song,
                arrangement_name: a.map(|a| a.name.clone()),
                page_number: None,
            }
        }
        RecordKey::Page(id) => {
            let a = lib
                .pages
                .iter()
                .find(|p| p.id == *id)
                .and_then(|p| arrangement_of(lib, p.arrangement_id));
            let song = a
                .and_then(|a| song_of(lib, a.song_id))
                .map(|s| s.title.clone());
            Names {
                name: song.clone().unwrap_or_default(),
                song_title: song,
                arrangement_name: a.map(|a| a.name.clone()),
                page_number: a
                    .and_then(|a| a.page_number(*id))
                    .map(std::num::NonZeroU32::get),
            }
        }
        RecordKey::Set(id) => plain(
            lib.sets
                .iter()
                .find(|s| s.id == *id)
                .map(|s| s.name.clone())
                .unwrap_or_default(),
        ),
        RecordKey::Show(id) => plain(
            lib.shows
                .iter()
                .find(|s| s.id == *id)
                .map(|s| s.name.clone())
                .unwrap_or_default(),
        ),
        RecordKey::PersonalContent(id) => {
            let c = lib.personal_contents.iter().find(|c| c.id == *id);
            let member = c
                .and_then(|c| lib.members.iter().find(|m| m.id == c.member_id))
                .map(|m| m.display_name.clone());
            let a = c.and_then(|c| arrangement_of(lib, c.arrangement_id));
            Names {
                name: member.unwrap_or_default(),
                song_title: a
                    .and_then(|a| song_of(lib, a.song_id))
                    .map(|s| s.title.clone()),
                arrangement_name: a.map(|a| a.name.clone()),
                page_number: None,
            }
        }
        RecordKey::Asset(h) => plain(
            lib.assets
                .iter()
                .find(|a| a.hash == *h)
                .map(|a| a.original_name.clone())
                .unwrap_or_default(),
        ),
    }
}

// -------------------------------------------------------------------- after a sync (refresh)

/// The stored form of the open entries; "mine" decided with `me` (the sync identity).
fn stored_items(
    conflicts: &[OpenConflict],
    me: &CommitIdentity,
) -> cs_store::Result<Vec<(String, String)>> {
    let mut out = Vec::with_capacity(conflicts.len());
    for c in conflicts {
        let is_me = |a: &Option<VersionAuthor>| a.as_ref().is_some_and(|a| a.email == me.email());
        let (local_me, remote_me) = (is_me(&c.local_by), is_me(&c.remote_by));
        let (mine, mine_is_own) = match (local_me, remote_me) {
            (false, true) => (Side::Remote, true),
            (true, false) => (Side::Local, true),
            _ => (Side::Local, false),
        };
        let (record_type, record_id) = key_type(&c.record);
        let item = StoredItem {
            record_type: record_type.to_owned(),
            record_id,
            path: c.path.clone(),
            difference: match c.kind {
                ConflictKind::Value => Difference::Changed,
                ConflictKind::DeleteEdit => Difference::RemovedAndChanged,
                ConflictKind::Order => Difference::Moved,
            },
            base: c.base.clone(),
            local: c.local.clone(),
            remote: c.remote.clone(),
            local_by: c.local_by.as_ref().map(StoredAuthor::from),
            remote_by: c.remote_by.as_ref().map(StoredAuthor::from),
            mine,
            mine_is_own,
            entry: c.entry.clone(),
        };
        out.push((c.id.clone(), to_json(&item, "sync_review_items", "item")?));
    }
    Ok(out)
}

/// The stored form of a deletion stop, with names from the library before the removal.
fn stored_removal(lib: Option<&BandLibrary>, r: &DeletionReview) -> StoredRemoval {
    let records = r
        .removed_records
        .iter()
        .filter(|k| {
            matches!(
                k,
                RecordKey::Member(_) | RecordKey::Song(_) | RecordKey::Set(_) | RecordKey::Show(_)
            )
        })
        .map(|k| {
            let (record_type, record_id) = key_type(k);
            NamedRecord {
                record_type: record_type.to_owned(),
                record_id,
                name: lib.map(|l| names(l, k).name).unwrap_or_default(),
            }
        })
        .collect();
    StoredRemoval {
        removed_by: r.removed_by.clone(),
        removed_at_unix_s: r.removed_at_unix_s,
        removed: r.removed.into(),
        before: r.before.into(),
        records,
    }
}

impl Library {
    /// Stores what a finished sync of `band` found for review (called by
    /// [`Library::sync_band`]): the open "different versions" of the band library head, and the
    /// deletion stop (`stop`) – or, after a sync that passed the guard (`passed`), that no stop
    /// is waiting any more.
    pub(crate) fn store_review_state(
        &self,
        band: BandId,
        conflicts: &[OpenConflict],
        me: &CommitIdentity,
        stop: Option<&DeletionReview>,
        passed: bool,
    ) -> cs_store::Result<()> {
        let items = stored_items(conflicts, me)?;
        let stop = stop.cloned();
        self.store.write(move |w| {
            w.replace_review_items(band, &items)?;
            if let Some(r) = &stop {
                let lib = if w.get_band(band)?.is_some() {
                    Some(w.load_library(band)?)
                } else {
                    None
                };
                let json = to_json(
                    &stored_removal(lib.as_ref(), r),
                    "sync_deletion_review",
                    "review",
                )?;
                w.put_deletion_review(band, r.remote.as_str(), &json)?;
            } else if passed {
                w.delete_deletion_review(band)?;
            }
            Ok(())
        })
    }
}

/// IDs of the resolved items of `band` (left out of the next export).
pub(crate) fn resolved_ids(r: &Reader<'_>, band: BandId) -> cs_store::Result<BTreeSet<String>> {
    Ok(r.list_review_items(band)?
        .into_iter()
        .filter(|i| i.resolution.is_some())
        .map(|i| i.item_id)
        .collect())
}

/// The review counts of `band` (sync status).
pub(crate) fn review_counts(r: &Reader<'_>, band: BandId) -> cs_store::Result<ReviewCounts> {
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut counts = ReviewCounts::default();
    for row in r.list_review_items(band)? {
        if row.resolution.is_some() {
            continue;
        }
        let Ok(item) = serde_json::from_str::<StoredItem>(&row.item) else {
            continue;
        };
        if !seen.insert((item.record_type.clone(), item.record_id.clone())) {
            continue;
        }
        counts.records_with_versions += 1;
        let v = &mut counts.versions;
        match item.record_type.as_str() {
            "member" => v.members += 1,
            "song" => v.songs += 1,
            "arrangement" => v.arrangements += 1,
            "page" => v.pages += 1,
            "set" => v.sets += 1,
            "show" => v.shows += 1,
            "personal_content" => v.personal_contents += 1,
            _ => {}
        }
    }
    if let Some(stop) = r.get_deletion_review(band)? {
        counts.removals_waiting = stop.decision.is_none();
        counts.removals_decided = stop.decision.is_some();
    }
    Ok(counts)
}

/// The decision stored for a deletion stop of `band`, as the sync's review answer.
pub(crate) fn stored_decision(
    r: &Reader<'_>,
    band: BandId,
) -> cs_store::Result<Option<cs_sync::ReviewDecision>> {
    let Some(row) = r.get_deletion_review(band)? else {
        return Ok(None);
    };
    let (Some(decision), Ok(remote)) = (row.decision, row.review_id.parse()) else {
        return Ok(None);
    };
    Ok(Some(cs_sync::ReviewDecision {
        remote,
        apply_deletions: decision == DeletionDecision::Apply,
    }))
}

// ----------------------------------------------------------------------------------- listing

fn version(v: Option<&Value>, by: Option<&StoredAuthor>, active: bool) -> Version {
    Version {
        value: v.cloned(),
        by: by.map(|a| a.name.clone()),
        at_ms: by.map(|a| a.at_unix_s.saturating_mul(1000)),
        active,
    }
}

fn can_keep_both(item: &StoredItem) -> bool {
    let whole_removed = item.path.is_empty() && (item.local.is_none() || item.remote.is_none());
    !whole_removed
        && matches!(
            item.record_type.as_str(),
            "song" | "arrangement" | "page" | "set" | "show"
        )
}

impl Library {
    /// Everything of `band` that needs review: open "different versions" (oldest first) and
    /// a sync stopped by many removals.
    pub fn review_items(&self, band: BandId) -> Result<ReviewList, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let lib = r.load_library(band)?;
                let mut versions = Vec::new();
                for row in r.list_review_items(band)? {
                    if row.resolution.is_some() {
                        continue;
                    }
                    let item: StoredItem = serde_json::from_str(&row.item)
                        .map_err(|e| codec("sync_review_items", "item", e))?;
                    let Some(key) = parse_key(&item.record_type, &item.record_id) else {
                        continue;
                    };
                    let n = names(&lib, &key);
                    let local = version(item.local.as_ref(), item.local_by.as_ref(), true);
                    let remote = version(item.remote.as_ref(), item.remote_by.as_ref(), false);
                    let (mine, theirs) = match item.mine {
                        Side::Local => (local, remote),
                        Side::Remote => (remote, local),
                    };
                    versions.push(VersionItem {
                        id: row.item_id,
                        record_type: item.record_type.clone(),
                        record_id: item.record_id.clone(),
                        name: n.name,
                        song_title: n.song_title,
                        arrangement_name: n.arrangement_name,
                        page_number: n.page_number,
                        field: item.path.clone(),
                        difference: item.difference,
                        mine,
                        theirs,
                        mine_is_own: item.mine_is_own,
                        can_keep_both: can_keep_both(&item),
                    });
                }
                let removals = match r.get_deletion_review(band)? {
                    None => None,
                    Some(row) => {
                        let s: StoredRemoval = serde_json::from_str(&row.review)
                            .map_err(|e| codec("sync_deletion_review", "review", e))?;
                        Some(RemovalReview {
                            id: row.review_id,
                            removed_by: s.removed_by,
                            removed_at_ms: s.removed_at_unix_s.saturating_mul(1000),
                            removed: s.removed.into(),
                            before: s.before.into(),
                            records: s.records,
                            decision: row.decision.map(|d| match d {
                                DeletionDecision::Apply => RemovalChoice::Accept,
                                DeletionDecision::Keep => RemovalChoice::Restore,
                            }),
                        })
                    }
                };
                Ok(Ok(ReviewList { versions, removals }))
            })
            .map_err(read_error)?
    }

    /// The review counts of `band` (also part of [`Library::sync_status`]).
    pub fn review_counts(&self, band: BandId) -> Result<ReviewCounts, LibraryError> {
        self.store
            .read(|r| review_counts(r, band))
            .map_err(read_error)
    }

    // ------------------------------------------------------------------------- resolving

    /// Resolves the "different versions" item `item_id` of `band` with `choice`
    /// ([`VersionChoice::KeepBoth`]: `copy_name` names the copy of a song, arrangement, set
    /// or show; default: the same name). One transaction: record changes (removed records to
    /// the trash), outbox rows, undo entry and the resolution. Idempotent.
    ///
    /// Errors: [`LibraryError::InvalidArgument`] (keep both not possible for this item, bad
    /// ID), [`LibraryError::NotFound`] (the item's record was removed meanwhile – restore it
    /// from the trash first), [`LibraryError::InUse`] (removing it would break sets, shows
    /// or other records), [`LibraryError::Refused`] (the other version is not valid).
    pub fn resolve_versions(
        &self,
        band: BandId,
        item_id: &str,
        choice: VersionChoice,
        copy_name: Option<&str>,
    ) -> Result<VersionResolution, LibraryError> {
        if item_id.len() != 64 || !item_id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(LibraryError::InvalidArgument("unknown review item".into()));
        }
        let item_id = item_id.to_ascii_lowercase();
        let copy_name = copy_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        self.store
            .write(move |w| resolve_in(w, band, &item_id, choice, copy_name.as_deref()))
            .map_err(edit_error)?
    }

    /// Decides about the sync of `band` stopped by many removals (`review_id` from
    /// [`RemovalReview::id`]): the next sync applies the removals (to the trash) or keeps the
    /// records and sends them back. Recorded with an outbox row in one transaction; may be
    /// changed until that sync ran. Returns `false` if there is no such stop (carried out
    /// already, or replaced by a newer one – list again).
    pub fn resolve_removals(
        &self,
        band: BandId,
        review_id: &str,
        choice: RemovalChoice,
    ) -> Result<bool, LibraryError> {
        let review_id = review_id.to_owned();
        self.store
            .write(move |w| {
                let Some(row) = w.get_deletion_review(band)? else {
                    return Ok(false);
                };
                if row.review_id != review_id {
                    return Ok(false);
                }
                let decision = match choice {
                    RemovalChoice::Accept => DeletionDecision::Apply,
                    RemovalChoice::Restore => DeletionDecision::Keep,
                };
                if row.decision == Some(decision) {
                    return Ok(true);
                }
                w.decide_deletion_review(band, &review_id, decision)?;
                // The decision is a change for the band library: "changes pending" until the
                // sync carried it out.
                w.record_pending_change(
                    band,
                    &RecordRef::new(RecordType::Band, band),
                    PendingChange::Upsert,
                )?;
                Ok(true)
            })
            .map_err(edit_error)
    }
}

fn already() -> VersionResolution {
    VersionResolution {
        already_resolved: true,
        copy: None,
        undo: None,
    }
}

fn open_conflict(key: RecordKey, item: &StoredItem, id: &str) -> OpenConflict {
    OpenConflict {
        id: id.to_owned(),
        record: key,
        path: item.path.clone(),
        kind: match item.difference {
            Difference::Changed => ConflictKind::Value,
            Difference::RemovedAndChanged => ConflictKind::DeleteEdit,
            Difference::Moved => ConflictKind::Order,
        },
        base: item.base.clone(),
        local: item.local.clone(),
        remote: item.remote.clone(),
        local_by: None,
        remote_by: None,
        entry: item.entry.clone(),
    }
}

/// The resolution inside the write transaction. Everything is checked before the first write.
fn resolve_in(
    w: &Writer<'_>,
    band: BandId,
    item_id: &str,
    choice: VersionChoice,
    copy_name: Option<&str>,
) -> cs_store::Result<Result<VersionResolution, LibraryError>> {
    if w.get_band(band)?.is_none() {
        return Ok(Err(LibraryError::UnknownBand(band)));
    }
    let Some(row) = w.get_review_item(band, item_id)? else {
        return Ok(Ok(already())); // gone: resolved here or on another device
    };
    if row.resolution.is_some() {
        return Ok(Ok(already()));
    }
    let item: StoredItem =
        serde_json::from_str(&row.item).map_err(|e| codec("sync_review_items", "item", e))?;
    let Some(key) = parse_key(&item.record_type, &item.record_id) else {
        return Ok(Err(LibraryError::Failed("unreadable review item".into())));
    };
    if choice == VersionChoice::KeepBoth && !can_keep_both(&item) {
        return Ok(Err(LibraryError::InvalidArgument(
            "both versions cannot be kept for this item".into(),
        )));
    }
    let lib = w.load_library(band)?;
    if !exists(&lib, &key) {
        return Ok(Err(LibraryError::NotFound(
            "the item was removed meanwhile; restore it from the deleted items first".into(),
        )));
    }
    let conflict = open_conflict(key.clone(), &item, item_id);
    // The merge left the local side active: only the remote side needs applying.
    let apply_other = match choice {
        VersionChoice::KeepMine => item.mine == Side::Remote,
        VersionChoice::KeepTheirs => item.mine == Side::Local,
        VersionChoice::KeepBoth => false,
    };
    let removes_record = apply_other && item.path.is_empty() && item.remote.is_none();
    let mut copy = None;
    let target = if removes_record {
        match without_record(&lib, &key) {
            Ok(t) => t,
            Err(e) => return Ok(Err(e)),
        }
    } else if apply_other {
        match with_other_version(&lib, &conflict) {
            Ok(t) => t,
            Err(e) => return Ok(Err(review_error(&e))),
        }
    } else if choice == VersionChoice::KeepBoth {
        let other = match with_other_version(&lib, &conflict) {
            Ok(t) => t,
            Err(e) => return Ok(Err(review_error(&e))),
        };
        match with_copy(&lib, &other, &key, copy_name) {
            Some((t, c)) => {
                copy = Some(c);
                t
            }
            None => {
                return Ok(Err(LibraryError::InvalidArgument(
                    "both versions cannot be kept for this item".into(),
                )));
            }
        }
    } else {
        lib.clone()
    };
    if let Err(errs) = target.validate_integrity() {
        return Ok(Err(LibraryError::InUse {
            message: format!(
                "this change would break other items in the library ({} problems)",
                errs.len()
            ),
            usage: Box::default(),
        }));
    }
    let (before, after) = diff(&lib, &target);
    let (action, subject) = action_for(&lib, &target, &key, removes_record, copy.as_ref());
    let undo = commit_edit(w, band, action, &subject, before, after)?;
    if exists(&target, &key) {
        // The entry leaves the band library with the next export, even if no field changed.
        w.record_pending_change(band, &record_ref(band, &key), PendingChange::Upsert)?;
    }
    w.resolve_review_item(band, item_id, choice.code())?;
    Ok(Ok(VersionResolution {
        already_resolved: false,
        copy: copy.map(|k| {
            let (t, id) = key_type(&k);
            NamedRecord {
                record_type: t.to_owned(),
                record_id: id,
                name: names(&target, &k).name,
            }
        }),
        undo,
    }))
}

fn review_error(e: &ReviewError) -> LibraryError {
    match e {
        ReviewError::RecordMissing => LibraryError::NotFound(
            "the item was removed meanwhile; restore it from the deleted items first".into(),
        ),
        ReviewError::Invalid(_) => {
            LibraryError::Refused("the other version cannot be used in this library".into())
        }
    }
}

/// `lib` without the record `key` and the records it owns (a song's arrangements and their
/// pages and personal content; an arrangement's pages and personal content; a page's place in
/// its arrangement; a set's slots in shows; a member's personal content).
fn without_record(lib: &BandLibrary, key: &RecordKey) -> Result<BandLibrary, LibraryError> {
    let mut t = lib.clone();
    let drop_arrangements = |t: &mut BandLibrary, ids: &BTreeSet<ArrangementId>| {
        t.arrangements.retain(|a| !ids.contains(&a.id));
        t.pages.retain(|p| !ids.contains(&p.arrangement_id));
        t.personal_contents
            .retain(|c| !ids.contains(&c.arrangement_id));
    };
    match key {
        RecordKey::Song(id) => {
            t.songs.retain(|s| s.id != *id);
            let ids = lib
                .arrangements
                .iter()
                .filter(|a| a.song_id == *id)
                .map(|a| a.id)
                .collect();
            drop_arrangements(&mut t, &ids);
        }
        RecordKey::Arrangement(id) => drop_arrangements(&mut t, &BTreeSet::from([*id])),
        RecordKey::Page(id) => {
            t.pages.retain(|p| p.id != *id);
            for a in &mut t.arrangements {
                a.page_ids.retain(|p| p != id);
            }
        }
        RecordKey::Set(id) => {
            t.sets.retain(|s| s.id != *id);
            for show in &mut t.shows {
                show.sets.retain(|s| s.set_id != *id);
            }
        }
        RecordKey::Show(id) => t.shows.retain(|s| s.id != *id),
        RecordKey::Member(id) => {
            t.members.retain(|m| m.id != *id);
            t.personal_contents.retain(|c| c.member_id != *id);
        }
        RecordKey::PersonalContent(id) => t.personal_contents.retain(|c| c.id != *id),
        RecordKey::Band | RecordKey::Asset(_) => {
            return Err(LibraryError::Refused(
                "this item cannot be removed here".into(),
            ));
        }
    }
    Ok(t)
}

/// `lib` plus a copy of record `key` as it is in `other` (new IDs; a page right after the
/// original). Returns the copy's key. `None` for record types without copies.
fn with_copy(
    lib: &BandLibrary,
    other: &BandLibrary,
    key: &RecordKey,
    name: Option<&str>,
) -> Option<(BandLibrary, RecordKey)> {
    let mut t = lib.clone();
    // Copies of arrangements (with their pages) for `song`.
    let copy_arrangement =
        |t: &mut BandLibrary, a: &Arrangement, song: SongId, name: Option<&str>| -> ArrangementId {
            let new_id = ArrangementId::new_v7();
            let mut page_ids = Vec::with_capacity(a.page_ids.len());
            for pid in &a.page_ids {
                if let Some(p) = lib.pages.iter().find(|p| p.id == *pid) {
                    let mut copy = Page {
                        id: PageId::new_v7(),
                        arrangement_id: new_id,
                        ..p.clone()
                    };
                    copy.canonicalize();
                    page_ids.push(copy.id);
                    t.pages.push(copy);
                }
            }
            t.arrangements.push(Arrangement {
                id: new_id,
                song_id: song,
                name: name.map_or_else(|| a.name.clone(), str::to_owned),
                page_ids,
                ..a.clone()
            });
            new_id
        };
    let copy_key = match key {
        RecordKey::Song(id) => {
            let s = other.songs.iter().find(|s| s.id == *id)?;
            let new_song = SongId::new_v7();
            let mut default = None;
            for a in lib.arrangements.iter().filter(|a| a.song_id == *id) {
                let n = copy_arrangement(&mut t, a, new_song, None);
                if a.id == s.default_arrangement_id {
                    default = Some(n);
                }
            }
            t.songs.push(Song {
                id: new_song,
                title: name.map_or_else(|| s.title.clone(), str::to_owned),
                default_arrangement_id: default?,
                ..s.clone()
            });
            RecordKey::Song(new_song)
        }
        RecordKey::Arrangement(id) => {
            let a = other.arrangements.iter().find(|a| a.id == *id)?;
            RecordKey::Arrangement(copy_arrangement(&mut t, a, a.song_id, name))
        }
        RecordKey::Page(id) => {
            let p = other.pages.iter().find(|p| p.id == *id)?;
            let mut copy = Page {
                id: PageId::new_v7(),
                ..p.clone()
            };
            copy.canonicalize();
            let a = t
                .arrangements
                .iter_mut()
                .find(|a| a.id == p.arrangement_id)?;
            let at = a
                .page_ids
                .iter()
                .position(|x| x == id)
                .map_or(a.page_ids.len(), |i| i + 1);
            a.page_ids.insert(at, copy.id);
            let k = RecordKey::Page(copy.id);
            t.pages.push(copy);
            k
        }
        RecordKey::Set(id) => {
            let s = other.sets.iter().find(|s| s.id == *id)?;
            let copy = Set {
                id: SetId::new_v7(),
                name: name.map_or_else(|| s.name.clone(), str::to_owned),
                entries: s
                    .entries
                    .iter()
                    .map(|e| SetEntry {
                        id: SetEntryId::new_v7(),
                        ..e.clone()
                    })
                    .collect(),
                ..s.clone()
            };
            let k = RecordKey::Set(copy.id);
            t.sets.push(copy);
            k
        }
        RecordKey::Show(id) => {
            let s = other.shows.iter().find(|s| s.id == *id)?;
            let copy = Show {
                id: ShowId::new_v7(),
                name: name.map_or_else(|| s.name.clone(), str::to_owned),
                sets: s
                    .sets
                    .iter()
                    .map(|e| ShowSetEntry {
                        id: ShowSetEntryId::new_v7(),
                        ..e.clone()
                    })
                    .collect(),
                ..s.clone()
            };
            let k = RecordKey::Show(copy.id);
            t.shows.push(copy);
            k
        }
        _ => return None,
    };
    Some((t, copy_key))
}

/// The records that differ between `from` and `to`: (`before`, `after`) for the journal.
fn diff(from: &BandLibrary, to: &BandLibrary) -> (RecordSet, RecordSet) {
    fn split<T: Clone + PartialEq, K: Ord>(
        from: &[T],
        to: &[T],
        key: impl Fn(&T) -> K,
    ) -> (Vec<T>, Vec<T>) {
        let a: BTreeMap<K, &T> = from.iter().map(|r| (key(r), r)).collect();
        let b: BTreeMap<K, &T> = to.iter().map(|r| (key(r), r)).collect();
        let before = from
            .iter()
            .filter(|r| b.get(&key(r)).copied() != Some(*r))
            .cloned()
            .collect();
        let after = to
            .iter()
            .filter(|r| a.get(&key(r)).copied() != Some(*r))
            .cloned()
            .collect();
        (before, after)
    }
    let mut before = RecordSet::default();
    let mut after = RecordSet::default();
    if from.band != to.band {
        before.bands = vec![from.band.clone()];
        after.bands = vec![to.band.clone()];
    }
    (before.members, after.members) = split(&from.members, &to.members, |r| r.id);
    (before.songs, after.songs) = split(&from.songs, &to.songs, |r| r.id);
    (before.arrangements, after.arrangements) =
        split(&from.arrangements, &to.arrangements, |r| r.id);
    (before.pages, after.pages) = split(&from.pages, &to.pages, |r| r.id);
    (before.personal_contents, after.personal_contents) =
        split(&from.personal_contents, &to.personal_contents, |r| r.id);
    (before.sets, after.sets) = split(&from.sets, &to.sets, |r| r.id);
    (before.shows, after.shows) = split(&from.shows, &to.shows, |r| r.id);
    (before.assets, after.assets) = split(&from.assets, &to.assets, |r| r.hash.clone());
    (before, after)
}

/// The undo action and subject of a resolution: the matching delete (trash), duplicate or
/// update action of the record type.
fn action_for(
    lib: &BandLibrary,
    target: &BandLibrary,
    key: &RecordKey,
    removes: bool,
    copy: Option<&RecordKey>,
) -> (EditAction, Subject) {
    let song_subject =
        |l: &BandLibrary, id: SongId| song_of(l, id).map_or_else(Subject::empty, Subject::song);
    let arr_subject =
        |l: &BandLibrary, id: ArrangementId, page: Option<PageId>| match arrangement_of(l, id)
            .and_then(|a| song_of(l, a.song_id).map(|s| (s, a)))
        {
            Some((s, a)) if page.is_some() => Subject::page(s, a, page),
            Some((s, a)) => Subject::arrangement(s, a),
            None => Subject::empty(),
        };
    let src = if removes { lib } else { target };
    match (key, removes, copy) {
        (RecordKey::Song(id), true, _) => (EditAction::DeleteSong, song_subject(src, *id)),
        (RecordKey::Song(_), false, Some(RecordKey::Song(c))) => {
            (EditAction::CreateSong, song_subject(src, *c))
        }
        (RecordKey::Song(id), _, _) => (EditAction::UpdateSong, song_subject(src, *id)),
        (RecordKey::Arrangement(id), true, _) => {
            (EditAction::DeleteArrangement, arr_subject(src, *id, None))
        }
        (RecordKey::Arrangement(_), false, Some(RecordKey::Arrangement(c))) => {
            (EditAction::DuplicateArrangement, arr_subject(src, *c, None))
        }
        (RecordKey::Arrangement(id), _, _) => {
            (EditAction::UpdateArrangement, arr_subject(src, *id, None))
        }
        (RecordKey::Page(id), removes, copy) => {
            let page = match copy {
                Some(RecordKey::Page(c)) => *c,
                _ => *id,
            };
            let arr = src
                .pages
                .iter()
                .find(|p| p.id == page)
                .map(|p| p.arrangement_id);
            let subject = arr.map_or_else(Subject::empty, |a| arr_subject(src, a, Some(page)));
            let action = match (removes, copy) {
                (true, _) => EditAction::DeletePage,
                (false, Some(_)) => EditAction::DuplicatePage,
                _ => EditAction::UpdatePage,
            };
            (action, subject)
        }
        (RecordKey::Set(id), removes, copy) => {
            let id = match copy {
                Some(RecordKey::Set(c)) => *c,
                _ => *id,
            };
            let subject = src
                .sets
                .iter()
                .find(|s| s.id == id)
                .map_or_else(Subject::empty, |s| Subject::set(s, None));
            let action = match (removes, copy) {
                (true, _) => EditAction::DeleteSet,
                (false, Some(_)) => EditAction::DuplicateSet,
                _ => EditAction::UpdateSet,
            };
            (action, subject)
        }
        (RecordKey::Show(id), removes, copy) => {
            let id = match copy {
                Some(RecordKey::Show(c)) => *c,
                _ => *id,
            };
            let subject = src
                .shows
                .iter()
                .find(|s| s.id == id)
                .map_or_else(Subject::empty, |s| Subject::show(s, None));
            let action = match (removes, copy) {
                (true, _) => EditAction::DeleteShow,
                (false, Some(_)) => EditAction::DuplicateShow,
                _ => EditAction::UpdateShow,
            };
            (action, subject)
        }
        (RecordKey::Member(id), removes, _) => (
            if removes {
                EditAction::DeleteMember
            } else {
                EditAction::UpdateMember
            },
            src.members
                .iter()
                .find(|m| m.id == *id)
                .map_or_else(Subject::empty, Subject::member),
        ),
        (RecordKey::PersonalContent(id), removes, _) => (
            if removes {
                EditAction::DeletePersonalContent
            } else {
                EditAction::UpdatePersonalContent
            },
            src.personal_contents
                .iter()
                .find(|c| c.id == *id)
                .and_then(|c| src.members.iter().find(|m| m.id == c.member_id))
                .map_or_else(Subject::empty, Subject::member),
        ),
        (RecordKey::Band | RecordKey::Asset(_), _, _) => {
            (EditAction::UpdateBandSettings, Subject::band(&src.band))
        }
    }
}
