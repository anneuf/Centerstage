//! Building, loading and validating the shared show snapshot.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use cs_domain::asset::AssetHash;
use cs_domain::band::{Band, BandSettings, VoiceId};
use cs_domain::id::{ArrangementId, BandId, PageId, ShowId};
use cs_domain::library::{BandLibrary, RecordKind};
use cs_domain::page::Page;
use cs_domain::show::{Show, ShowSetEntry};
use cs_live::{NavigationPlan, PlanEntry, PlanSet};

use crate::check::{
    AssetInfo, check_asset_list, check_document, lookup_in, open, seal, snapshot_asset,
};
use crate::compliance::{NonCompliantPage, page_problems};
use crate::error::SnapshotError;
use crate::model::{
    FORMAT, FORMAT_VERSION, SnapshotAsset, SnapshotBand, SnapshotBody, SnapshotEntry, SnapshotSet,
    SnapshotShow,
};

/// JSON key of the content hash in the serialized snapshot.
pub const SNAPSHOT_ID_KEY: &str = "snapshot_id";

/// Default `created_by`. Deliberately without the app version: the value is part of the hash,
/// and devices running different app versions must get the same ID for the same data.
pub const DEFAULT_CREATED_BY: &str = "centerstage-mk4";

/// Options of [`build_snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOptions {
    /// Producer name stored in the snapshot (part of the hash).
    pub created_by: String,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            created_by: DEFAULT_CREATED_BY.to_owned(),
        }
    }
}

/// An immutable, verified show snapshot. Owns all its data; later library edits do not affect
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    id: String,
    body: SnapshotBody,
    plan: NavigationPlan,
    bytes: Vec<u8>,
}

impl Snapshot {
    /// The content hash (64 lowercase hex characters).
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The snapshot content.
    #[must_use]
    pub fn body(&self) -> &SnapshotBody {
        &self.body
    }

    /// The navigation plan of the show (input of `cs_live::LiveEngine`).
    #[must_use]
    pub fn navigation_plan(&self) -> &NavigationPlan {
        &self.plan
    }

    /// A page by ID.
    #[must_use]
    pub fn page(&self, id: PageId) -> Option<&Page> {
        let pages = &self.body.pages;
        pages
            .binary_search_by(|p| p.id.cmp(&id))
            .ok()
            .map(|i| &pages[i])
    }

    /// Asset metadata by hash.
    #[must_use]
    pub fn asset(&self, hash: &AssetHash) -> Option<&SnapshotAsset> {
        let assets = &self.body.assets;
        assets
            .binary_search_by(|a| a.hash.cmp(hash))
            .ok()
            .map(|i| &assets[i])
    }

    /// Page IDs of an arrangement used by the snapshot.
    #[must_use]
    pub fn arrangement_pages(&self, id: ArrangementId) -> Option<&[PageId]> {
        self.body
            .sets
            .iter()
            .flat_map(|s| &s.entries)
            .find(|e| e.arrangement_id == id)
            .map(|e| e.page_ids.as_slice())
    }

    /// Re-runs the stage compliance check ([`crate::compliance`]) on the snapshot's pages, in
    /// show order (each page once). Empty for every snapshot built by [`build_snapshot`] with
    /// the current metrics; not part of [`Snapshot::from_bytes`] (a stored snapshot is trusted,
    /// see the contract).
    #[must_use]
    pub fn non_compliant_pages(&self) -> Vec<NonCompliantPage> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for e in self.body.sets.iter().flat_map(|s| &s.entries) {
            for (i, pid) in e.page_ids.iter().enumerate() {
                if !seen.insert(*pid) {
                    continue;
                }
                let Some(page) = self.page(*pid) else {
                    continue;
                };
                let problems = page_problems(page);
                if !problems.is_empty() {
                    out.push(NonCompliantPage {
                        song_id: e.song_id,
                        song_title: e.title.clone(),
                        arrangement_id: e.arrangement_id,
                        arrangement_name: e.arrangement_name.clone(),
                        page_id: *pid,
                        page_number: u32::try_from(i + 1).unwrap_or(u32::MAX),
                        problems,
                    });
                }
            }
        }
        out
    }

    /// The canonical bytes (body + `snapshot_id`): what is stored and transferred.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// Loads and verifies a snapshot: format and version, content hash, structure.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SnapshotError> {
        let (stored, value) = open(bytes, FORMAT, SNAPSHOT_ID_KEY)?;
        let body: SnapshotBody =
            serde_json::from_value(value).map_err(|e| SnapshotError::Malformed(e.to_string()))?;
        let (id, bytes) = seal(&body, SNAPSHOT_ID_KEY)?;
        if id != stored {
            return Err(SnapshotError::IdMismatch {
                stored,
                computed: id,
            });
        }
        let plan = validate_structure(&body)?;
        Ok(Self {
            id,
            body,
            plan,
            bytes,
        })
    }
}

fn index<K: Ord, T>(items: &[T], key: impl Fn(&T) -> K) -> BTreeMap<K, &T> {
    let mut map = BTreeMap::new();
    for item in items {
        map.entry(key(item)).or_insert(item);
    }
    map
}

pub(crate) fn same_band(
    band: BandId,
    kind: RecordKind,
    id: impl Display,
    found: BandId,
) -> Result<(), SnapshotError> {
    if found == band {
        Ok(())
    } else {
        Err(SnapshotError::ForeignBand {
            kind,
            id: id.to_string(),
        })
    }
}

pub(crate) fn valid(
    kind: RecordKind,
    id: impl Display,
    r: Result<(), Vec<cs_domain::ValidationError>>,
) -> Result<(), SnapshotError> {
    r.map_err(|errors| SnapshotError::Invalid {
        kind,
        id: id.to_string(),
        errors,
    })
}

/// Builds the snapshot of `show_id`. Every used record must exist, belong to the band and pass
/// domain validation, and every used page must pass the stage compliance check
/// ([`crate::compliance`]: structure + fit, ADR-0013); otherwise nothing is returned.
pub fn build_snapshot(
    lib: &BandLibrary,
    show_id: ShowId,
    options: &BuildOptions,
) -> Result<Snapshot, SnapshotError> {
    let band = &lib.band;
    valid(RecordKind::Band, band.id, band.validate())?;
    let show = lib
        .shows
        .iter()
        .find(|s| s.id == show_id)
        .ok_or(SnapshotError::UnknownShow(show_id))?;
    same_band(band.id, RecordKind::Show, show.id, show.band_id)?;
    valid(RecordKind::Show, show.id, show.validate())?;

    let sets = index(&lib.sets, |s| s.id);
    let songs = index(&lib.songs, |s| s.id);
    let arrangements = index(&lib.arrangements, |a| a.id);
    let pages = index(&lib.pages, |p| p.id);
    let assets = index(&lib.assets, |a| a.hash.clone());
    let voices: BTreeSet<&VoiceId> = band.settings.voice_palette.iter().map(|v| &v.id).collect();
    let lookup = |h: &AssetHash| {
        assets.get(h).map(|a| AssetInfo {
            mime: a.mime,
            pdf_page_count: a.pdf_page_count,
        })
    };

    let mut used_pages: BTreeMap<PageId, Page> = BTreeMap::new();
    let mut non_compliant: Vec<NonCompliantPage> = Vec::new();
    let mut used_assets: BTreeSet<AssetHash> = BTreeSet::new();
    let mut out_sets = Vec::with_capacity(show.sets.len());
    for slot in &show.sets {
        let set = *sets
            .get(&slot.set_id)
            .ok_or(SnapshotError::UnknownSet(slot.set_id))?;
        same_band(band.id, RecordKind::Set, set.id, set.band_id)?;
        valid(RecordKind::Set, set.id, set.validate())?;
        let mut entries = Vec::with_capacity(set.entries.len());
        for e in &set.entries {
            let song = *songs
                .get(&e.song_id)
                .ok_or(SnapshotError::UnknownSong(e.song_id))?;
            same_band(band.id, RecordKind::Song, song.id, song.band_id)?;
            valid(RecordKind::Song, song.id, song.validate())?;
            let arrangement_id = e.arrangement_id.unwrap_or(song.default_arrangement_id);
            let arr = *arrangements
                .get(&arrangement_id)
                .ok_or(SnapshotError::UnknownArrangement(arrangement_id))?;
            same_band(band.id, RecordKind::Arrangement, arr.id, arr.band_id)?;
            valid(RecordKind::Arrangement, arr.id, arr.validate())?;
            if arr.song_id != song.id {
                return Err(SnapshotError::ArrangementOfOtherSong {
                    arrangement: arr.id,
                    song: song.id,
                });
            }
            for (i, pid) in arr.page_ids.iter().enumerate() {
                if used_pages.contains_key(pid) {
                    continue;
                }
                let page = *pages.get(pid).ok_or(SnapshotError::UnknownPage(*pid))?;
                same_band(band.id, RecordKind::Page, page.id, page.band_id)?;
                if page.arrangement_id != arr.id {
                    return Err(SnapshotError::PageOfOtherArrangement {
                        page: page.id,
                        arrangement: arr.id,
                    });
                }
                // Structure and fit (ADR-0013 defence in depth): collected over the whole
                // show so the operator sees every page to fix at once.
                let problems = page_problems(page);
                if problems.is_empty() {
                    check_document(&page.document, &voices, &lookup, &mut used_assets)?;
                } else {
                    non_compliant.push(NonCompliantPage {
                        song_id: song.id,
                        song_title: song.title.clone(),
                        arrangement_id: arr.id,
                        arrangement_name: arr.name.clone(),
                        page_id: page.id,
                        page_number: u32::try_from(i + 1).unwrap_or(u32::MAX),
                        problems,
                    });
                }
                // Canonical span form (ADR-0013): the ID depends on the content, not on how
                // its lines are split into spans. Loading never canonicalizes, so stored
                // snapshots keep verifying against their own bytes.
                let mut page = page.clone();
                page.canonicalize();
                used_pages.insert(page.id, page);
            }
            entries.push(SnapshotEntry {
                entry_id: e.id,
                song_id: song.id,
                arrangement_id: arr.id,
                arrangement_name: arr.name.clone(),
                title: song.title.clone(),
                artist: song.artist.clone(),
                key: e.key_override.or(arr.key_override).or(song.key),
                bpm: e.bpm_override.or(arr.bpm_override).or(song.bpm),
                time_signature: song.time_signature,
                duration_s: song.duration_s,
                note: e.note.clone(),
                page_ids: arr.page_ids.clone(),
            });
        }
        out_sets.push(SnapshotSet {
            slot_id: slot.id,
            set_id: set.id,
            label: slot.label.clone().unwrap_or_else(|| set.name.clone()),
            set_name: set.name.clone(),
            entries,
        });
    }

    if !non_compliant.is_empty() {
        return Err(SnapshotError::PagesNotCompliant(non_compliant));
    }

    let mut out_assets = Vec::with_capacity(used_assets.len());
    for hash in &used_assets {
        // Present: `check_document` resolved it through `lookup`.
        let asset = *assets
            .get(hash)
            .ok_or_else(|| SnapshotError::UnknownAsset(hash.clone()))?;
        same_band(band.id, RecordKind::Asset, hash, asset.band_id)?;
        // The size limit is an import rule; a stored asset is accepted as is.
        valid(RecordKind::Asset, hash, asset.validate(u64::MAX))?;
        out_assets.push(snapshot_asset(asset));
    }

    let body = SnapshotBody {
        format: FORMAT.to_owned(),
        format_version: FORMAT_VERSION,
        created_by: options.created_by.clone(),
        band: SnapshotBand {
            id: band.id,
            name: band.name.clone(),
            voice_palette: band.settings.voice_palette.clone(),
            locale: band.settings.locale,
            key_notation: band.settings.key_notation,
        },
        show: SnapshotShow {
            id: show.id,
            name: show.name.clone(),
            date: show.date,
            venue: show.venue.clone(),
            notes: show.notes.clone(),
        },
        sets: out_sets,
        pages: used_pages.into_values().collect(),
        assets: out_assets,
    };
    // Same rules as on load, so build and load cannot diverge.
    let plan = validate_structure(&body)?;
    let (id, bytes) = seal(&body, SNAPSHOT_ID_KEY)?;
    Ok(Snapshot {
        id,
        body,
        plan,
        bytes,
    })
}

fn structure<T>(m: impl Into<String>) -> Result<T, SnapshotError> {
    Err(SnapshotError::Structure(m.into()))
}

/// The structural rules of `cs-snapshot v1` (see the contract), returning the plan.
fn validate_structure(body: &SnapshotBody) -> Result<NavigationPlan, SnapshotError> {
    if body.format != FORMAT {
        return Err(SnapshotError::UnknownFormat(body.format.clone()));
    }
    if body.format_version != FORMAT_VERSION {
        return Err(SnapshotError::UnsupportedVersion(
            body.format_version.into(),
        ));
    }
    let b = &body.band;
    let band = Band {
        id: b.id,
        name: b.name.clone(),
        settings: BandSettings {
            voice_palette: b.voice_palette.clone(),
            locale: b.locale,
            key_notation: b.key_notation,
        },
    };
    valid(RecordKind::Band, b.id, band.validate())?;
    let show = Show {
        id: body.show.id,
        band_id: b.id,
        name: body.show.name.clone(),
        date: body.show.date,
        venue: body.show.venue.clone(),
        notes: body.show.notes.clone(),
        sets: body
            .sets
            .iter()
            .map(|s| ShowSetEntry {
                id: s.slot_id,
                set_id: s.set_id,
                label: None,
            })
            .collect(),
    };
    valid(RecordKind::Show, show.id, show.validate())?;

    if !body.pages.windows(2).all(|w| w[0].id < w[1].id) {
        return structure("pages are not sorted by ID or not unique");
    }
    let voices: BTreeSet<&VoiceId> = b.voice_palette.iter().map(|v| &v.id).collect();
    let lookup = lookup_in(&body.assets);
    let mut used_assets = BTreeSet::new();
    for p in &body.pages {
        same_band(b.id, RecordKind::Page, p.id, p.band_id)?;
        valid(RecordKind::Page, p.id, p.validate())?;
        check_document(&p.document, &voices, &lookup, &mut used_assets)?;
    }
    check_asset_list(&body.assets, &used_assets)?;

    let page_owner: BTreeMap<PageId, ArrangementId> = body
        .pages
        .iter()
        .map(|p| (p.id, p.arrangement_id))
        .collect();
    let mut arrangement_pages: BTreeMap<ArrangementId, &[PageId]> = BTreeMap::new();
    let mut referenced = BTreeSet::new();
    for s in &body.sets {
        for e in &s.entries {
            if let Some(prev) = arrangement_pages.insert(e.arrangement_id, &e.page_ids)
                && prev != e.page_ids.as_slice()
            {
                return structure(format!(
                    "arrangement {} has different pages in two entries",
                    e.arrangement_id
                ));
            }
            let mut seen = BTreeSet::new();
            for pid in &e.page_ids {
                let owner = page_owner
                    .get(pid)
                    .ok_or(SnapshotError::UnknownPage(*pid))?;
                if *owner != e.arrangement_id {
                    return Err(SnapshotError::PageOfOtherArrangement {
                        page: *pid,
                        arrangement: e.arrangement_id,
                    });
                }
                if !seen.insert(*pid) {
                    return structure(format!("page {pid} listed twice in entry {}", e.entry_id));
                }
                referenced.insert(*pid);
            }
        }
    }
    if referenced.len() != body.pages.len() {
        return structure("a page is not used by any entry");
    }
    plan_of(body)
}

fn plan_of(body: &SnapshotBody) -> Result<NavigationPlan, SnapshotError> {
    let mut sets = Vec::with_capacity(body.sets.len());
    for s in &body.sets {
        let mut entries = Vec::with_capacity(s.entries.len());
        for e in &s.entries {
            entries.push(PlanEntry {
                entry_id: e.entry_id,
                song_id: e.song_id,
                page_count: u32::try_from(e.page_ids.len())
                    .map_err(|_| SnapshotError::Structure("too many pages".into()))?,
            });
        }
        sets.push(PlanSet {
            label: s.label.clone(),
            entries,
        });
    }
    NavigationPlan::new(sets).map_err(|e| SnapshotError::Structure(e.to_string()))
}
