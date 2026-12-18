//! Band library sync on the app side (M4.2b, ADR-0011, ADR-0019 §4): the library database
//! and asset store as the [`cs_sync::LocalLibrary`] of [`cs_sync::sync_once`].
//!
//! - **Snapshot:** the band's records and the highest outbox `seq`, in one read transaction.
//! - **Publish:** in one write transaction, only while the database still equals the snapshot
//!   the merge was computed from (an edit in between makes the sync merge again; nothing is
//!   overwritten). Records are written through the same transition as undo
//!   ([`crate::edit`]), **without outbox rows** (the changes come from the band library).
//!   Records that disappear go to the trash, one entry per song / arrangement / page / set /
//!   show / member / personal content, marked "removed by <member>" (restorable like any
//!   trash item; a restore is a new local change that synchronizes).
//! - **Review (M4.6):** after every sync the open "different versions" and a stop by many
//!   removals are stored for review ([`crate::review`]); a stored decision about such a stop is
//!   passed to the sync; resolved items are left out of the export.
//! - **Outbox:** cleared up to the `seq` the sync reports as pushed.
//! - **Assets:** read and stored verified in the band's asset folder ([`crate::assets`]).
//!   Asset files are never removed.
//!
//! Scheduling (start, debounce, pause while the teleprompter has a show open, ADR-0019 §4.1)
//! is the caller's job.

use std::collections::BTreeSet;
use std::path::PathBuf;

use cs_domain::id::{ArrangementId, BandId};
use cs_domain::library::BandLibrary;
use cs_repo_format::AssetFile;
use cs_store::{Store, UndoRecord, Writer};
use cs_sync::{
    LibraryRepo, LocalError, LocalLibrary, LocalSnapshot, PublishInfo, SyncError, SyncOptions,
    SyncOutcome, SyncReport, Transport, sync_once,
};

use crate::assets;
use crate::edit::{EditAction, RecordSet, Subject, apply};
use crate::library::Library;

/// The library database and asset store of one band, as seen by `cs_sync`.
pub struct StoreLibrary<'a> {
    store: &'a Store,
    band: BandId,
    asset_dir: PathBuf,
}

impl std::fmt::Debug for StoreLibrary<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreLibrary")
            .field("band", &self.band)
            .field("asset_dir", &self.asset_dir)
            .finish_non_exhaustive()
    }
}

impl Library {
    /// The local side of a sync of `band`.
    #[must_use]
    pub fn sync_target(&self, band: BandId) -> StoreLibrary<'_> {
        StoreLibrary {
            store: &self.store,
            band,
            asset_dir: assets::band_dir(self.data_dir(), band),
        }
    }

    /// One synchronization of `band` with its band library working copy
    /// ([`cs_sync::sync_once`]; `transport: None` = local commit and recovery only).
    pub fn sync_band(
        &self,
        band: BandId,
        repo: &LibraryRepo,
        transport: Option<&dyn Transport>,
        opts: SyncOptions<'_>,
    ) -> Result<SyncReport, SyncError> {
        if repo.band_id() != band {
            return Err(SyncError::Local(format!(
                "the band library belongs to band {}, not {band}",
                repo.band_id()
            )));
        }
        // A decision about a stop by many removals (M4.6) is carried out by this sync.
        let stored = self
            .store
            .read(|r| crate::review::stored_decision(r, band))
            .map_err(|e| SyncError::Local(e.to_string()))?;
        let decision = if opts.review.is_none() { stored } else { None };
        let opts = SyncOptions {
            review: opts.review.or(decision.as_ref()),
            ..opts
        };
        let report = sync_once(repo, transport, &self.sync_target(band), opts)?;
        let stop = match &report.outcome {
            SyncOutcome::NeedsReview(r) => Some(r),
            _ => None,
        };
        let passed = matches!(
            report.outcome,
            SyncOutcome::Pushed(_) | SyncOutcome::UpToDate(_)
        );
        let conflicts = cs_sync::open_conflicts(repo)?;
        self.store_review_state(band, &conflicts, opts.identity, stop, passed)
            .map_err(|e| SyncError::Local(e.to_string()))?;
        Ok(report)
    }
}

fn failed(e: impl std::fmt::Display) -> LocalError {
    LocalError::Failed(e.to_string())
}

fn record_set(lib: Option<&BandLibrary>) -> RecordSet {
    let Some(l) = lib else {
        return RecordSet::default();
    };
    RecordSet {
        bands: vec![l.band.clone()],
        members: l.members.clone(),
        songs: l.songs.clone(),
        arrangements: l.arrangements.clone(),
        pages: l.pages.clone(),
        personal_contents: l.personal_contents.clone(),
        sets: l.sets.clone(),
        shows: l.shows.clone(),
        assets: l.assets.clone(),
    }
    .sorted()
}

fn load(w: &Writer<'_>, band: BandId) -> cs_store::Result<Option<BandLibrary>> {
    if w.get_band(band)?.is_none() {
        return Ok(None);
    }
    w.load_library(band).map(Some)
}

impl LocalLibrary for StoreLibrary<'_> {
    fn snapshot(&self) -> Result<LocalSnapshot, LocalError> {
        let band = self.band;
        self.store
            .read(|r| {
                let library = if r.get_band(band)?.is_some() {
                    Some(r.load_library(band)?)
                } else {
                    None
                };
                let outbox_seq = r
                    .list_pending_changes(band)?
                    .iter()
                    .map(|p| p.seq)
                    .max()
                    .unwrap_or(0);
                Ok(LocalSnapshot {
                    library,
                    outbox_seq,
                    resolved_conflicts: crate::review::resolved_ids(r, band)?,
                })
            })
            .map_err(failed)
    }

    fn read_asset(&self, asset: &AssetFile) -> std::io::Result<Vec<u8>> {
        assets::read_verified(&self.asset_dir, &asset.hash, asset.size_bytes)
            .map_err(|e| std::io::Error::other(e.to_string()))
    }

    fn has_asset(&self, asset: &AssetFile) -> Result<bool, LocalError> {
        match assets::is_intact(&self.asset_dir, &asset.hash, asset.size_bytes) {
            Ok(ok) => Ok(ok),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(failed(e)),
        }
    }

    fn store_asset(&self, asset: &AssetFile, bytes: &[u8]) -> Result<(), LocalError> {
        std::fs::create_dir_all(&self.asset_dir).map_err(failed)?;
        assets::stage_bytes(&self.asset_dir, &asset.hash, bytes)
            .map_err(failed)?
            .commit()
            .map(|_| ())
            .map_err(failed)
    }

    fn publish(
        &self,
        expected: &LocalSnapshot,
        library: &BandLibrary,
        info: &PublishInfo,
    ) -> Result<(), LocalError> {
        let band = self.band;
        let expected = expected.library.clone();
        let library = library.clone();
        let info = info.clone();
        let published = self
            .store
            .write(move |w| {
                let current = load(w, band)?;
                if current != expected {
                    return Ok(false); // changed since the snapshot: nothing written
                }
                let from = record_set(current.as_ref());
                let to = record_set(Some(&library));
                // No outbox rows: these changes come from the band library (ADR-0019 §4.2).
                apply(w, band, &from, &to)?;
                if let Some(before) = &current {
                    for (action, subject, records) in trash_entries(before, &library) {
                        let subject =
                            subject.removed_by(info.removed_by.as_deref(), info.at_unix_s);
                        w.push_undo(
                            band,
                            &UndoRecord {
                                action: action.as_str().into(),
                                subject: json(&subject)?,
                                trash: true,
                                before: json(&records.sorted())?,
                                after: json(&RecordSet::default())?,
                            },
                        )?;
                    }
                }
                Ok(true)
            })
            .map_err(failed)?;
        if published {
            Ok(())
        } else {
            Err(LocalError::Changed)
        }
    }

    fn clear_outbox(&self, up_to_seq: i64) -> Result<(), LocalError> {
        let band = self.band;
        self.store
            .write(move |w| w.clear_pending_changes(band, up_to_seq))
            .map(|_| ())
            .map_err(failed)
    }
}

fn json<T: serde::Serialize>(v: &T) -> cs_store::Result<String> {
    serde_json::to_string(v).map_err(|e| cs_store::StoreError::Codec {
        table: "undo_log",
        column: "before",
        detail: e.to_string(),
    })
}

/// One trash entry per removed song (with its arrangements, pages and personal content),
/// arrangement, page, set, show, member (with their personal content) and personal content
/// item; each record appears in exactly one entry. Asset records are not trashed (their files
/// stay in the asset store).
fn trash_entries(from: &BandLibrary, to: &BandLibrary) -> Vec<(EditAction, Subject, RecordSet)> {
    let songs: BTreeSet<_> = to.songs.iter().map(|r| r.id).collect();
    let arrs: BTreeSet<_> = to.arrangements.iter().map(|r| r.id).collect();
    let pages: BTreeSet<_> = to.pages.iter().map(|r| r.id).collect();
    let pcs: BTreeSet<_> = to.personal_contents.iter().map(|r| r.id).collect();
    let sets: BTreeSet<_> = to.sets.iter().map(|r| r.id).collect();
    let shows: BTreeSet<_> = to.shows.iter().map(|r| r.id).collect();
    let members: BTreeSet<_> = to.members.iter().map(|r| r.id).collect();

    let mut claimed_arrs: BTreeSet<ArrangementId> = BTreeSet::new();
    let mut claimed_pages = BTreeSet::new();
    let mut claimed_pcs = BTreeSet::new();
    let mut out = Vec::new();

    // The pages and personal content of removed arrangements `of`, claimed for one entry.
    let children = |of: &BTreeSet<ArrangementId>,
                    claimed_pages: &mut BTreeSet<_>,
                    claimed_pcs: &mut BTreeSet<_>| {
        let p: Vec<_> = from
            .pages
            .iter()
            .filter(|p| of.contains(&p.arrangement_id) && !pages.contains(&p.id))
            .cloned()
            .collect();
        let c: Vec<_> = from
            .personal_contents
            .iter()
            .filter(|c| of.contains(&c.arrangement_id) && !pcs.contains(&c.id))
            .cloned()
            .collect();
        claimed_pages.extend(p.iter().map(|p| p.id));
        claimed_pcs.extend(c.iter().map(|c| c.id));
        (p, c)
    };

    for song in from.songs.iter().filter(|s| !songs.contains(&s.id)) {
        let a: Vec<_> = from
            .arrangements
            .iter()
            .filter(|a| a.song_id == song.id && !arrs.contains(&a.id))
            .cloned()
            .collect();
        let ids: BTreeSet<_> = a.iter().map(|a| a.id).collect();
        claimed_arrs.extend(ids.iter().copied());
        let (p, c) = children(&ids, &mut claimed_pages, &mut claimed_pcs);
        let records = RecordSet {
            songs: vec![song.clone()],
            arrangements: a,
            pages: p,
            personal_contents: c,
            ..RecordSet::default()
        };
        out.push((EditAction::DeleteSong, Subject::song(song), records));
    }
    let song_of = |id| {
        from.songs
            .iter()
            .chain(to.songs.iter())
            .find(|s| s.id == id)
    };
    for a in from
        .arrangements
        .iter()
        .filter(|a| !arrs.contains(&a.id) && !claimed_arrs.contains(&a.id))
    {
        let Some(song) = song_of(a.song_id) else {
            continue;
        };
        let ids = BTreeSet::from([a.id]);
        let (p, c) = children(&ids, &mut claimed_pages, &mut claimed_pcs);
        let records = RecordSet {
            arrangements: vec![a.clone()],
            pages: p,
            personal_contents: c,
            ..RecordSet::default()
        };
        out.push((
            EditAction::DeleteArrangement,
            Subject::arrangement(song, a),
            records,
        ));
    }
    for page in from
        .pages
        .iter()
        .filter(|p| !pages.contains(&p.id) && !claimed_pages.contains(&p.id))
    {
        let Some(a) = from
            .arrangements
            .iter()
            .find(|a| a.id == page.arrangement_id)
        else {
            continue;
        };
        let Some(song) = song_of(a.song_id) else {
            continue;
        };
        // Like a deletion in the app: the arrangement as it was (for the page's place).
        let records = RecordSet {
            arrangements: vec![a.clone()],
            pages: vec![page.clone()],
            ..RecordSet::default()
        };
        out.push((
            EditAction::DeletePage,
            Subject::page(song, a, Some(page.id)),
            records,
        ));
    }
    for set in from.sets.iter().filter(|s| !sets.contains(&s.id)) {
        out.push((
            EditAction::DeleteSet,
            Subject::set(set, None),
            RecordSet::sets(vec![set.clone()]),
        ));
    }
    for show in from.shows.iter().filter(|s| !shows.contains(&s.id)) {
        out.push((
            EditAction::DeleteShow,
            Subject::show(show, None),
            RecordSet {
                shows: vec![show.clone()],
                ..RecordSet::default()
            },
        ));
    }
    for m in from.members.iter().filter(|m| !members.contains(&m.id)) {
        let c: Vec<_> = from
            .personal_contents
            .iter()
            .filter(|c| c.member_id == m.id && !pcs.contains(&c.id) && !claimed_pcs.contains(&c.id))
            .cloned()
            .collect();
        claimed_pcs.extend(c.iter().map(|c| c.id));
        out.push((
            EditAction::DeleteMember,
            Subject::member(m),
            RecordSet {
                members: vec![m.clone()],
                personal_contents: c,
                ..RecordSet::default()
            },
        ));
    }
    for c in from
        .personal_contents
        .iter()
        .filter(|c| !pcs.contains(&c.id) && !claimed_pcs.contains(&c.id))
    {
        let subject = from
            .members
            .iter()
            .find(|m| m.id == c.member_id)
            .map_or_else(Subject::empty, Subject::member);
        out.push((
            EditAction::DeletePersonalContent,
            subject,
            RecordSet {
                personal_contents: vec![c.clone()],
                ..RecordSet::default()
            },
        ));
    }
    out
}
