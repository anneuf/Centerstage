//! One synchronization of a band library: [`sync_once`] (ADR-0011, ADR-0019 §4, M4.2b).
//!
//! ```text
//! lock → local step (export DB → commit; completes an interrupted sync) → fetch → merge
//!      → staging validation → deletion guard → commit → publish to the DB
//!      → push (asset batches first, retry) → clear the outbox
//! ```
//!
//! # Asset batches (M4.2c)
//!
//! The push goes through [`crate::push_batched`]: new asset files beyond
//! [`SyncOptions::upload_budget_bytes`] are pushed first in asset-only commits. A fetched
//! remote head that adds only asset files (this device's own batches after an interruption,
//! or another device's) is joined without a record merge and without publishing
//! ([`LibraryRepo::absorb_asset_commits`]).
//!
//! The local database is reached only through [`LocalLibrary`] (implemented by `cs-app` on
//! `cs-store`), so this crate never issues SQL.
//!
//! # Crash recovery
//!
//! The sync state file records the **materialized commit**: the commit whose content the
//! database holds (apart from edits made since). Every step is durable on its own (ref
//! compare-and-swap, atomic state file, one SQLite transaction per publish), and the order is
//! always *commit → publish → record as materialized*. If the local branch is ahead of the
//! materialized commit when a sync starts, the previous sync was interrupted between commit and
//! publish: the local step then merges the database (local side) with the branch head (remote
//! side) over the materialized commit (base) and publishes the result. Edits made in the
//! meantime are the local side of that merge, so they are never overwritten.
//!
//! # Never overwriting local edits
//!
//! [`LocalLibrary::publish`] receives the snapshot the merge was computed from and must refuse
//! ([`LocalError::Changed`]) if the database no longer matches it. The sync then merges again
//! (bounded); a library that keeps changing ends with [`SyncError::LocalBusy`], and the next
//! sync completes the publish.
//!
//! # Outbox
//!
//! A local commit records an **export point** (commit, highest outbox `seq` in the snapshot).
//! Once a pushed commit contains it, the outbox is cleared up to that `seq`; rows of later
//! edits have a higher `seq` and stay (ADR-0017). Publishing never writes the outbox.

use std::collections::BTreeSet;

use cs_domain::asset::AssetHash;
use cs_domain::library::BandLibrary;
use cs_repo_format::{AssetFile, AssetSource, BandData, ExportFiles, RecordKey, export};

use crate::dataset::{FileMap, MergeOptions, NewConflict, Staged, merge_files, stage};
use crate::inspect::Inspection;
use crate::merge::Sides;
use crate::sync::{PushOutcome, fetch_limited};
use crate::upload::{
    ABSORB_MESSAGE, DEFAULT_UPLOAD_BUDGET, UploadOptions, UploadProgress, push_batched,
};
use crate::{
    CommitId, CommitIdentity, CommitMeta, CommitOutcome, LibraryRepo, SyncError, Transport,
};

/// A consistent view of the band's records in the local database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSnapshot {
    /// The band's synchronized records; `None` if the band is not in the database yet (a
    /// member joining: the first sync creates it).
    pub library: Option<BandLibrary>,
    /// Highest outbox `seq` of the band in the same snapshot (0: no pending change).
    pub outbox_seq: i64,
    /// "Different versions" the musician resolved ([`crate::conflict_id`]s, M4.6): the next
    /// local commit leaves these `_conflicts` entries out. IDs not in the library are ignored.
    pub resolved_conflicts: BTreeSet<String>,
}

/// Errors of the local library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalError {
    /// The database changed since the snapshot (publish refused, nothing written).
    Changed,
    /// Anything else (database, file system); the message is shown in diagnostics.
    Failed(String),
}

impl From<LocalError> for SyncError {
    fn from(e: LocalError) -> Self {
        match e {
            LocalError::Changed => SyncError::LocalBusy,
            LocalError::Failed(m) => SyncError::Local(m),
        }
    }
}

/// Who removed records that a publish deletes (for the trash: "Removed by <member>, <date>",
/// ADR-0019 §4.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishInfo {
    /// Display name of the author of the remote change (`None`: a local recovery).
    pub removed_by: Option<String>,
    /// Commit time of that change (Unix seconds).
    pub at_unix_s: i64,
}

/// The local side of a sync: the app's database and asset store.
pub trait LocalLibrary {
    /// The band's records and the outbox high-water mark, in one read transaction.
    fn snapshot(&self) -> Result<LocalSnapshot, LocalError>;
    /// Bytes of a local asset (for local commits; checked against hash and size).
    fn read_asset(&self, asset: &AssetFile) -> std::io::Result<Vec<u8>>;
    /// Whether the asset store holds `asset` intact.
    fn has_asset(&self, asset: &AssetFile) -> Result<bool, LocalError>;
    /// Stores an incoming asset (bytes verified by the caller) before a publish uses it.
    fn store_asset(&self, asset: &AssetFile, bytes: &[u8]) -> Result<(), LocalError>;
    /// Replaces the band's records with `library` in **one transaction**, only if the
    /// database still holds `expected.library` (else [`LocalError::Changed`], nothing
    /// written). Records that disappear go to the local trash (attributed with `info`). Never
    /// writes the outbox (these changes come from the band library).
    fn publish(
        &self,
        expected: &LocalSnapshot,
        library: &BandLibrary,
        info: &PublishInfo,
    ) -> Result<(), LocalError>;
    /// Removes outbox rows with `seq <= up_to_seq` (their changes reached the band library).
    fn clear_outbox(&self, up_to_seq: i64) -> Result<(), LocalError>;
}

/// The durable steps of a sync, reported to [`SyncOptions::on_step`] after they happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// The local export was committed (or was unchanged).
    LocalCommitted,
    /// A fetch was accepted.
    Fetched,
    /// The local branch moved to a merge result (merge commit or fast-forward).
    MergeCommitted,
    /// A merge result was published to the database.
    Published,
    /// The state file records the materialized commit.
    Materialized,
    /// The remote branch was updated.
    Pushed,
    /// The outbox was cleared up to the export point.
    OutboxCleared,
}

/// Mass deletion guard (ADR-0019 §4.2, owner answer Q7: more than 10 items or more than 25 %).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeletionGuard {
    /// Stop when more than this many songs, sets, shows, arrangements or pages would be
    /// removed ([`DeletionGuard::trips_between`]).
    pub max_items: usize,
    /// Stop when more than this percentage of the members, songs, sets, shows, arrangements
    /// or pages would be removed …
    pub max_percent: usize,
    /// … and at least this many records of that type (so removing one of three songs does
    /// not stop the sync).
    pub min_items_for_percent: usize,
}

impl Default for DeletionGuard {
    fn default() -> Self {
        Self {
            max_items: 10,
            max_percent: 25,
            min_items_for_percent: 3,
        }
    }
}

/// Removed records per type.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecordCounts {
    pub members: usize,
    pub songs: usize,
    pub arrangements: usize,
    pub pages: usize,
    pub sets: usize,
    pub shows: usize,
    pub personal_contents: usize,
}

impl RecordCounts {
    fn of(lib: &BandLibrary) -> Self {
        Self {
            members: lib.members.len(),
            songs: lib.songs.len(),
            arrangements: lib.arrangements.len(),
            pages: lib.pages.len(),
            sets: lib.sets.len(),
            shows: lib.shows.len(),
            personal_contents: lib.personal_contents.len(),
        }
    }

    /// Total number of records.
    #[must_use]
    pub fn total(self) -> usize {
        self.members
            + self.songs
            + self.arrangements
            + self.pages
            + self.sets
            + self.shows
            + self.personal_contents
    }
}

fn removed_ids<T, K: Ord>(before: &[T], after: &[T], key: impl Fn(&T) -> K) -> usize {
    let keep: BTreeSet<K> = after.iter().map(&key).collect();
    before.iter().filter(|r| !keep.contains(&key(r))).count()
}

/// Keys of the records of `before` that are not in `after` (assets left out).
#[must_use]
pub fn removed_keys(before: &BandLibrary, after: &BandLibrary) -> Vec<RecordKey> {
    let keep = record_keys(after);
    record_keys(before)
        .into_iter()
        .filter(|k| !keep.contains(k) && !matches!(k, RecordKey::Asset(_) | RecordKey::Band))
        .collect()
}

/// Records of `before` that are not in `after`.
#[must_use]
pub fn removals(before: &BandLibrary, after: &BandLibrary) -> RecordCounts {
    RecordCounts {
        members: removed_ids(&before.members, &after.members, |r| r.id),
        songs: removed_ids(&before.songs, &after.songs, |r| r.id),
        arrangements: removed_ids(&before.arrangements, &after.arrangements, |r| r.id),
        pages: removed_ids(&before.pages, &after.pages, |r| r.id),
        sets: removed_ids(&before.sets, &after.sets, |r| r.id),
        shows: removed_ids(&before.shows, &after.shows, |r| r.id),
        personal_contents: removed_ids(&before.personal_contents, &after.personal_contents, |r| {
            r.id
        }),
    }
}

impl DeletionGuard {
    /// Whether removing `removed` out of `before` needs a review. Counts the records musicians
    /// manage (members, songs, sets, shows); see [`DeletionGuard::trips_between`] for the
    /// complete rule including pages and arrangements.
    #[must_use]
    pub fn trips(&self, removed: RecordCounts, before: RecordCounts) -> bool {
        [
            (removed.songs, before.songs),
            (removed.sets, before.sets),
            (removed.shows, before.shows),
        ]
        .iter()
        .any(|(r, b)| self.exceeds(*r, *b))
            || self.exceeds_percent(removed.members, before.members)
    }

    /// Whether the change from `before` to `after` needs a review: [`DeletionGuard::trips`],
    /// plus arrangements removed while their song stays and pages removed while their
    /// arrangement stays, with the same thresholds per type (M4.8 L6: emptying every song
    /// while keeping the songs is a mass deletion). Pages and arrangements that go with their
    /// removed song are its parts: deleting one song with many pages is not a mass deletion.
    #[must_use]
    pub fn trips_between(&self, before: &BandLibrary, after: &BandLibrary) -> bool {
        if self.trips(removals(before, after), RecordCounts::of(before)) {
            return true;
        }
        let songs: BTreeSet<_> = after.songs.iter().map(|s| s.id).collect();
        let arrangements: BTreeSet<_> = after.arrangements.iter().map(|a| a.id).collect();
        let pages: BTreeSet<_> = after.pages.iter().map(|p| p.id).collect();
        let removed_arrangements = before
            .arrangements
            .iter()
            .filter(|a| !arrangements.contains(&a.id) && songs.contains(&a.song_id))
            .count();
        let removed_pages = before
            .pages
            .iter()
            .filter(|p| !pages.contains(&p.id) && arrangements.contains(&p.arrangement_id))
            .count();
        self.exceeds(removed_arrangements, before.arrangements.len())
            || self.exceeds(removed_pages, before.pages.len())
    }

    fn exceeds(&self, removed: usize, before: usize) -> bool {
        removed > self.max_items || self.exceeds_percent(removed, before)
    }

    fn exceeds_percent(&self, removed: usize, before: usize) -> bool {
        removed >= self.min_items_for_percent.max(1) && removed * 100 > self.max_percent * before
    }
}

/// The musician's answer to a [`DeletionReview`]: valid only for that remote head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewDecision {
    pub remote: CommitId,
    /// `true`: apply the removals (they go to the trash); `false`: keep ours (records the
    /// remote side removed and this device did not change are kept and sent back).
    pub apply_deletions: bool,
}

/// A sync stopped by the deletion guard; nothing was committed or published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionReview {
    /// The remote head the review is about (pass back in [`ReviewDecision::remote`]).
    pub remote: CommitId,
    /// Author of the remote head ("Alice removed 120 songs").
    pub removed_by: String,
    /// Time of that change (Unix seconds).
    pub removed_at_unix_s: i64,
    pub removed: RecordCounts,
    pub before: RecordCounts,
    /// The records that would be removed (sorted; assets are not listed).
    pub removed_records: Vec<RecordKey>,
}

/// Options of [`sync_once`].
#[derive(Clone, Copy)]
pub struct SyncOptions<'a> {
    /// Author of local and merge commits.
    pub identity: &'a CommitIdentity,
    /// Commit time (Unix seconds, UTC).
    pub now_unix_s: i64,
    /// Push attempts (push races are fetched, merged and pushed again).
    pub max_push_attempts: u32,
    pub guard: DeletionGuard,
    /// Answer to an earlier [`SyncOutcome::NeedsReview`].
    pub review: Option<&'a ReviewDecision>,
    /// Called after every durable step; an error ends the sync there (cancel, tests that
    /// interrupt at every step).
    pub on_step: Option<&'a dyn Fn(Step) -> Result<(), SyncError>>,
    /// Asset bytes per push ([`crate::push_batched`]; default 40 MiB, ADR-0019 §2.2).
    pub upload_budget_bytes: u64,
    /// Upload progress (assets and bytes), called on the sync's thread.
    pub on_upload: Option<&'a dyn Fn(UploadProgress)>,
    /// Most bytes one fetch may receive (`None`: the transport's default,
    /// [`crate::DEFAULT_MAX_FETCH_BYTES`]); more → [`SyncError::DownloadTooLarge`].
    pub max_fetch_bytes: Option<u64>,
}

impl std::fmt::Debug for SyncOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncOptions")
            .field("now_unix_s", &self.now_unix_s)
            .field("max_push_attempts", &self.max_push_attempts)
            .field("guard", &self.guard)
            .field("review", &self.review)
            .field("upload_budget_bytes", &self.upload_budget_bytes)
            .field("max_fetch_bytes", &self.max_fetch_bytes)
            .finish_non_exhaustive()
    }
}

impl<'a> SyncOptions<'a> {
    /// Defaults: 3 push attempts, the default guard, no review, no step hook, 40 MiB upload
    /// budget, no upload progress.
    #[must_use]
    pub fn new(identity: &'a CommitIdentity, now_unix_s: i64) -> Self {
        Self {
            identity,
            now_unix_s,
            max_push_attempts: 3,
            guard: DeletionGuard::default(),
            review: None,
            on_step: None,
            upload_budget_bytes: DEFAULT_UPLOAD_BUDGET,
            on_upload: None,
            max_fetch_bytes: None,
        }
    }
}

/// How a sync ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncOutcome {
    /// No transport: local commit and recovery only.
    LocalOnly,
    /// The remote holds the local head already.
    UpToDate(Option<CommitId>),
    /// The local head was pushed.
    Pushed(CommitId),
    /// The deletion guard stopped before publishing (ADR-0019 §4.2 "Review changes").
    NeedsReview(DeletionReview),
    /// The remote head cannot be merged by this app (blocking issues or a newer format):
    /// the library is read-only (ADR-0011). Local changes stay local.
    ReadOnly {
        remote: CommitId,
        blockers: Vec<String>,
    },
}

/// Result of [`sync_once`].
#[derive(Debug, Clone, PartialEq)]
pub struct SyncReport {
    pub outcome: SyncOutcome,
    /// The local branch head afterwards.
    pub head: Option<CommitId>,
    /// Local commits created by this sync (export and merge commits).
    pub commits: Vec<CommitId>,
    /// Whether data from the band library was published to the database.
    pub published: bool,
    /// Conflicts created by merges of this sync ("different versions").
    pub conflicts: Vec<NewConflict>,
    /// Outbox rows up to this `seq` were cleared.
    pub outbox_cleared_up_to: Option<i64>,
}

const LOCAL_ROUNDS: usize = 3;

struct Ctx<'a> {
    repo: &'a LibraryRepo,
    local: &'a dyn LocalLibrary,
    opts: SyncOptions<'a>,
    report: SyncReport,
}

/// A commit's content after the barriers.
struct Content {
    data: BandData,
    files: FileMap,
    assets: BTreeSet<AssetHash>,
}

impl Content {
    fn from_inspection(insp: Inspection) -> Result<Self, SyncError> {
        let assets = insp.outcome.assets.iter().map(|a| a.hash.clone()).collect();
        let data = insp.outcome.data;
        let files = export(&data)
            .map_err(|e| SyncError::MergeInvalid {
                issues: vec![format!("commit {}: {e}", insp.commit)],
            })?
            .files()
            .clone();
        Ok(Self {
            data,
            files,
            assets,
        })
    }
}

struct LocalAssets<'a>(&'a dyn LocalLibrary);

impl AssetSource for LocalAssets<'_> {
    fn read_asset(&self, asset: &AssetFile) -> std::io::Result<Vec<u8>> {
        self.0.read_asset(asset)
    }
}

fn record_keys(lib: &BandLibrary) -> BTreeSet<RecordKey> {
    let mut k = BTreeSet::new();
    k.insert(RecordKey::Band);
    k.extend(lib.members.iter().map(|r| RecordKey::Member(r.id)));
    k.extend(lib.songs.iter().map(|r| RecordKey::Song(r.id)));
    k.extend(
        lib.arrangements
            .iter()
            .map(|r| RecordKey::Arrangement(r.id)),
    );
    k.extend(lib.pages.iter().map(|r| RecordKey::Page(r.id)));
    k.extend(lib.sets.iter().map(|r| RecordKey::Set(r.id)));
    k.extend(lib.shows.iter().map(|r| RecordKey::Show(r.id)));
    k.extend(
        lib.personal_contents
            .iter()
            .map(|r| RecordKey::PersonalContent(r.id)),
    );
    k.extend(lib.assets.iter().map(|r| RecordKey::Asset(r.hash.clone())));
    k
}

/// The database's library as files, carrying the preserved fields (`_conflicts`, fields of
/// newer apps) and manifest values of the materialized commit.
fn local_export(
    snap: &LocalSnapshot,
    materialized: Option<&Content>,
) -> Result<Option<ExportFiles>, SyncError> {
    let Some(lib) = &snap.library else {
        return Ok(None);
    };
    let keys = record_keys(lib);
    let mut data = BandData::new(lib.clone());
    if let Some(m) = materialized {
        data.repo = m.data.repo.clone();
        data.preserved = m
            .data
            .preserved
            .iter()
            .filter(|(k, _)| keys.contains(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        crate::review::drop_resolved(&mut data.preserved, &snap.resolved_conflicts);
    }
    data.normalize();
    export(&data)
        .map(Some)
        .map_err(|e| SyncError::Local(format!("the local library cannot be exported: {e}")))
}

impl Ctx<'_> {
    fn step(&self, s: Step) -> Result<(), SyncError> {
        match self.opts.on_step {
            Some(f) => f(s),
            None => Ok(()),
        }
    }

    fn content(&self, commit: Option<&CommitId>) -> Result<Option<Content>, SyncError> {
        commit
            .map(|c| self.repo.inspect(c).and_then(Content::from_inspection))
            .transpose()
    }

    fn meta(&self, message: &str, merge_parent: Option<CommitId>) -> CommitMeta {
        CommitMeta {
            identity: self.opts.identity.clone(),
            message: message.to_owned(),
            time_unix_s: self.opts.now_unix_s,
            merge_parent,
        }
    }

    fn commit(&mut self, files: &ExportFiles, meta: &CommitMeta) -> Result<CommitId, SyncError> {
        let out = self
            .repo
            .commit_export(files, &LocalAssets(self.local), meta)?;
        if let CommitOutcome::Created(c) = &out {
            self.report.commits.push(c.clone());
        }
        Ok(out.head().clone())
    }

    /// Three-way merge + staging validation.
    fn merge(
        &self,
        base: Option<&Content>,
        local: Option<&ExportFiles>,
        remote: &Content,
        sides: Sides<'_>,
        opts: MergeOptions,
    ) -> Result<Staged, SyncError> {
        let empty = FileMap::new();
        let b = base.map_or(&empty, |c| &c.files);
        let l = local.map_or(&empty, ExportFiles::files);
        let merged = merge_files(b, l, &remote.files, sides, opts);
        let mut available: BTreeSet<AssetHash> = remote.assets.clone();
        if let Some(base) = base {
            available.extend(base.assets.iter().cloned());
        }
        if let Some(local) = local {
            available.extend(local.assets().iter().map(|a| a.hash.clone()));
        }
        stage(
            merged,
            l,
            &remote.files,
            b,
            self.repo.band_id(),
            &available,
            sides,
        )
    }

    /// Copies assets the published library needs from `commit` into the asset store.
    fn ensure_assets(&self, commit: &CommitId, files: &ExportFiles) -> Result<(), SyncError> {
        for a in files.assets() {
            if !self.local.has_asset(a)? {
                let bytes = self.repo.asset_bytes(commit, a)?;
                self.local.store_asset(a, &bytes)?;
            }
        }
        Ok(())
    }

    fn info(&self, remote: Option<&CommitId>) -> PublishInfo {
        match remote.and_then(|r| self.repo.commit_author(r).ok()) {
            Some((name, at)) => PublishInfo {
                removed_by: Some(name),
                at_unix_s: at,
            },
            None => PublishInfo {
                removed_by: None,
                at_unix_s: self.opts.now_unix_s,
            },
        }
    }

    fn materialize(&self, head: &CommitId, outbox_seq: i64) -> Result<(), SyncError> {
        self.repo.update_state(|st| {
            st.set_materialized(Some(head));
            let newer = st.export_point().is_none_or(|(_, seq)| outbox_seq > seq);
            if outbox_seq > 0 && newer {
                st.set_export_point(Some((head, outbox_seq)));
            }
        })?;
        self.step(Step::Materialized)
    }

    /// Local step: commits the database's state; completes an interrupted sync (module docs).
    fn local_step(&mut self) -> Result<(), SyncError> {
        for _ in 0..LOCAL_ROUNDS {
            let materialized = self.repo.state()?.materialized();
            let head = self.repo.local_head()?;
            let snap = self.local.snapshot()?;
            let m_content = self.content(materialized.as_ref())?;
            let local_files = local_export(&snap, m_content.as_ref())?;
            if head == materialized {
                let Some(files) = local_files else {
                    return Ok(()); // nothing local, nothing in the library
                };
                let h1 = self.commit(&files, &self.meta("Local changes", None))?;
                self.step(Step::LocalCommitted)?;
                return self.materialize(&h1, snap.outbox_seq);
            }
            // Interrupted between commit and publish (or a fresh clone): publish the head.
            let Some(h) = head else {
                return Err(SyncError::StateFile {
                    path: self.repo.git_dir().join(crate::state::STATE_FILE),
                    reason: "materialized commit without a local branch".into(),
                });
            };
            let h_content = self
                .content(Some(&h))?
                .ok_or(SyncError::UnknownCommit(h.clone()))?;
            let local_name = materialized
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            let sides = Sides {
                local_commit: &local_name,
                remote_commit: h.as_str(),
            };
            let staged = self.merge(
                m_content.as_ref(),
                local_files.as_ref(),
                &h_content,
                sides,
                MergeOptions::default(),
            )?;
            let h1 = self.commit(&staged.files, &self.meta("Local changes", None))?;
            self.step(Step::LocalCommitted)?;
            self.ensure_assets(&h1, &staged.files)?;
            match self
                .local
                .publish(&snap, &staged.data.library, &self.info(Some(&h)))
            {
                Ok(()) => {}
                Err(LocalError::Changed) => continue,
                Err(e) => return Err(e.into()),
            }
            self.report.published = true;
            self.report.conflicts.extend(staged.conflicts);
            self.step(Step::Published)?;
            return self.materialize(&h1, snap.outbox_seq);
        }
        Err(SyncError::LocalBusy)
    }

    /// Merges the accepted remote head into the local branch and publishes the result.
    fn merge_remote(
        &mut self,
        remote: &CommitId,
        insp: Inspection,
    ) -> Result<Option<DeletionReview>, SyncError> {
        let Some(head) = self.repo.local_head()? else {
            // Nothing local yet: adopt the remote head; the local step publishes it.
            self.repo.set_local_head(None, remote)?;
            self.step(Step::MergeCommitted)?;
            self.local_step()?;
            return Ok(None);
        };
        if self.repo.is_ancestor(remote, &head)? {
            return Ok(None);
        }
        let base_id = self.repo.merge_base(&head, remote)?;
        let base = self.content(base_id.as_ref())?;
        let snap = self.local.snapshot()?;
        let h_content = self.content(Some(&head))?;
        let local_files = local_export(&snap, h_content.as_ref())?;
        let remote_content = Content::from_inspection(insp)?;
        let review = self.opts.review.filter(|r| r.remote == *remote);
        let opts = MergeOptions {
            apply_remote_deletions: review.is_none_or(|r| r.apply_deletions),
        };
        let sides = Sides {
            local_commit: head.as_str(),
            remote_commit: remote.as_str(),
        };
        let staged = self.merge(
            base.as_ref(),
            local_files.as_ref(),
            &remote_content,
            sides,
            opts,
        )?;
        if let Some(snap_lib) = &snap.library
            && review.is_none()
        {
            let removed = removals(snap_lib, &staged.data.library);
            let before = RecordCounts::of(snap_lib);
            if self
                .opts
                .guard
                .trips_between(snap_lib, &staged.data.library)
            {
                let (removed_by, removed_at_unix_s) = self.repo.commit_author(remote)?;
                return Ok(Some(DeletionReview {
                    remote: remote.clone(),
                    removed_by,
                    removed_at_unix_s,
                    removed,
                    before,
                    removed_records: removed_keys(snap_lib, &staged.data.library),
                }));
            }
        }
        let new_head = if self.repo.is_ancestor(&head, remote)? {
            self.repo.set_local_head(Some(&head), remote)?;
            self.commit(&staged.files, &self.meta("Local changes", None))?
        } else {
            self.commit(
                &staged.files,
                &self.meta("Band library changes merged", Some(remote.clone())),
            )?
        };
        self.step(Step::MergeCommitted)?;
        self.ensure_assets(&new_head, &staged.files)?;
        match self
            .local
            .publish(&snap, &staged.data.library, &self.info(Some(remote)))
        {
            Ok(()) => {
                self.report.published = true;
                self.report.conflicts.extend(staged.conflicts);
                self.step(Step::Published)?;
                self.materialize(&new_head, snap.outbox_seq)?;
            }
            Err(LocalError::Changed) => {
                // Edits arrived meanwhile: merge them over the materialized commit.
                self.report.conflicts.extend(staged.conflicts);
                self.local_step()?;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(None)
    }

    fn clear_outbox(&mut self) -> Result<(), SyncError> {
        let st = self.repo.state()?;
        let (Some((commit, seq)), Some(remote)) = (st.export_point(), st.last_seen_remote()) else {
            return Ok(());
        };
        if !self.repo.is_ancestor(&commit, &remote)? {
            return Ok(());
        }
        self.local.clear_outbox(seq)?;
        self.repo.update_state(|st| {
            if st
                .export_point()
                .is_some_and(|(c, s)| c == commit && s == seq)
            {
                st.set_export_point(None);
            }
        })?;
        self.report.outbox_cleared_up_to = Some(seq);
        self.step(Step::OutboxCleared)
    }
}

/// One synchronization of `repo` with the local library (module documentation).
/// `transport: None` runs the local step only (offline, or before the library is shared).
///
/// Errors leave everything consistent: the next call completes what was interrupted.
pub fn sync_once(
    repo: &LibraryRepo,
    transport: Option<&dyn Transport>,
    local: &dyn LocalLibrary,
    opts: SyncOptions<'_>,
) -> Result<SyncReport, SyncError> {
    let _lock = repo.try_lock()?;
    let mut ctx = Ctx {
        repo,
        local,
        opts,
        report: SyncReport {
            outcome: SyncOutcome::LocalOnly,
            head: None,
            commits: Vec::new(),
            published: false,
            conflicts: Vec::new(),
            outbox_cleared_up_to: None,
        },
    };
    ctx.local_step()?;
    if let Some(t) = transport {
        ctx.report.outcome = remote_steps(&mut ctx, t)?;
        if matches!(
            ctx.report.outcome,
            SyncOutcome::Pushed(_) | SyncOutcome::UpToDate(_)
        ) {
            ctx.clear_outbox()?;
        }
    }
    ctx.report.head = repo.local_head()?;
    Ok(ctx.report)
}

fn remote_steps(ctx: &mut Ctx<'_>, t: &dyn Transport) -> Result<SyncOutcome, SyncError> {
    let max = ctx.opts.max_push_attempts.max(1);
    for attempt in 1..=max {
        let fetched = fetch_limited(t, ctx.repo, ctx.opts.max_fetch_bytes)?;
        ctx.step(Step::Fetched)?;
        if let Some(remote) = &fetched.remote_head {
            let contained = match ctx.repo.local_head()? {
                Some(h) => ctx.repo.is_ancestor(remote, &h)?,
                None => false,
            };
            if !contained {
                let insp = match fetched.inspection {
                    Some(i) if i.commit == *remote => i,
                    _ => ctx.repo.inspect(remote)?,
                };
                if !insp.is_writable() {
                    return Ok(SyncOutcome::ReadOnly {
                        remote: remote.clone(),
                        blockers: insp
                            .outcome
                            .write_blockers()
                            .map(ToString::to_string)
                            .collect(),
                    });
                }
                let absorbed = match ctx.repo.local_head()? {
                    Some(head) => ctx.repo.absorb_asset_commits(
                        &head,
                        remote,
                        &ctx.meta(ABSORB_MESSAGE, None),
                    )?,
                    None => None,
                };
                if let Some(c) = absorbed {
                    ctx.report.commits.push(c);
                    ctx.step(Step::MergeCommitted)?;
                } else if let Some(review) = ctx.merge_remote(remote, insp)? {
                    return Ok(SyncOutcome::NeedsReview(review));
                }
            }
        }
        let before = ctx.repo.local_head()?;
        let upload = UploadOptions {
            budget_bytes: ctx.opts.upload_budget_bytes,
            on_progress: ctx.opts.on_upload,
        };
        match push_batched(t, ctx.repo, &upload, ctx.opts.identity, ctx.opts.now_unix_s) {
            Ok(PushOutcome::Pushed(c)) => {
                if before.as_ref() != Some(&c) {
                    ctx.report.commits.push(c.clone());
                }
                ctx.step(Step::Pushed)?;
                return Ok(SyncOutcome::Pushed(c));
            }
            Ok(PushOutcome::UpToDate(c)) => return Ok(SyncOutcome::UpToDate(Some(c))),
            Ok(PushOutcome::NothingToPush) => return Ok(SyncOutcome::UpToDate(None)),
            Err(SyncError::NonFastForward | SyncError::NeedsMerge { .. }) if attempt < max => {}
            Err(SyncError::NonFastForward | SyncError::NeedsMerge { .. }) => break,
            Err(e) => return Err(e),
        }
    }
    Err(SyncError::RetryExhausted { attempts: max })
}

/// Counts used by the guard, exposed for the UI's review text.
#[must_use]
pub fn record_counts(lib: &BandLibrary) -> RecordCounts {
    RecordCounts::of(lib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_thresholds() {
        let g = DeletionGuard::default();
        let before = RecordCounts {
            songs: 100,
            sets: 4,
            ..RecordCounts::default()
        };
        let r = |songs, sets| RecordCounts {
            songs,
            sets,
            ..RecordCounts::default()
        };
        assert!(!g.trips(r(10, 0), before));
        assert!(g.trips(r(11, 0), before));
        // 2 of 4 sets is 50 %, but below the minimum count.
        assert!(!g.trips(r(0, 2), before));
        let before = RecordCounts {
            songs: 8,
            pages: 10,
            ..RecordCounts::default()
        };
        let pages = RecordCounts {
            pages: 9,
            ..RecordCounts::default()
        };
        assert!(
            !g.trips(pages, before),
            "parts of songs: see `trips_between` (tests/guard.rs)"
        );
        assert!(g.trips(r(3, 0), before)); // 37.5 %
        assert!(!g.trips(r(2, 0), before));
    }
}
