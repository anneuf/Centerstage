//! "Review changes" end to end (M4.6): two desktops with their own library DB and band library
//! working copy, a local bare repository as the band library host. Different versions of a
//! song → review → keep mine / keep theirs / keep both → both devices converge; a sync stopped
//! by many removals → accept / restore → both converge. Synthetic fixtures only; no network.

use std::time::{SystemTime, UNIX_EPOCH};

use cs_app::edit::SongInput;
use cs_app::library::Library;
use cs_app::review::{RemovalChoice, VersionChoice, VersionItem};
use cs_app::sync_status::sync_due;
use cs_domain::id::{BandId, SongId};
use cs_domain::library::BandLibrary;
use cs_fixture_gen::{Spec, generate};
use cs_sync::{
    CommitIdentity, Git2Transport, LibraryRepo, LocalLibrary, RemotePolicy, RemoteUrl, Step,
    SyncError, SyncOptions, SyncOutcome, SyncReport,
};

fn now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_secs(),
    )
    .expect("time")
}

fn identity(name: &str) -> CommitIdentity {
    let id = if name == "a" {
        "0193c3f0-0000-7000-8000-00000000000a"
    } else {
        "0193c3f0-0000-7000-8000-00000000000b"
    };
    CommitIdentity::member(id.parse().expect("id"), name)
}

struct Device {
    lib: Library,
    repo: LibraryRepo,
    name: String,
}

impl Device {
    fn try_sync(&self, band: BandId, stop_at: Option<Step>) -> Result<SyncReport, SyncError> {
        let id = identity(&self.name);
        let t = Git2Transport::new();
        let hook = move |s: Step| {
            if Some(s) == stop_at {
                Err(SyncError::Cancelled)
            } else {
                Ok(())
            }
        };
        let mut opts = SyncOptions::new(&id, now());
        opts.on_step = Some(&hook);
        self.lib.sync_band(band, &self.repo, Some(&t), opts)
    }

    fn sync(&self, band: BandId) -> SyncReport {
        self.try_sync(band, None)
            .unwrap_or_else(|e| panic!("sync on {}: {e:?} ({e})", self.name))
    }

    fn library(&self, band: BandId) -> BandLibrary {
        self.lib
            .sync_target(band)
            .snapshot()
            .expect("snapshot")
            .library
            .expect("band")
    }

    fn title(&self, band: BandId, song: SongId) -> String {
        self.lib.song_detail(band, song).expect("song").title
    }

    fn rename(&self, band: BandId, song: SongId, title: &str) {
        let d = self.lib.song_detail(band, song).expect("detail");
        let input = SongInput {
            title: title.into(),
            ..SongInput::default()
        };
        self.lib
            .update_song(band, song, &d.revision, &input)
            .expect("update");
    }
}

struct Setup {
    _tmp: tempfile::TempDir,
    root: std::path::PathBuf,
    url: RemoteUrl,
    band: BandId,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().expect("tmp");
    let root = tmp.path().to_path_buf();
    let fixture = generate(&Spec::default()).expect("fixture");
    let gen_band = &fixture.bands[0];
    gen_band.write_repo(&root.join("folder")).expect("folder");
    let band = gen_band.data.library.band.id;
    git2::Repository::init_bare(root.join("remote.git")).expect("bare");
    let url = RemoteUrl::local(&root.join("remote.git")).expect("url");
    let lib = Library::open(&root.join("a")).expect("open");
    lib.import_repository(&root.join("folder")).expect("import");
    Setup {
        _tmp: tmp,
        root,
        url,
        band,
    }
}

fn device(s: &Setup, name: &str) -> Device {
    let data = s.root.join(name);
    let lib = Library::open(&data).expect("open");
    let dir = data.join("band-library");
    let repo = if dir.exists() {
        LibraryRepo::open(&dir, RemotePolicy::WITH_LOCAL).expect("open repo")
    } else {
        LibraryRepo::init(&dir, &s.url, s.band).expect("init repo")
    };
    Device {
        lib,
        repo,
        name: name.to_owned(),
    }
}

/// Both devices joined and converged.
fn two_devices(s: &Setup) -> (Device, Device) {
    let a = device(s, "a");
    assert!(matches!(a.sync(s.band).outcome, SyncOutcome::Pushed(_)));
    let b = device(s, "b");
    b.sync(s.band);
    assert_eq!(a.library(s.band), b.library(s.band));
    (a, b)
}

fn title_item(d: &Device, band: BandId, song: SongId) -> VersionItem {
    let list = d.lib.review_items(band).expect("review");
    let items: Vec<_> = list
        .versions
        .into_iter()
        .filter(|v| v.record_id == song.to_string())
        .collect();
    assert_eq!(items.len(), 1, "{} items: {items:?}", d.name);
    assert_eq!(items[0].field, "title");
    items.into_iter().next().expect("item")
}

/// A and B rename the same song; B merges (B's version active), A receives the merge.
fn conflicting_titles(s: &Setup) -> (Device, Device, SongId) {
    let (a, b) = two_devices(s);
    let song: SongId = a.lib.list_songs(s.band, None).expect("songs")[0]
        .id
        .parse()
        .expect("id");
    a.rename(s.band, song, "Title from A");
    b.rename(s.band, song, "Title from B");
    a.sync(s.band);
    let r = b.sync(s.band);
    assert!(!r.conflicts.is_empty(), "{r:?}");
    a.sync(s.band);
    assert_eq!(a.library(s.band), b.library(s.band));
    assert_eq!(a.title(s.band, song), "Title from B");
    for d in [&a, &b] {
        let st = d.lib.sync_status(s.band).expect("status");
        assert!(st.needs_review && st.review.versions.songs >= 1, "{st:?}");
        let item = title_item(d, s.band, song);
        assert!(item.mine_is_own, "{item:?}");
        let mine = if d.name == "a" {
            "Title from A"
        } else {
            "Title from B"
        };
        let theirs = if d.name == "a" {
            "Title from B"
        } else {
            "Title from A"
        };
        assert_eq!(
            item.mine.value.as_ref().and_then(|v| v.as_str()),
            Some(mine)
        );
        assert_eq!(
            item.theirs.value.as_ref().and_then(|v| v.as_str()),
            Some(theirs)
        );
        let other = if d.name == "a" { "b" } else { "a" };
        assert_eq!(item.theirs.by.as_deref(), Some(other));
        assert!(item.mine.at_ms.is_some() && item.theirs.at_ms.is_some());
        assert!(item.can_keep_both);
    }
    (a, b, song)
}

fn converge(s: &Setup, a: &Device, b: &Device) {
    for d in [a, b, a, b] {
        d.sync(s.band);
    }
    assert_eq!(a.library(s.band), b.library(s.band), "converged");
    for d in [a, b] {
        assert!(
            d.lib
                .review_items(s.band)
                .expect("review")
                .versions
                .is_empty(),
            "{}: nothing left to review",
            d.name
        );
        assert!(d.lib.pending_changes(s.band).expect("pending").is_empty());
        assert!(!d.lib.sync_status(s.band).expect("status").needs_review);
    }
}

#[test]
fn keep_mine_survives_interrupted_syncs_and_converges() {
    let s = setup();
    let (a, b, song) = conflicting_titles(&s);
    let item = title_item(&a, s.band, song);
    let r = a
        .lib
        .resolve_versions(s.band, &item.id, VersionChoice::KeepMine, None)
        .expect("resolve");
    assert!(!r.already_resolved && r.undo.is_some());
    assert_eq!(a.title(s.band, song), "Title from A");
    assert!(!a.lib.pending_changes(s.band).expect("pending").is_empty());
    // Idempotent.
    for choice in [VersionChoice::KeepMine, VersionChoice::KeepTheirs] {
        let again = a
            .lib
            .resolve_versions(s.band, &item.id, choice, None)
            .expect("again");
        assert!(again.already_resolved);
    }
    assert_eq!(a.title(s.band, song), "Title from A");
    // Crash after the resolution at every step of the next sync; the app restarts each time.
    let mut a = a;
    for step in [
        Step::LocalCommitted,
        Step::Fetched,
        Step::Pushed,
        Step::OutboxCleared,
    ] {
        let _ = a.try_sync(s.band, Some(step));
        drop(a);
        a = device(&s, "a");
        assert_eq!(a.title(s.band, song), "Title from A", "after {step:?}");
    }
    converge(&s, &a, &b);
    assert_eq!(b.title(s.band, song), "Title from A");
}

#[test]
fn keep_theirs_converges() {
    let s = setup();
    let (a, b, song) = conflicting_titles(&s);
    let item = title_item(&b, s.band, song);
    let r = b
        .lib
        .resolve_versions(s.band, &item.id, VersionChoice::KeepTheirs, None)
        .expect("resolve");
    assert!(!r.already_resolved);
    assert_eq!(b.title(s.band, song), "Title from A");
    converge(&s, &a, &b);
    assert_eq!(a.title(s.band, song), "Title from A");
}

#[test]
fn keep_both_makes_a_copy_and_converges() {
    let s = setup();
    let (a, b, song) = conflicting_titles(&s);
    let before = a.library(s.band);
    let item = title_item(&a, s.band, song);
    let r = a
        .lib
        .resolve_versions(s.band, &item.id, VersionChoice::KeepBoth, Some("Copy"))
        .expect("resolve");
    let copy = r.copy.expect("copy");
    assert_eq!(copy.record_type, "song");
    // The active version stays; the copy holds the other one (title replaced by the name).
    assert_eq!(a.title(s.band, song), "Title from B");
    let lib = a.library(s.band);
    assert_eq!(lib.songs.len(), before.songs.len() + 1);
    let arrs = |l: &BandLibrary, id: &str| {
        l.arrangements
            .iter()
            .filter(|x| x.song_id.to_string() == id)
            .count()
    };
    assert_eq!(
        arrs(&lib, &copy.record_id),
        arrs(&before, &song.to_string())
    );
    converge(&s, &a, &b);
    assert!(
        b.library(s.band)
            .songs
            .iter()
            .any(|x| x.id.to_string() == copy.record_id)
    );
}

/// A creates 12 songs (both devices get them), then removes them all; B's sync stops.
fn removal_stop(s: &Setup) -> (Device, Device, Vec<SongId>) {
    let (a, b) = two_devices(s);
    let input = |i: usize| SongInput {
        title: format!("Removal test {i}"),
        ..SongInput::default()
    };
    let ids: Vec<SongId> = (0..12)
        .map(|i| {
            a.lib
                .create_song(s.band, &input(i), "Standard")
                .expect("create")
                .value
                .id
                .parse()
                .expect("id")
        })
        .collect();
    a.sync(s.band);
    b.sync(s.band);
    for id in &ids {
        let d = a.lib.song_detail(s.band, *id).expect("detail");
        a.lib.delete_song(s.band, *id, &d.revision).expect("delete");
    }
    a.sync(s.band);
    let r = b.sync(s.band);
    assert!(matches!(r.outcome, SyncOutcome::NeedsReview(_)), "{r:?}");
    let st = b.lib.sync_status(s.band).expect("status");
    assert!(st.needs_review && st.review.removals_waiting, "{st:?}");
    assert!(
        !sync_due(&st, i64::MAX / 2, 0),
        "no automatic sync while waiting"
    );
    let list = b.lib.review_items(s.band).expect("review");
    let rem = list.removals.expect("removal stop");
    assert_eq!(rem.removed.songs, 12);
    assert_eq!(rem.removed_by, "a");
    assert_eq!(rem.records.len(), 12);
    assert!(
        rem.records
            .iter()
            .all(|r| r.name.starts_with("Removal test"))
    );
    assert!(rem.decision.is_none());
    // Synchronizing again without a decision stops again and changes nothing.
    assert!(matches!(
        b.sync(s.band).outcome,
        SyncOutcome::NeedsReview(_)
    ));
    assert!(b.library(s.band).songs.iter().any(|x| x.id == ids[0]));
    (a, b, ids)
}

fn decide(b: &Device, band: BandId, choice: RemovalChoice) {
    let id = b
        .lib
        .review_items(band)
        .expect("review")
        .removals
        .expect("stop")
        .id;
    assert!(b.lib.resolve_removals(band, &id, choice).expect("decide"));
    assert!(b.lib.resolve_removals(band, &id, choice).expect("again"));
    let st = b.lib.sync_status(band).expect("status");
    assert!(st.review.removals_decided && !st.review.removals_waiting);
    assert!(!st.needs_review);
}

#[test]
fn accepting_removals_moves_them_to_the_trash_and_converges() {
    let s = setup();
    let (a, b, ids) = removal_stop(&s);
    decide(&b, s.band, RemovalChoice::Accept);
    converge(&s, &a, &b);
    let lib = b.library(s.band);
    assert!(ids.iter().all(|id| lib.songs.iter().all(|x| x.id != *id)));
    let trash = b.lib.deleted_items(s.band).expect("trash");
    assert!(trash.len() >= 12, "removed songs are in the trash");
    assert!(
        b.lib
            .review_items(s.band)
            .expect("review")
            .removals
            .is_none()
    );
    // Gone: deciding again is a no-op.
    assert!(
        !b.lib
            .resolve_removals(s.band, "0000", RemovalChoice::Restore)
            .expect("gone")
    );
}

#[test]
fn restoring_removals_sends_them_back_and_converges() {
    let s = setup();
    let (a, b, ids) = removal_stop(&s);
    decide(&b, s.band, RemovalChoice::Restore);
    converge(&s, &a, &b);
    let lib = a.library(s.band);
    assert!(ids.iter().all(|id| lib.songs.iter().any(|x| x.id == *id)));
    assert!(
        b.lib
            .review_items(s.band)
            .expect("review")
            .removals
            .is_none()
    );
}
