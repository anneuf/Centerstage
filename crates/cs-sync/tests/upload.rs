//! Batched asset upload (M4.2c, ADR-0019 §2.2) with a simulated host: a per-push size limit
//! (HTTP 413), interruptions before and after a push reaches the host, and a member clone
//! after every accepted push (no intermediate state may break a fetch). Also the asset hash
//! cache.

#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::fake_local::{FakeLocal, Peer};
use common::{bare, fixture_data, transport};
use cs_domain::asset::{Asset, AssetHash, AssetMime};
use cs_repo_format::sha256_hex;
use cs_sync::{
    CommitId, Git2Transport, LibraryRepo, RemotePolicy, RemoteUrl, SyncError, SyncOptions,
    SyncOutcome, SyncReport, Transport, UploadProgress, clone_library,
};

/// One push as the host saw it.
#[derive(Debug, Clone, Copy)]
struct PushRecord {
    /// New blob bytes (what the request body carries, uncompressed).
    bytes: u64,
    /// The part of `bytes` that are asset files.
    asset_bytes: u64,
    accepted: bool,
}

/// A local bare repository behind a simulated reverse proxy.
struct Host {
    inner: Git2Transport,
    bare: PathBuf,
    url: RemoteUrl,
    /// Largest accepted push (new blob bytes); larger → `ServerRefusedSize`.
    limit: Cell<u64>,
    /// Interrupt push number `n` (1-based, counting all pushes): before it reaches the host
    /// (`false`) or after (`true`, the client never learns it succeeded).
    interrupt: Cell<Option<(usize, bool)>>,
    pushes: RefCell<Vec<PushRecord>>,
    /// Member clones made after every accepted push.
    checks: Cell<usize>,
    check_root: PathBuf,
}

impl Host {
    fn new(root: &Path) -> Self {
        let (_repo, url) = bare(&root.join("remote.git"));
        Self {
            inner: transport(),
            bare: root.join("remote.git"),
            url,
            limit: Cell::new(u64::MAX),
            interrupt: Cell::new(None),
            pushes: RefCell::default(),
            checks: Cell::new(0),
            check_root: root.join("checks"),
        }
    }

    fn accepted(&self) -> Vec<PushRecord> {
        self.pushes
            .borrow()
            .iter()
            .copied()
            .filter(|p| p.accepted)
            .collect()
    }

    /// Bytes of the blobs reachable from `commit` that the host does not have.
    fn new_bytes(&self, repo: &LibraryRepo, commit: &CommitId) -> (u64, u64) {
        let local = git2::Repository::open(repo.workdir()).unwrap();
        let host = git2::Repository::open_bare(&self.bare).unwrap();
        let host_odb = host.odb().unwrap();
        let local_odb = local.odb().unwrap();
        let mut walk = local.revwalk().unwrap();
        walk.push(git2::Oid::from_str(commit.as_str()).unwrap())
            .unwrap();
        if let Ok(h) = host.refname_to_id("refs/heads/main")
            && local.find_commit(h).is_ok()
        {
            walk.hide(h).unwrap();
        }
        let mut seen = BTreeSet::new();
        let (mut bytes, mut asset_bytes) = (0u64, 0u64);
        for c in walk {
            let tree = local.find_commit(c.unwrap()).unwrap().tree().unwrap();
            tree.walk(git2::TreeWalkMode::PreOrder, |dir, e| {
                if e.kind() == Some(git2::ObjectType::Blob)
                    && !host_odb.exists(e.id())
                    && seen.insert(e.id())
                {
                    let size = local_odb.read_header(e.id()).unwrap().0 as u64;
                    bytes += size;
                    if dir == "assets/" {
                        asset_bytes += size;
                    }
                }
                git2::TreeWalkResult::Ok
            })
            .unwrap();
        }
        (bytes, asset_bytes)
    }

    /// A member joining now must be able to read the host's state.
    fn member_can_read(&self) {
        let n = self.checks.get() + 1;
        self.checks.set(n);
        let band = fixture_data().library.band.id;
        let (_repo, fetched) = clone_library(
            &transport(),
            &self.url,
            &self.check_root.join(n.to_string()),
            band,
        )
        .unwrap_or_else(|e| panic!("member fetch {n} failed: {e}"));
        let insp = fetched.inspection.expect("content");
        assert!(insp.is_writable(), "{:?}", insp.outcome.issues);
    }
}

impl Transport for Host {
    fn remote_head(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        self.inner.remote_head(repo)
    }

    fn fetch(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        self.inner.fetch(repo)
    }

    fn push(
        &self,
        repo: &LibraryRepo,
        commit: &CommitId,
        last_seen: Option<&CommitId>,
    ) -> Result<(), SyncError> {
        let n = self.pushes.borrow().len() + 1;
        let (bytes, asset_bytes) = self.new_bytes(repo, commit);
        let mut record = PushRecord {
            bytes,
            asset_bytes,
            accepted: false,
        };
        let interrupt = self.interrupt.get().filter(|(k, _)| *k == n);
        if interrupt.is_some_and(|(_, after)| !after) {
            self.interrupt.set(None);
            self.pushes.borrow_mut().push(record);
            return Err(SyncError::Network("connection lost (test)".into()));
        }
        if bytes > self.limit.get() {
            self.pushes.borrow_mut().push(record);
            return Err(SyncError::ServerRefusedSize);
        }
        let result = self.inner.push(repo, commit, last_seen);
        record.accepted = result.is_ok();
        self.pushes.borrow_mut().push(record);
        result?;
        self.member_can_read();
        if interrupt.is_some() {
            self.interrupt.set(None);
            return Err(SyncError::Network(
                "connection lost after upload (test)".into(),
            ));
        }
        Ok(())
    }
}

/// Deterministic incompressible bytes.
fn synthetic_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// Adds a synthetic image asset to the device's library (database + asset store + outbox).
fn add_asset(local: &FakeLocal, seed: u64, len: usize) -> Asset {
    let bytes = synthetic_bytes(seed, len);
    let hash: AssetHash = sha256_hex(&bytes).parse().unwrap();
    local.state.borrow_mut().assets.insert(hash.clone(), bytes);
    let band_id = local.lib().band.id;
    let asset = Asset {
        hash,
        band_id,
        mime: AssetMime::Png,
        size_bytes: len as u64,
        original_name: format!("synthetic-{seed}.png"),
        pdf_page_count: None,
    };
    let a = asset.clone();
    local.edit("asset", move |l| {
        l.assets.push(a);
        l.assets.sort_by(|x, y| x.hash.cmp(&y.hash));
    });
    asset
}

fn peer(root: &Path, url: &RemoteUrl, name: &str, local: FakeLocal) -> Peer {
    let band = fixture_data().library.band.id;
    let repo = LibraryRepo::init(&root.join(name), url, band).unwrap();
    Peer::new(repo, local, name)
}

fn sync(
    p: &mut Peer,
    t: &dyn Transport,
    budget: u64,
    progress: Option<&dyn Fn(UploadProgress)>,
) -> Result<SyncReport, SyncError> {
    p.clock += 60;
    let mut opts = SyncOptions::new(&p.identity, p.clock);
    opts.upload_budget_bytes = budget;
    opts.on_upload = progress;
    cs_sync::sync_once(&p.repo, Some(t), &p.local, opts)
}

const KB: usize = 1000;

/// Leader with the fixture plus six 40 kB synthetic assets (≈ 243 kB of assets).
fn leader(root: &Path, url: &RemoteUrl) -> Peer {
    let local = FakeLocal::leader();
    for seed in 1..=6 {
        add_asset(&local, seed, 40 * KB);
    }
    peer(root, url, "leader", local)
}

fn total_asset_bytes(p: &Peer) -> u64 {
    p.local.lib().assets.iter().map(|a| a.size_bytes).sum()
}

fn join_and_converge(root: &Path, host: &Host, leader: &Peer, name: &str) -> Peer {
    let mut m = peer(root, &host.url, name, FakeLocal::empty());
    let r = sync(&mut m, host, u64::MAX, None).unwrap();
    assert!(r.published, "{r:?}");
    assert_eq!(m.local.lib(), leader.local.lib());
    assert_eq!(
        m.local.state.borrow().assets,
        leader.local.state.borrow().assets,
        "asset store"
    );
    assert_eq!(
        m.repo.local_head().unwrap(),
        leader.repo.local_head().unwrap()
    );
    m
}

#[test]
fn first_upload_is_batched_and_every_pushed_state_is_readable() {
    let tmp = tempfile::tempdir().unwrap();
    let host = Host::new(tmp.path());
    let mut a = leader(tmp.path(), &host.url);
    let total = total_asset_bytes(&a);
    let budget = 100 * KB as u64;
    let seen = RefCell::new(Vec::new());
    let progress = |p: UploadProgress| seen.borrow_mut().push(p);
    let r = sync(&mut a, &host, budget, Some(&progress)).unwrap();
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    assert_eq!(
        a.local.pending(),
        0,
        "outbox cleared after the records push"
    );

    let pushes = host.accepted();
    // 243 kB in batches of ≤ 100 kB (two 40 kB files each, small fixture files fill up);
    // the last push carries the records plus the remaining assets that fit the budget.
    assert!(pushes.len() >= 3, "{pushes:?}");
    let (batches, last) = pushes.split_at(pushes.len() - 1);
    for (i, p) in batches.iter().enumerate() {
        assert!(p.asset_bytes <= budget, "{pushes:?}");
        // Besides assets, only the first batch carries something: manifest, band record and
        // Git files (a valid library without songs).
        let other = p.bytes - p.asset_bytes;
        assert!(
            if i == 0 {
                other < 5 * KB as u64
            } else {
                other == 0
            },
            "{pushes:?}"
        );
    }
    assert!(last[0].asset_bytes <= budget, "{pushes:?}");
    assert!(
        last[0].bytes - last[0].asset_bytes > 100 * KB as u64,
        "records last"
    );
    assert!(
        batches
            .iter()
            .all(|p| p.bytes - p.asset_bytes < 5 * KB as u64)
    );
    let sent: u64 = pushes.iter().map(|p| p.asset_bytes).sum();
    assert_eq!(sent, total, "every asset sent exactly once");
    assert_eq!(host.checks.get(), pushes.len(), "a member read every state");

    let seen = seen.into_inner();
    assert_eq!(seen.first().unwrap().bytes_done, 0);
    assert!(seen.windows(2).all(|w| w[0].bytes_done <= w[1].bytes_done));
    let end = seen.last().unwrap();
    assert_eq!((end.bytes_done, end.bytes_total), (total, total));
    assert_eq!(end.assets_done, a.local.lib().assets.len());
    assert_eq!(end.budget_bytes, budget);

    // A member converges; a second sync of the leader is a no-op.
    join_and_converge(tmp.path(), &host, &a, "m");
    let before = host.pushes.borrow().len();
    let r = sync(&mut a, &host, budget, None).unwrap();
    assert!(matches!(r.outcome, SyncOutcome::UpToDate(_)), "{r:?}");
    assert_eq!(host.pushes.borrow().len(), before);

    // A later sync adding assets batches on top of the remote head; the member's fetches of
    // the intermediate states see the library unchanged.
    for seed in 10..13 {
        add_asset(&a.local, seed, 60 * KB);
    }
    let r = sync(&mut a, &host, budget, None).unwrap();
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    let new = &host.accepted()[pushes.len()..];
    assert_eq!(
        new.len(),
        3,
        "two batches of one 60 kB file, then records + the third: {new:?}"
    );
    assert!(new.iter().all(|p| p.asset_bytes <= budget));
    join_and_converge(tmp.path(), &host, &a, "m2");
}

#[test]
fn server_refusing_size_gets_smaller_batches_and_an_oversized_asset_is_a_typed_error() {
    let tmp = tempfile::tempdir().unwrap();
    let host = Host::new(tmp.path());
    let mut a = leader(tmp.path(), &host.url);
    // The proxy accepts a bit more than the records alone, so records and assets do not fit
    // into one push.
    let records: u64 = {
        let files = cs_repo_format::export(&fixture_data()).unwrap();
        files.files().values().map(|b| b.len() as u64).sum()
    };
    // (+ 10 kB for the leader's asset records of the synthetic assets)
    let limit = records + 10 * KB as u64;
    host.limit.set(limit);
    let seen = RefCell::new(Vec::new());
    let progress = |p: UploadProgress| seen.borrow_mut().push(p);
    // Default budget (40 MiB): the first push is refused, the budget shrinks until it fits.
    let r = sync(
        &mut a,
        &host,
        cs_sync::DEFAULT_UPLOAD_BUDGET,
        Some(&progress),
    )
    .unwrap();
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    let all = host.pushes.borrow().clone();
    assert!(
        all.iter().any(|p| !p.accepted),
        "some pushes were refused: {all:?}"
    );
    assert!(all.iter().filter(|p| p.accepted).all(|p| p.bytes <= limit));
    let end = *seen.borrow().last().unwrap();
    assert!(end.budget_bytes < limit, "{end:?}");
    assert_eq!(end.bytes_done, total_asset_bytes(&a));
    join_and_converge(tmp.path(), &host, &a, "m");

    // A single asset larger than what the host accepts: typed error, nothing local changes.
    let big = add_asset(&a.local, 99, 250 * KB);
    let lib = a.local.lib();
    let err = sync(&mut a, &host, cs_sync::DEFAULT_UPLOAD_BUDGET, None).unwrap_err();
    match err {
        SyncError::AssetTooLargeForServer { path, size_bytes } => {
            assert_eq!(path, format!("assets/{}", big.file_name()));
            assert_eq!(size_bytes, 250 * KB as u64);
        }
        other => panic!("expected AssetTooLargeForServer, got {other:?}"),
    }
    assert_eq!(a.local.lib(), lib, "nothing local changed");
    assert!(a.local.pending() > 0, "the edit is still pending");
    // The host raises its limit: the next sync completes and the member converges.
    host.limit.set(u64::MAX);
    let r = sync(&mut a, &host, cs_sync::DEFAULT_UPLOAD_BUDGET, None).unwrap();
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    assert_eq!(a.local.pending(), 0);
    join_and_converge(tmp.path(), &host, &a, "m2");
}

/// Interrupts the first upload at push `n` (before or after it reaches the host), edits,
/// resumes. Returns whether the interruption happened (`n` within the push sequence).
fn interrupted_upload(n: usize, after: bool) -> bool {
    eprintln!("interrupt push {n}, after the upload: {after}");
    let tmp = tempfile::tempdir().unwrap();
    let host = Host::new(tmp.path());
    let mut a = leader(tmp.path(), &host.url);
    let total = total_asset_bytes(&a);
    let budget = 100 * KB as u64;
    host.interrupt.set(Some((n, after)));
    let first = sync(&mut a, &host, budget, None);
    let interrupted = first.is_err();
    if interrupted {
        assert!(matches!(first, Err(SyncError::Network(_))), "{first:?}");
        // An edit while offline.
        a.local.edit("song", |l| {
            l.songs[0].title = "Edited between batches".into()
        });
        let r = sync(&mut a, &host, budget, None).unwrap();
        assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
        assert!(!r.published, "joining our own batches publishes nothing");
    }
    assert_eq!(a.local.pending(), 0);
    let sent: u64 = host.accepted().iter().map(|p| p.asset_bytes).sum();
    assert_eq!(
        sent, total,
        "no asset sent twice (n = {n}, after = {after})"
    );
    let m = join_and_converge(tmp.path(), &host, &a, "m");
    if interrupted {
        assert_eq!(m.local.lib().songs[0].title, "Edited between batches");
    }
    interrupted
}

#[test]
fn interrupted_upload_resumes_without_resending_or_losing_edits() {
    for after in [false, true] {
        let mut n = 1;
        while interrupted_upload(n, after) {
            n += 1;
            assert!(n < 20, "too many pushes");
        }
        assert!(n > 3, "expected batches + records push, got {n}");
    }
}

#[test]
fn asset_hashes_are_computed_once_per_blob() {
    let tmp = tempfile::tempdir().unwrap();
    let host = Host::new(tmp.path());
    let mut a = leader(tmp.path(), &host.url);
    sync(&mut a, &host, u64::MAX, None).unwrap();
    let assets = a.local.lib().assets.len() as u64;

    // A joining member hashes each asset blob once, however often the sync inspects.
    let mut m = peer(tmp.path(), &host.url, "m", FakeLocal::empty());
    sync(&mut m, &host, u64::MAX, None).unwrap();
    assert_eq!(m.repo.asset_hashes_computed(), assets);
    let head = m.repo.local_head().unwrap().unwrap();
    m.repo.inspect(&head).unwrap();
    assert_eq!(m.repo.asset_hashes_computed(), assets);

    // The cache is persisted: a new handle (next app start) hashes nothing.
    let reopened = LibraryRepo::open(m.repo.workdir(), RemotePolicy::WITH_LOCAL).unwrap();
    let insp = reopened.inspect(&head).unwrap();
    assert!(insp.is_writable());
    assert_eq!(insp.outcome.assets.len() as u64, assets);
    assert_eq!(reopened.asset_hashes_computed(), 0);

    // The leader wrote the blobs from verified bytes: nothing hashed from the store.
    let leader = LibraryRepo::open(a.repo.workdir(), RemotePolicy::WITH_LOCAL).unwrap();
    leader
        .inspect(&a.repo.local_head().unwrap().unwrap())
        .unwrap();
    assert_eq!(leader.asset_hashes_computed(), 0);

    // A damaged cache file is ignored (the hashes are computed again).
    std::fs::write(
        m.repo.git_dir().join("centerstage-asset-hashes"),
        "not a cache\n",
    )
    .unwrap();
    let fresh = LibraryRepo::open(m.repo.workdir(), RemotePolicy::WITH_LOCAL).unwrap();
    assert!(fresh.inspect(&head).unwrap().is_writable());
    assert_eq!(fresh.asset_hashes_computed(), assets);
}
