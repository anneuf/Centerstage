//! Import preview and selective commit (M3.2b; owner decision: re-importing a band folder never
//! overwrites local records without asking; musicians may import a part of a folder).
//!
//! # Items
//!
//! The preview groups the records into musician-facing **items** with stable IDs
//! (`"<kind>:<record id>"`):
//!
//! - `band:<id>` – the band record (name, settings incl. voice palette, locale, key notation);
//! - `member:<id>` – one band member;
//! - `song:<id>` – a song **with** its arrangements, their pages and the personal content
//!   attached to those arrangements (assets follow the records that use them);
//! - `set:<id>`, `show:<id>`.
//!
//! Each item has a status against the local library ([`ItemStatus`]): `new`, `unchanged`,
//! `changed` (with a [`ChangeSummary`]) or `local_only` (in the library, not in the folder;
//! informational – an import never deletes anything).
//!
//! # Selection rules
//!
//! - Selected `new` items are inserted. Selected `unchanged` items need nothing.
//! - Selected `changed` items need a [`Resolution`]; none means `keep_local` (never overwrite
//!   without an explicit choice). `take_incoming` replaces the record(s) with the folder's
//!   version; `keep_both` (songs only) stores the folder's version as a copy with new IDs and
//!   the title suffix of the selection, the local song stays as it is.
//! - `take_incoming` of a song never deletes local children: local arrangements and personal
//!   content missing from the folder stay; a local page missing from the folder's version of
//!   its arrangement stays **at the end** of that arrangement's page list
//!   ([`SelectionOutcome::kept_local_pages`]).
//! - Dependencies (`needs`): a song needs the members its personal content belongs to, a set
//!   its songs, a show its sets. Dependencies with status `new` are **included automatically**
//!   ([`SelectionOutcome::auto_included`]; shown in the preview as `needed_by`). If the band
//!   is not in the library yet, the band item is always included. Dependencies that are
//!   `changed` are never changed implicitly: if the selection only works with their folder
//!   version (e.g. a set uses an arrangement the local song does not have, a page uses a voice
//!   the local band settings lack), the commit is refused with the inconsistencies listed.
//! - `local_only` or unknown item IDs, duplicates, and `keep_both` for anything but a changed
//!   song refuse the selection.
//! - The preview carries a `revision` (hash of the local library and the folder's records);
//!   the commit refuses if either changed since the preview, and checks again inside the
//!   write transaction, so a choice is never applied to records the user has not seen.
//!
//! Atomicity is that of [`super::PreparedImport::commit`]: assets staged and verified first,
//! one DB transaction for all records, rollback of added asset files on any failure.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash};
use cs_domain::band::{Band, BandMember};
use cs_domain::id::{
    ArrangementId, BandId, MemberId, PageId, PersonalContentId, SetId, ShowId, SongId,
};
use cs_domain::library::BandLibrary;
use cs_domain::page::Page;
use cs_domain::personal::{PersonalBody, PersonalContent, PersonalScope};
use cs_domain::set::Set;
use cs_domain::show::Show;
use cs_domain::song::{MAX_TITLE_CHARS, Song};
use cs_store::{Store, StoreError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    BandEntry, ImportFailure, ImportReport, LibrarySummary, PreparedImport, UnfitPage, push_capped,
    stage_assets, unfit_pages,
};

/// Kind of an import item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Band,
    Member,
    Song,
    Set,
    Show,
}

/// Status of an item against the local library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    /// In the folder, not in the library.
    New,
    /// Identical in both.
    Unchanged,
    /// In both, different.
    Changed,
    /// In the library, not in the folder (never deleted by an import).
    LocalOnly,
}

/// What to do with a `changed` item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// Replace the local version with the folder's version.
    TakeIncoming,
    /// Leave the local version as it is (the default).
    KeepLocal,
    /// Songs only: store the folder's version as a copy (new IDs, title suffix).
    KeepBoth,
}

/// Child record kinds counted in a [`ChildChanges`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildKind {
    Arrangement,
    Page,
    PersonalContent,
    SetEntry,
    ShowSet,
}

/// Differences of one child kind (counts by record ID).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChildChanges {
    pub kind: ChildKind,
    /// In the folder only.
    pub added: usize,
    /// In both, different.
    pub changed: usize,
    /// In the library only.
    pub local_only: usize,
    /// Same children in another order (set entries, show sets).
    pub reordered: bool,
}

/// Compact difference of a `changed` item (no content): the record's top-level fields that
/// differ (serialized field names of the domain contract, e.g. `title`, `artist`, `settings`)
/// and the child kinds that differ. The UI turns these into localized text ("title",
/// "2 pages changed").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSummary {
    pub fields: Vec<String>,
    pub children: Vec<ChildChanges>,
}

/// What a song item contains (folder version; local version for `local_only`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongContents {
    pub arrangements: usize,
    pub pages: usize,
    pub personal_contents: usize,
    /// Distinct assets used by the pages and personal content.
    pub assets: usize,
}

/// One item of the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewItem {
    /// Stable ID, `"<kind>:<record id>"`.
    pub id: String,
    pub kind: ItemKind,
    /// Title or name (folder version; local version for `local_only`).
    pub label: String,
    pub status: ItemStatus,
    /// Only for `changed`.
    pub changes: Option<ChangeSummary>,
    /// Item IDs this item needs (folder version).
    pub needs: Vec<String>,
    /// Item IDs (folder) that need this item.
    pub needed_by: Vec<String>,
    /// Songs only.
    pub contents: Option<SongContents>,
}

/// Item counts of one group by status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupCounts {
    pub new: usize,
    pub unchanged: usize,
    pub changed: usize,
    pub local_only: usize,
}

/// One group of items, ordered by label (case-insensitive), then ID.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewGroup {
    pub items: Vec<PreviewItem>,
    pub counts: GroupCounts,
}

/// The result of [`PreparedImport::preview`]: what an import of the folder would do.
/// (Serialize only: an output type.)
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub band: BandEntry,
    /// `false`: the band is not in the library yet (everything is `new`).
    pub band_exists_locally: bool,
    /// Pass back in [`ImportSelection::revision`].
    pub revision: String,
    pub band_settings: PreviewGroup,
    pub members: PreviewGroup,
    pub songs: PreviewGroup,
    pub sets: PreviewGroup,
    pub shows: PreviewGroup,
    /// Harmless repository issues.
    pub warnings: Vec<String>,
    /// Pages of the folder that fail the fit gate (ADR-0013; whatever their item's status):
    /// they would be imported (never discarded) but block loading a show that uses them until
    /// fixed in the page editor ([`super`] module docs).
    pub unfit_pages: Vec<UnfitPage>,
}

/// One selected item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedItem {
    pub id: String,
    /// For `changed` items; none = `keep_local`. Ignored for `new`/`unchanged` items.
    #[serde(default)]
    pub resolution: Option<Resolution>,
}

/// What to import (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSelection {
    /// [`ImportPreview::revision`] of the preview the user chose from.
    pub revision: String,
    pub items: Vec<SelectedItem>,
    /// Appended to the title of `keep_both` copies (localized by the UI, e.g. " (imported)").
    /// Required if any item uses `keep_both`.
    #[serde(default)]
    pub copy_title_suffix: Option<String>,
}

/// What a selective import did, by item.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionOutcome {
    /// `new` items inserted (selected or auto-included).
    pub added: usize,
    /// `changed` items replaced by the folder's version (`take_incoming`).
    pub replaced: usize,
    /// `changed` items left as they are (`keep_local`).
    pub kept_local: usize,
    /// `changed` songs stored as a copy (`keep_both`).
    pub copied: usize,
    /// Selected items that were already identical.
    pub unchanged: usize,
    /// Folder items not selected (nothing written for them).
    pub not_selected: usize,
    /// Item IDs included because a selected item needs them.
    pub auto_included: Vec<String>,
    /// Local pages kept at the end of an arrangement replaced by `take_incoming`.
    pub kept_local_pages: usize,
}

// ---------------------------------------------------------------------------------------------
// Items and bundles

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ItemKey {
    Band(BandId),
    Member(MemberId),
    Song(SongId),
    Set(SetId),
    Show(ShowId),
}

impl ItemKey {
    fn kind(self) -> ItemKind {
        match self {
            Self::Band(_) => ItemKind::Band,
            Self::Member(_) => ItemKind::Member,
            Self::Song(_) => ItemKind::Song,
            Self::Set(_) => ItemKind::Set,
            Self::Show(_) => ItemKind::Show,
        }
    }

    fn id(self) -> String {
        match self {
            Self::Band(id) => format!("band:{id}"),
            Self::Member(id) => format!("member:{id}"),
            Self::Song(id) => format!("song:{id}"),
            Self::Set(id) => format!("set:{id}"),
            Self::Show(id) => format!("show:{id}"),
        }
    }

    fn parse(s: &str) -> Option<Self> {
        let (kind, id) = s.split_once(':')?;
        Some(match kind {
            "band" => Self::Band(id.parse().ok()?),
            "member" => Self::Member(id.parse().ok()?),
            "song" => Self::Song(id.parse().ok()?),
            "set" => Self::Set(id.parse().ok()?),
            "show" => Self::Show(id.parse().ok()?),
            _ => return None,
        })
    }
}

/// A song with its arrangements, their pages and personal content.
struct Bundle<'a> {
    song: &'a Song,
    arrangements: Vec<&'a Arrangement>,
    pages: Vec<&'a Page>,
    personal: Vec<&'a PersonalContent>,
}

impl Bundle<'_> {
    fn asset_refs(&self) -> BTreeSet<&AssetHash> {
        let mut out = BTreeSet::new();
        for p in &self.pages {
            out.extend(p.document.asset_refs());
        }
        for c in &self.personal {
            out.extend(personal_asset_refs(c));
        }
        out
    }
}

fn personal_asset_refs(c: &PersonalContent) -> Vec<&AssetHash> {
    match &c.body {
        PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => doc.asset_refs(),
        PersonalBody::PdfView(v) => vec![&v.asset],
        PersonalBody::ChordPro(_) => Vec::new(),
    }
}

fn bundles(lib: &BandLibrary) -> BTreeMap<SongId, Bundle<'_>> {
    let mut out: BTreeMap<SongId, Bundle<'_>> = lib
        .songs
        .iter()
        .map(|s| {
            (
                s.id,
                Bundle {
                    song: s,
                    arrangements: Vec::new(),
                    pages: Vec::new(),
                    personal: Vec::new(),
                },
            )
        })
        .collect();
    let mut song_of: BTreeMap<ArrangementId, SongId> = BTreeMap::new();
    for a in &lib.arrangements {
        if let Some(b) = out.get_mut(&a.song_id) {
            b.arrangements.push(a);
            song_of.insert(a.id, a.song_id);
        }
    }
    for p in &lib.pages {
        if let Some(b) = song_of.get(&p.arrangement_id).and_then(|s| out.get_mut(s)) {
            b.pages.push(p);
        }
    }
    for c in &lib.personal_contents {
        if let Some(b) = song_of.get(&c.arrangement_id).and_then(|s| out.get_mut(s)) {
            b.personal.push(c);
        }
    }
    out
}

/// Top-level serialized fields that differ (`skip`: child collections compared separately).
fn diff_fields<T: Serialize>(local: &T, incoming: &T, skip: &[&str]) -> Vec<String> {
    let (Ok(serde_json::Value::Object(l)), Ok(serde_json::Value::Object(i))) =
        (serde_json::to_value(local), serde_json::to_value(incoming))
    else {
        return vec!["record".into()];
    };
    let keys: BTreeSet<&String> = l.keys().chain(i.keys()).collect();
    keys.into_iter()
        .filter(|k| !skip.contains(&k.as_str()) && l.get(*k) != i.get(*k))
        .cloned()
        .collect()
}

fn diff_children<T: PartialEq, K: Ord + Copy>(
    kind: ChildKind,
    local: &[&T],
    incoming: &[&T],
    key: impl Fn(&T) -> K,
    ordered: bool,
) -> Option<ChildChanges> {
    let l: BTreeMap<K, &T> = local.iter().map(|x| (key(x), *x)).collect();
    let i: BTreeMap<K, &T> = incoming.iter().map(|x| (key(x), *x)).collect();
    let added = i.keys().filter(|k| !l.contains_key(k)).count();
    let local_only = l.keys().filter(|k| !i.contains_key(k)).count();
    let changed = i
        .iter()
        .filter(|(k, v)| l.get(k).is_some_and(|lv| lv != *v))
        .count();
    let reordered = ordered
        && added == 0
        && local_only == 0
        && !local
            .iter()
            .map(|x| key(x))
            .eq(incoming.iter().map(|x| key(x)));
    (added + changed + local_only > 0 || reordered).then_some(ChildChanges {
        kind,
        added,
        changed,
        local_only,
        reordered,
    })
}

fn summary(fields: Vec<String>, children: Vec<Option<ChildChanges>>) -> Option<ChangeSummary> {
    let children: Vec<ChildChanges> = children.into_iter().flatten().collect();
    (!fields.is_empty() || !children.is_empty()).then_some(ChangeSummary { fields, children })
}

struct ItemInfo {
    label: String,
    status: ItemStatus,
    changes: Option<ChangeSummary>,
    needs: BTreeSet<ItemKey>,
    contents: Option<SongContents>,
}

/// Status, differences and dependencies of every item.
struct Analysis {
    items: BTreeMap<ItemKey, ItemInfo>,
}

fn status_of(local_exists: bool, changes: &Option<ChangeSummary>) -> ItemStatus {
    match (local_exists, changes) {
        (false, _) => ItemStatus::New,
        (true, None) => ItemStatus::Unchanged,
        (true, Some(_)) => ItemStatus::Changed,
    }
}

fn song_contents(b: &Bundle<'_>) -> SongContents {
    SongContents {
        arrangements: b.arrangements.len(),
        pages: b.pages.len(),
        personal_contents: b.personal.len(),
        assets: b.asset_refs().len(),
    }
}

fn analyze(local: Option<&BandLibrary>, incoming: &BandLibrary) -> Analysis {
    let mut items = BTreeMap::new();

    // Band.
    let band_changes =
        local.and_then(|l| summary(diff_fields(&l.band, &incoming.band, &[]), vec![]));
    items.insert(
        ItemKey::Band(incoming.band.id),
        ItemInfo {
            label: incoming.band.name.clone(),
            status: status_of(local.is_some(), &band_changes),
            changes: band_changes,
            needs: BTreeSet::new(),
            contents: None,
        },
    );

    // Members.
    let local_members: BTreeMap<MemberId, &BandMember> = local
        .map(|l| l.members.iter().map(|m| (m.id, m)).collect())
        .unwrap_or_default();
    for m in &incoming.members {
        let lm = local_members.get(&m.id);
        let changes = lm.and_then(|lm| summary(diff_fields(*lm, m, &[]), vec![]));
        items.insert(
            ItemKey::Member(m.id),
            ItemInfo {
                label: m.display_name.clone(),
                status: status_of(lm.is_some(), &changes),
                changes,
                needs: BTreeSet::new(),
                contents: None,
            },
        );
    }

    // Songs.
    let local_bundles = local.map(bundles).unwrap_or_default();
    for (id, b) in bundles(incoming) {
        let lb = local_bundles.get(&id);
        let changes = lb.and_then(|lb| {
            summary(
                diff_fields(lb.song, b.song, &[]),
                vec![
                    diff_children(
                        ChildKind::Arrangement,
                        &lb.arrangements,
                        &b.arrangements,
                        |a| a.id,
                        false,
                    ),
                    diff_children(ChildKind::Page, &lb.pages, &b.pages, |p| p.id, false),
                    diff_children(
                        ChildKind::PersonalContent,
                        &lb.personal,
                        &b.personal,
                        |c| c.id,
                        false,
                    ),
                ],
            )
        });
        let needs = b
            .personal
            .iter()
            .map(|c| ItemKey::Member(c.member_id))
            .collect();
        items.insert(
            ItemKey::Song(id),
            ItemInfo {
                label: b.song.title.clone(),
                status: status_of(lb.is_some(), &changes),
                changes,
                needs,
                contents: Some(song_contents(&b)),
            },
        );
    }

    // Sets.
    let local_sets: BTreeMap<SetId, &Set> = local
        .map(|l| l.sets.iter().map(|s| (s.id, s)).collect())
        .unwrap_or_default();
    for s in &incoming.sets {
        let ls = local_sets.get(&s.id);
        let changes = ls.and_then(|ls| {
            let le: Vec<_> = ls.entries.iter().collect();
            let ie: Vec<_> = s.entries.iter().collect();
            summary(
                diff_fields(*ls, s, &["entries"]),
                vec![diff_children(ChildKind::SetEntry, &le, &ie, |e| e.id, true)],
            )
        });
        items.insert(
            ItemKey::Set(s.id),
            ItemInfo {
                label: s.name.clone(),
                status: status_of(ls.is_some(), &changes),
                changes,
                needs: s.entries.iter().map(|e| ItemKey::Song(e.song_id)).collect(),
                contents: None,
            },
        );
    }

    // Shows.
    let local_shows: BTreeMap<ShowId, &Show> = local
        .map(|l| l.shows.iter().map(|s| (s.id, s)).collect())
        .unwrap_or_default();
    for s in &incoming.shows {
        let ls = local_shows.get(&s.id);
        let changes = ls.and_then(|ls| {
            let le: Vec<_> = ls.sets.iter().collect();
            let ie: Vec<_> = s.sets.iter().collect();
            summary(
                diff_fields(*ls, s, &["sets"]),
                vec![diff_children(ChildKind::ShowSet, &le, &ie, |e| e.id, true)],
            )
        });
        items.insert(
            ItemKey::Show(s.id),
            ItemInfo {
                label: s.name.clone(),
                status: status_of(ls.is_some(), &changes),
                changes,
                needs: s.sets.iter().map(|e| ItemKey::Set(e.set_id)).collect(),
                contents: None,
            },
        );
    }

    // Local-only items.
    if let Some(l) = local {
        let mut local_only = |key: ItemKey, label: &str, contents: Option<SongContents>| {
            items.entry(key).or_insert_with(|| ItemInfo {
                label: label.to_owned(),
                status: ItemStatus::LocalOnly,
                changes: None,
                needs: BTreeSet::new(),
                contents,
            });
        };
        for m in &l.members {
            local_only(ItemKey::Member(m.id), &m.display_name, None);
        }
        for (id, b) in &local_bundles {
            local_only(ItemKey::Song(*id), &b.song.title, Some(song_contents(b)));
        }
        for s in &l.sets {
            local_only(ItemKey::Set(s.id), &s.name, None);
        }
        for s in &l.shows {
            local_only(ItemKey::Show(s.id), &s.name, None);
        }
    }
    Analysis { items }
}

impl Analysis {
    fn preview(
        &self,
        band: &Band,
        band_exists_locally: bool,
        revision: String,
        warnings: Vec<String>,
    ) -> ImportPreview {
        let mut needed_by: BTreeMap<ItemKey, Vec<String>> = BTreeMap::new();
        for (key, info) in &self.items {
            for dep in &info.needs {
                needed_by.entry(*dep).or_default().push(key.id());
            }
        }
        let mut groups: BTreeMap<ItemKind, PreviewGroup> = BTreeMap::new();
        for (key, info) in &self.items {
            let group = groups.entry(key.kind()).or_default();
            match info.status {
                ItemStatus::New => group.counts.new += 1,
                ItemStatus::Unchanged => group.counts.unchanged += 1,
                ItemStatus::Changed => group.counts.changed += 1,
                ItemStatus::LocalOnly => group.counts.local_only += 1,
            }
            group.items.push(PreviewItem {
                id: key.id(),
                kind: key.kind(),
                label: info.label.clone(),
                status: info.status,
                changes: info.changes.clone(),
                needs: info.needs.iter().map(|k| k.id()).collect(),
                needed_by: needed_by.get(key).cloned().unwrap_or_default(),
                contents: info.contents,
            });
        }
        let mut take = |kind| {
            let mut g = groups.remove(&kind).unwrap_or_default();
            g.items.sort_by(|a, b| {
                a.label
                    .to_lowercase()
                    .cmp(&b.label.to_lowercase())
                    .then_with(|| a.id.cmp(&b.id))
            });
            g
        };
        ImportPreview {
            band: BandEntry::from(band),
            band_exists_locally,
            revision,
            band_settings: take(ItemKind::Band),
            members: take(ItemKind::Member),
            songs: take(ItemKind::Song),
            sets: take(ItemKind::Set),
            shows: take(ItemKind::Show),
            warnings,
            unfit_pages: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Revision

fn hash_library(h: &mut Sha256, lib: Option<&BandLibrary>) -> Result<(), ImportFailure> {
    fn put<T: Serialize>(h: &mut Sha256, v: &T) -> Result<(), ImportFailure> {
        let bytes = serde_json::to_vec(v)
            .map_err(|e| ImportFailure::Failed(format!("cannot fingerprint records: {e}")))?;
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(bytes);
        Ok(())
    }
    match lib {
        None => h.update([0u8]),
        Some(l) => {
            h.update([1u8]);
            put(h, &l.band)?;
            put(h, &l.members)?;
            put(h, &l.songs)?;
            put(h, &l.arrangements)?;
            put(h, &l.pages)?;
            put(h, &l.sets)?;
            put(h, &l.shows)?;
            put(h, &l.personal_contents)?;
            put(h, &l.assets)?;
        }
    }
    Ok(())
}

fn revision(local: Option<&BandLibrary>, incoming: &BandLibrary) -> Result<String, ImportFailure> {
    let mut h = Sha256::new();
    h.update(b"cs-import-preview/1");
    hash_library(&mut h, local)?;
    hash_library(&mut h, Some(incoming))?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn load_local(store: &Store, band: BandId) -> Result<Option<BandLibrary>, ImportFailure> {
    store
        .read(|r| match r.load_library(band) {
            Ok(l) => Ok(Some(l)),
            Err(StoreError::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        })
        .map_err(|e| ImportFailure::Failed(format!("cannot read the local library: {e}")))
}

// ---------------------------------------------------------------------------------------------
// Plan and merge

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Insert,
    Replace,
    Copy,
}

struct Plan {
    actions: BTreeMap<ItemKey, Action>,
    outcome: SelectionOutcome,
}

fn plan(
    analysis: &Analysis,
    band_exists_locally: bool,
    band: BandId,
    items: &[SelectedItem],
    suffix: Option<&str>,
) -> Result<Plan, ImportFailure> {
    let refuse = |why: String| Err(ImportFailure::Refused(why));
    let mut actions = BTreeMap::new();
    let mut outcome = SelectionOutcome::default();
    let mut seen = BTreeSet::new();
    for sel in items {
        let Some(key) = ItemKey::parse(&sel.id) else {
            return refuse(format!("unknown import item {:?}", sel.id));
        };
        if !seen.insert(key) {
            return refuse(format!("import item {} is selected twice", sel.id));
        }
        let Some(info) = analysis.items.get(&key) else {
            return refuse(format!("import item {} is not in the band folder", sel.id));
        };
        match info.status {
            ItemStatus::LocalOnly => {
                return refuse(format!(
                    "import item {} is not in the band folder (local records are never \
                     changed or deleted by an import)",
                    sel.id
                ));
            }
            ItemStatus::Unchanged => outcome.unchanged += 1,
            ItemStatus::New => {
                actions.insert(key, Action::Insert);
            }
            ItemStatus::Changed => match sel.resolution.unwrap_or(Resolution::KeepLocal) {
                Resolution::KeepLocal => outcome.kept_local += 1,
                Resolution::TakeIncoming => {
                    actions.insert(key, Action::Replace);
                }
                Resolution::KeepBoth => {
                    if !matches!(key, ItemKey::Song(_)) {
                        return refuse(format!(
                            "\"keep both\" is only possible for songs, not for {}",
                            sel.id
                        ));
                    }
                    if suffix.is_none_or(|s| s.trim().is_empty()) {
                        return refuse("\"keep both\" needs a title suffix for the copy".into());
                    }
                    actions.insert(key, Action::Copy);
                }
            },
        }
        if sel.resolution == Some(Resolution::KeepBoth) && info.status != ItemStatus::Changed {
            return refuse(format!(
                "\"keep both\" is only possible for changed songs, not for {}",
                sel.id
            ));
        }
    }
    // Dependencies: `new` ones are included automatically.
    let mut queue: Vec<ItemKey> = actions.keys().copied().collect();
    if !band_exists_locally && !actions.contains_key(&ItemKey::Band(band)) {
        actions.insert(ItemKey::Band(band), Action::Insert);
        outcome.auto_included.push(ItemKey::Band(band).id());
    }
    while let Some(key) = queue.pop() {
        for dep in &analysis.items[&key].needs {
            let new = analysis
                .items
                .get(dep)
                .is_some_and(|d| d.status == ItemStatus::New);
            if new && !actions.contains_key(dep) {
                actions.insert(*dep, Action::Insert);
                outcome.auto_included.push(dep.id());
                queue.push(*dep);
            }
        }
    }
    outcome.auto_included.sort();
    for action in actions.values() {
        match action {
            Action::Insert => outcome.added += 1,
            Action::Replace => outcome.replaced += 1,
            Action::Copy => outcome.copied += 1,
        }
    }
    let incoming_items = analysis
        .items
        .values()
        .filter(|i| i.status != ItemStatus::LocalOnly)
        .count();
    outcome.not_selected =
        incoming_items.saturating_sub(actions.len() + outcome.unchanged + outcome.kept_local);
    Ok(Plan { actions, outcome })
}

/// The local library as maps, merged into and turned back into a [`BandLibrary`].
struct Work {
    band: Band,
    members: BTreeMap<MemberId, BandMember>,
    songs: BTreeMap<SongId, Song>,
    arrangements: BTreeMap<ArrangementId, Arrangement>,
    pages: BTreeMap<PageId, Page>,
    sets: BTreeMap<SetId, Set>,
    shows: BTreeMap<ShowId, Show>,
    personal: BTreeMap<PersonalContentId, PersonalContent>,
    assets: BTreeMap<AssetHash, Asset>,
}

impl Work {
    fn new(local: Option<&BandLibrary>, incoming: &BandLibrary) -> Self {
        let empty;
        let l = if let Some(l) = local {
            l
        } else {
            empty = BandLibrary {
                band: incoming.band.clone(),
                members: Vec::new(),
                songs: Vec::new(),
                arrangements: Vec::new(),
                pages: Vec::new(),
                sets: Vec::new(),
                shows: Vec::new(),
                personal_contents: Vec::new(),
                assets: Vec::new(),
            };
            &empty
        };
        Self {
            band: l.band.clone(),
            members: l.members.iter().map(|x| (x.id, x.clone())).collect(),
            songs: l.songs.iter().map(|x| (x.id, x.clone())).collect(),
            arrangements: l.arrangements.iter().map(|x| (x.id, x.clone())).collect(),
            pages: l.pages.iter().map(|x| (x.id, x.clone())).collect(),
            sets: l.sets.iter().map(|x| (x.id, x.clone())).collect(),
            shows: l.shows.iter().map(|x| (x.id, x.clone())).collect(),
            personal: l
                .personal_contents
                .iter()
                .map(|x| (x.id, x.clone()))
                .collect(),
            assets: l
                .assets
                .iter()
                .map(|x| (x.hash.clone(), x.clone()))
                .collect(),
        }
    }

    fn into_library(self) -> BandLibrary {
        BandLibrary {
            band: self.band,
            members: self.members.into_values().collect(),
            songs: self.songs.into_values().collect(),
            arrangements: self.arrangements.into_values().collect(),
            pages: self.pages.into_values().collect(),
            sets: self.sets.into_values().collect(),
            shows: self.shows.into_values().collect(),
            personal_contents: self.personal.into_values().collect(),
            assets: self.assets.into_values().collect(),
        }
    }

    /// `take_incoming`/insert of a song bundle; returns the number of local pages kept at the
    /// end of a replaced arrangement.
    fn put_bundle(&mut self, b: &Bundle<'_>) -> usize {
        let incoming_pages: BTreeSet<PageId> = b.pages.iter().map(|p| p.id).collect();
        self.songs.insert(b.song.id, b.song.clone());
        let mut kept = 0;
        for a in &b.arrangements {
            let mut a = (*a).clone();
            // Local pages of this arrangement the folder's version does not have: keep them,
            // in their local order, after the folder's pages.
            let local_extra: Vec<PageId> = self
                .arrangements
                .get(&a.id)
                .map(|la| {
                    la.page_ids
                        .iter()
                        .filter(|p| !incoming_pages.contains(p) && !a.page_ids.contains(p))
                        .copied()
                        .collect()
                })
                .unwrap_or_default();
            kept += local_extra.len();
            a.page_ids.extend(local_extra);
            self.arrangements.insert(a.id, a);
        }
        for p in &b.pages {
            self.pages.insert(p.id, (*p).clone());
        }
        for c in &b.personal {
            self.personal.insert(c.id, (*c).clone());
        }
        kept
    }

    /// `keep_both`: the folder's version of the song as a copy with new IDs.
    fn put_copy(&mut self, b: &Bundle<'_>, suffix: &str) {
        let arr: BTreeMap<ArrangementId, ArrangementId> = b
            .arrangements
            .iter()
            .map(|a| (a.id, ArrangementId::new_v7()))
            .collect();
        let pages: BTreeMap<PageId, PageId> =
            b.pages.iter().map(|p| (p.id, PageId::new_v7())).collect();
        let map_arr = |id: ArrangementId| arr.get(&id).copied().unwrap_or(id);
        let map_page = |id: PageId| pages.get(&id).copied().unwrap_or(id);
        let mut song = b.song.clone();
        song.id = SongId::new_v7();
        song.default_arrangement_id = map_arr(song.default_arrangement_id);
        let room = MAX_TITLE_CHARS.saturating_sub(suffix.chars().count());
        song.title = song.title.chars().take(room).collect::<String>() + suffix;
        for a in &b.arrangements {
            let mut a = (*a).clone();
            a.id = map_arr(a.id);
            a.song_id = song.id;
            a.page_ids = a.page_ids.iter().map(|p| map_page(*p)).collect();
            self.arrangements.insert(a.id, a);
        }
        for p in &b.pages {
            let mut p = (*p).clone();
            p.id = map_page(p.id);
            p.arrangement_id = map_arr(p.arrangement_id);
            self.pages.insert(p.id, p);
        }
        for c in &b.personal {
            let mut c = (*c).clone();
            c.id = PersonalContentId::new_v7();
            c.arrangement_id = map_arr(c.arrangement_id);
            if let PersonalScope::Page { page_id } = &mut c.scope {
                *page_id = map_page(*page_id);
            }
            self.personal.insert(c.id, c);
        }
        self.songs.insert(song.id, song);
    }

    /// Hashes used by pages and personal content.
    fn used_assets(&self) -> BTreeSet<AssetHash> {
        let mut out = BTreeSet::new();
        for p in self.pages.values() {
            out.extend(p.document.asset_refs().into_iter().cloned());
        }
        for c in self.personal.values() {
            out.extend(personal_asset_refs(c).into_iter().cloned());
        }
        out
    }
}

/// Applies the plan to (a copy of) the local library. Returns the merged library and the
/// number of kept local pages.
fn merge(
    local: Option<&BandLibrary>,
    incoming: &BandLibrary,
    actions: &BTreeMap<ItemKey, Action>,
    suffix: &str,
) -> (BandLibrary, usize) {
    let mut w = Work::new(local, incoming);
    let incoming_bundles = bundles(incoming);
    let mut kept = 0;
    for (key, action) in actions {
        match (key, action) {
            (ItemKey::Band(_), _) => w.band = incoming.band.clone(),
            (ItemKey::Member(id), _) => {
                if let Some(m) = incoming.members.iter().find(|m| m.id == *id) {
                    w.members.insert(m.id, m.clone());
                }
            }
            (ItemKey::Song(id), Action::Copy) => {
                if let Some(b) = incoming_bundles.get(id) {
                    w.put_copy(b, suffix);
                }
            }
            (ItemKey::Song(id), _) => {
                if let Some(b) = incoming_bundles.get(id) {
                    kept += w.put_bundle(b);
                }
            }
            (ItemKey::Set(id), _) => {
                if let Some(s) = incoming.sets.iter().find(|s| s.id == *id) {
                    w.sets.insert(s.id, s.clone());
                }
            }
            (ItemKey::Show(id), _) => {
                if let Some(s) = incoming.shows.iter().find(|s| s.id == *id) {
                    w.shows.insert(s.id, s.clone());
                }
            }
        }
    }
    // Asset records for used hashes the library does not have yet (content-addressed: a
    // stored record for the same hash describes the same bytes and stays).
    for hash in w.used_assets() {
        if !w.assets.contains_key(&hash)
            && let Some(a) = incoming.assets.iter().find(|a| a.hash == hash)
        {
            w.assets.insert(hash, a.clone());
        }
    }
    (w.into_library(), kept)
}

// ---------------------------------------------------------------------------------------------
// Public entry points

/// How the items of a commit are chosen.
pub(super) enum Choice<'a> {
    /// The user's selection.
    Selection(&'a ImportSelection),
    /// Every folder item, no resolution: new items are inserted, changed ones kept local.
    NewOnly,
}

impl PreparedImport {
    /// What importing this folder into `store` would do, item by item (see the module docs).
    /// Writes nothing.
    pub fn preview(&self, store: &Store) -> Result<ImportPreview, ImportFailure> {
        let local = load_local(store, self.library.band.id)?;
        let rev = revision(local.as_ref(), &self.library)?;
        let mut preview = analyze(local.as_ref(), &self.library).preview(
            &self.library.band,
            local.is_some(),
            rev,
            self.warnings.clone(),
        );
        preview.unfit_pages = unfit_pages(&self.library, |_| true);
        Ok(preview)
    }

    /// Imports the selected items (see the module docs): assets of the merged records are
    /// copied and verified, then all records are written in one transaction; nothing is
    /// written if the selection is refused or anything fails.
    pub fn commit_selected(
        self,
        store: &Store,
        asset_dir: &std::path::Path,
        db_label: &str,
        selection: &ImportSelection,
    ) -> Result<ImportReport, ImportFailure> {
        self.commit_with(store, asset_dir, db_label, Choice::Selection(selection))
    }

    pub(super) fn commit_with(
        self,
        store: &Store,
        asset_dir: &std::path::Path,
        db_label: &str,
        choice: Choice<'_>,
    ) -> Result<ImportReport, ImportFailure> {
        let incoming = &self.library;
        let band_id = incoming.band.id;
        let local = load_local(store, band_id)?;
        let analysis = analyze(local.as_ref(), incoming);
        let all_items;
        let (items, suffix) = match choice {
            Choice::Selection(sel) => {
                if sel.revision != revision(local.as_ref(), incoming)? {
                    return Err(ImportFailure::Stale(
                        "the library or the band folder changed since the preview; \
                         preview the import again"
                            .into(),
                    ));
                }
                (sel.items.as_slice(), sel.copy_title_suffix.as_deref())
            }
            Choice::NewOnly => {
                all_items = analysis
                    .items
                    .iter()
                    .filter(|(_, i)| i.status != ItemStatus::LocalOnly)
                    .map(|(k, _)| SelectedItem {
                        id: k.id(),
                        resolution: None,
                    })
                    .collect::<Vec<_>>();
                (all_items.as_slice(), None)
            }
        };
        let Plan {
            actions,
            mut outcome,
        } = plan(&analysis, local.is_some(), band_id, items, suffix)?;
        let (merged, kept_pages) = merge(
            local.as_ref(),
            incoming,
            &actions,
            suffix.unwrap_or_default(),
        );
        outcome.kept_local_pages = kept_pages;
        // Pages this commit writes: new ones and changed ones (not the local pages kept).
        let unfit = {
            let before: BTreeMap<PageId, &Page> = local
                .iter()
                .flat_map(|l| &l.pages)
                .map(|p| (p.id, p))
                .collect();
            unfit_pages(&merged, |p| before.get(&p.id).is_none_or(|b| *b != p))
        };
        if let Err(errors) = merged.validate_integrity() {
            let mut why = String::from(
                "the selection needs records that are not selected or kept in another version \
                 (select them, or take the folder's version of the items they need)",
            );
            push_capped(
                &mut why,
                "; ",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .into_iter(),
            );
            return Err(ImportFailure::Refused(why));
        }

        // Asset bytes for every hash the merged records use that the folder provides
        // (copies missing ones, repairs damaged ones).
        let used = {
            let mut used = BTreeSet::new();
            for p in &merged.pages {
                used.extend(p.document.asset_refs().into_iter().cloned());
            }
            for c in &merged.personal_contents {
                used.extend(personal_asset_refs(c).into_iter().cloned());
            }
            used
        };
        let files: Vec<_> = self
            .assets
            .iter()
            .filter(|f| used.contains(&f.hash))
            .cloned()
            .collect();

        let report = ImportReport {
            band: BandEntry::from(&incoming.band),
            counts: LibrarySummary {
                songs: incoming.songs.len(),
                arrangements: incoming.arrangements.len(),
                pages: incoming.pages.len(),
                sets: incoming.sets.len(),
                shows: incoming.shows.len(),
                assets: incoming.assets.len(),
            },
            asset_files_copied: 0,
            asset_files_present: 0,
            asset_files_repaired: 0,
            warnings: self.warnings.clone(),
            selection: Some(Box::new(outcome)),
            unfit_pages: unfit,
        };
        drop(analysis);
        let staged = stage_assets(asset_dir, &self.repo, &files)?;
        let report = ImportReport {
            asset_files_copied: staged.copies.len() - staged.repaired,
            asset_files_present: staged.present,
            asset_files_repaired: staged.repaired,
            ..report
        };
        let added = staged.commit()?;
        let remove_added = || {
            for path in &added {
                let _ = fs::remove_file(path);
            }
        };
        let written = store
            .write(move |w| {
                // The library must still be the one the plan was made for.
                let now = match w.load_library(band_id) {
                    Ok(l) => Some(l),
                    Err(StoreError::NotFound(_)) => None,
                    Err(e) => return Err(e),
                };
                if now != local {
                    return Ok(false);
                }
                w.save_library(&merged)?;
                // ADR-0017 open point 1 (ADR-0019 §4.2): the import is a local change, so
                // every record it inserts or changes gets an outbox row.
                record_import_outbox(w, band_id, local.as_ref(), &merged)?;
                Ok(true)
            })
            .map_err(|e| {
                remove_added();
                super::store_failure(e, db_label)
            })?;
        if !written {
            remove_added();
            return Err(ImportFailure::Stale(
                "the library changed during the import; try again".into(),
            ));
        }
        Ok(report)
    }
}

/// Outbox rows (`upsert`) for every record of `after` that is new or differs from `before`
/// (the import never removes local records, so there are no deletions).
fn record_import_outbox(
    w: &cs_store::Writer<'_>,
    band: BandId,
    before: Option<&BandLibrary>,
    after: &BandLibrary,
) -> cs_store::Result<()> {
    use cs_store::{PendingChange, RecordRef, RecordType};
    fn changed<T: PartialEq>(before: &[T], after: &[T], key: impl Fn(&T) -> String) -> Vec<String> {
        let old: BTreeMap<String, &T> = before.iter().map(|b| (key(b), b)).collect();
        after
            .iter()
            .filter(|a| old.get(&key(a)) != Some(a))
            .map(&key)
            .collect()
    }
    let empty = BandLibrary {
        band: after.band.clone(),
        members: Vec::new(),
        songs: Vec::new(),
        arrangements: Vec::new(),
        pages: Vec::new(),
        personal_contents: Vec::new(),
        sets: Vec::new(),
        shows: Vec::new(),
        assets: Vec::new(),
    };
    let b = before.unwrap_or(&empty);
    let mut refs: Vec<RecordRef> = Vec::new();
    if before.is_none_or(|b| b.band != after.band) {
        refs.push(RecordRef::new(RecordType::Band, after.band.id));
    }
    let mut push = |kind: RecordType, ids: Vec<String>| {
        refs.extend(ids.into_iter().map(|id| RecordRef::new(kind, id)));
    };
    push(
        RecordType::Member,
        changed(&b.members, &after.members, |r| r.id.to_string()),
    );
    push(
        RecordType::Song,
        changed(&b.songs, &after.songs, |r| r.id.to_string()),
    );
    push(
        RecordType::Arrangement,
        changed(&b.arrangements, &after.arrangements, |r| r.id.to_string()),
    );
    push(
        RecordType::Page,
        changed(&b.pages, &after.pages, |r| r.id.to_string()),
    );
    push(
        RecordType::PersonalContent,
        changed(&b.personal_contents, &after.personal_contents, |r| {
            r.id.to_string()
        }),
    );
    push(
        RecordType::Set,
        changed(&b.sets, &after.sets, |r| r.id.to_string()),
    );
    push(
        RecordType::Show,
        changed(&b.shows, &after.shows, |r| r.id.to_string()),
    );
    push(
        RecordType::Asset,
        changed(&b.assets, &after.assets, |r| r.hash.to_string()),
    );
    for r in &refs {
        w.record_pending_change(band, r, PendingChange::Upsert)?;
    }
    Ok(())
}
