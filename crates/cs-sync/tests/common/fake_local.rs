//! An in-memory [`LocalLibrary`] (the app database's role) for the record-sync tests.

use std::cell::RefCell;
use std::collections::BTreeMap;

use cs_domain::asset::AssetHash;
use cs_domain::id::{ArrangementId, SongId};
use cs_domain::library::BandLibrary;
use cs_repo_format::{AssetFile, sha256_hex};
use cs_sync::{
    CommitIdentity, DeletionGuard, LibraryRepo, LocalError, LocalLibrary, LocalSnapshot,
    PublishInfo, RecordCounts, ReviewDecision, SyncError, SyncOptions, SyncReport, Transport,
    removals, sync_once,
};

use super::{fixture_data, fixture_dir};

#[derive(Debug, Default)]
pub struct FakeState {
    pub library: Option<BandLibrary>,
    /// Outbox: record → seq.
    pub outbox: BTreeMap<String, i64>,
    pub next_seq: i64,
    pub assets: BTreeMap<AssetHash, Vec<u8>>,
    /// Trash entries written by publishes: (removed by, counts).
    pub trash: Vec<(Option<String>, RecordCounts)>,
    pub publishes: usize,
}

type Hook = Box<dyn FnMut(&mut FakeState)>;

#[derive(Default)]
pub struct FakeLocal {
    pub state: RefCell<FakeState>,
    /// Runs once at the start of the next publish (an edit racing the publish).
    pub before_publish: RefCell<Option<Hook>>,
}

/// The fixture's asset bytes by hash.
pub fn fixture_assets() -> BTreeMap<AssetHash, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(fixture_dir().join("assets")).unwrap() {
        let p = e.unwrap().path();
        let stem = p.file_stem().unwrap().to_str().unwrap().to_owned();
        out.insert(stem.parse().unwrap(), std::fs::read(&p).unwrap());
    }
    out
}

impl FakeLocal {
    /// A device holding the fixture library with every record pending (a leader before the
    /// first upload).
    pub fn leader() -> Self {
        let lib = fixture_data().library;
        let s = Self::default();
        {
            let mut st = s.state.borrow_mut();
            st.library = Some(lib);
            st.assets = fixture_assets();
        }
        s.mark("everything");
        s
    }

    /// A device without the band (joining).
    pub fn empty() -> Self {
        Self::default()
    }

    fn mark(&self, record: &str) {
        let mut st = self.state.borrow_mut();
        st.next_seq += 1;
        let seq = st.next_seq;
        st.outbox.insert(record.to_owned(), seq);
    }

    /// A local edit (database + outbox, as `cs-app` does in one transaction).
    pub fn edit(&self, record: &str, f: impl FnOnce(&mut BandLibrary)) {
        f(self.state.borrow_mut().library.as_mut().expect("library"));
        self.mark(record);
    }

    pub fn lib(&self) -> BandLibrary {
        self.state.borrow().library.clone().expect("library")
    }

    pub fn pending(&self) -> usize {
        self.state.borrow().outbox.len()
    }
}

impl LocalLibrary for FakeLocal {
    fn snapshot(&self) -> Result<LocalSnapshot, LocalError> {
        let st = self.state.borrow();
        Ok(LocalSnapshot {
            library: st.library.clone(),
            outbox_seq: st.outbox.values().copied().max().unwrap_or(0),
            resolved_conflicts: std::collections::BTreeSet::new(),
        })
    }

    fn read_asset(&self, asset: &AssetFile) -> std::io::Result<Vec<u8>> {
        self.state
            .borrow()
            .assets
            .get(&asset.hash)
            .cloned()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no asset"))
    }

    fn has_asset(&self, asset: &AssetFile) -> Result<bool, LocalError> {
        Ok(self.state.borrow().assets.contains_key(&asset.hash))
    }

    fn store_asset(&self, asset: &AssetFile, bytes: &[u8]) -> Result<(), LocalError> {
        assert_eq!(sha256_hex(bytes), asset.hash.as_str());
        self.state
            .borrow_mut()
            .assets
            .insert(asset.hash.clone(), bytes.to_vec());
        Ok(())
    }

    fn publish(
        &self,
        expected: &LocalSnapshot,
        library: &BandLibrary,
        info: &PublishInfo,
    ) -> Result<(), LocalError> {
        if let Some(mut hook) = self.before_publish.borrow_mut().take() {
            hook(&mut self.state.borrow_mut());
        }
        let mut st = self.state.borrow_mut();
        if st.library != expected.library {
            return Err(LocalError::Changed);
        }
        if let Some(before) = &st.library {
            let removed = removals(before, library);
            if removed.total() > 0 {
                st.trash.push((info.removed_by.clone(), removed));
            }
        }
        st.library = Some(library.clone());
        st.publishes += 1;
        Ok(())
    }

    fn clear_outbox(&self, up_to_seq: i64) -> Result<(), LocalError> {
        self.state
            .borrow_mut()
            .outbox
            .retain(|_, seq| *seq > up_to_seq);
        Ok(())
    }
}

/// One device: working copy + local database + member identity.
pub struct Peer {
    pub repo: LibraryRepo,
    pub local: FakeLocal,
    pub identity: CommitIdentity,
    pub clock: i64,
}

impl Peer {
    pub fn new(repo: LibraryRepo, local: FakeLocal, name: &str) -> Self {
        let member = fixture_data().library.members[0].id;
        Self {
            repo,
            local,
            identity: CommitIdentity::member(member, name),
            clock: 1_800_000_000,
        }
    }

    pub fn sync_with(
        &mut self,
        t: Option<&dyn Transport>,
        guard: DeletionGuard,
        review: Option<&ReviewDecision>,
    ) -> Result<SyncReport, SyncError> {
        self.clock += 60;
        let mut opts = SyncOptions::new(&self.identity, self.clock);
        opts.guard = guard;
        opts.review = review;
        sync_once(&self.repo, t, &self.local, opts)
    }

    pub fn sync(&mut self, t: &dyn Transport) -> SyncReport {
        self.sync_with(Some(t), DeletionGuard::default(), None)
            .expect("sync")
    }
}

/// Deletes a song like the app does: its arrangements, pages and personal content, and its
/// set entries.
pub fn delete_song(lib: &mut BandLibrary, song: SongId) {
    let arrs: Vec<ArrangementId> = lib
        .arrangements
        .iter()
        .filter(|a| a.song_id == song)
        .map(|a| a.id)
        .collect();
    lib.songs.retain(|s| s.id != song);
    lib.arrangements.retain(|a| !arrs.contains(&a.id));
    lib.pages.retain(|p| !arrs.contains(&p.arrangement_id));
    lib.personal_contents
        .retain(|c| !arrs.contains(&c.arrangement_id));
    for s in &mut lib.sets {
        s.entries.retain(|e| e.song_id != song);
    }
}
