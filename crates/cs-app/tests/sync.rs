//! Band library sync against the real library DB (M4.2b): two desktops converge through a
//! local bare repository, incoming deletions land in the trash and can be restored, the outbox
//! is cleared after the push, and a sync process killed at arbitrary moments recovers without
//! losing edits. Synthetic fixtures only (`cs-fixture-gen`); no network.
//!
//! The kill test's child is this test binary itself, started with [`CHILD_ENV`] set
//! (`sync_crash_child` does nothing without it).

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cs_app::edit::{EditAction, SongInput};
use cs_app::library::Library;
use cs_domain::id::{BandId, SongId};
use cs_fixture_gen::{Spec, generate};
use cs_sync::{
    CommitIdentity, Git2Transport, LibraryRepo, LocalLibrary, RemotePolicy, RemoteUrl, SyncOptions,
    SyncOutcome, SyncReport,
};

const CHILD_ENV: &str = "CS_APP_SYNC_CRASH_DIR";
const BAND_ENV: &str = "CS_APP_SYNC_CRASH_BAND";
const TITLE_PREFIX: &str = "Sync crash ";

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
    CommitIdentity::member(
        "0193c3f0-0000-7000-8000-00000000000a".parse().expect("id"),
        name,
    )
}

/// A device: data dir with the library DB, and the band library working copy.
struct Device {
    lib: Library,
    repo: LibraryRepo,
    name: String,
}

impl Device {
    fn sync(&self, band: BandId) -> SyncReport {
        let id = identity(&self.name);
        let t = Git2Transport::new();
        self.lib
            .sync_band(band, &self.repo, Some(&t), SyncOptions::new(&id, now()))
            .unwrap_or_else(|e| panic!("sync on {}: {e:?} ({e})", self.name))
    }

    fn library(&self, band: BandId) -> cs_domain::library::BandLibrary {
        self.lib
            .sync_target(band)
            .snapshot()
            .expect("snapshot")
            .library
            .expect("band")
    }
}

/// Paths of one test band setup: the remote and the leader's imported data dir.
struct Setup {
    _tmp: tempfile::TempDir,
    root: PathBuf,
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
    drop(lib);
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

fn song_input(title: String) -> SongInput {
    SongInput {
        title,
        ..SongInput::default()
    }
}

#[test]
fn two_desktops_converge_and_incoming_deletions_go_to_the_trash() {
    let s = setup();
    let a = device(&s, "a");
    let r = a.sync(s.band);
    assert!(matches!(r.outcome, SyncOutcome::Pushed(_)), "{r:?}");
    let b = device(&s, "b");
    let r = b.sync(s.band);
    assert!(r.published, "{r:?}");
    assert_eq!(b.library(s.band), a.library(s.band), "B joined");

    // A edits a song, B deletes another one.
    let songs = a.lib.list_songs(s.band, None).expect("songs");
    let (keep, gone): (SongId, SongId) = (
        songs[0].id.parse().expect("id"),
        songs[1].id.parse().expect("id"),
    );
    let detail = a.lib.song_detail(s.band, keep).expect("detail");
    a.lib
        .update_song(
            s.band,
            keep,
            &detail.revision,
            &song_input("Edited on A".into()),
        )
        .expect("update");
    let detail = b.lib.song_detail(s.band, gone).expect("detail");
    b.lib
        .delete_song(s.band, gone, &detail.revision)
        .expect("delete");
    assert!(!a.lib.pending_changes(s.band).expect("pending").is_empty());

    a.sync(s.band);
    b.sync(s.band);
    a.sync(s.band);
    assert_eq!(a.library(s.band), b.library(s.band), "converged");
    assert!(a.lib.pending_changes(s.band).expect("pending").is_empty());
    assert!(b.lib.pending_changes(s.band).expect("pending").is_empty());
    let lib = a.library(s.band);
    assert!(lib.songs.iter().any(|x| x.title == "Edited on A"));
    assert!(lib.songs.iter().all(|x| x.id != gone));

    // A finds B's deletion in its trash and restores it; the restore synchronizes.
    let trash = a.lib.deleted_items(s.band).expect("trash");
    let entry = trash
        .iter()
        .find(|e| {
            e.action == EditAction::DeleteSong && e.song_id.as_deref() == Some(&gone.to_string())
        })
        .expect("removed song in the trash");
    a.lib.undo(s.band, entry.id).expect("restore");
    a.sync(s.band);
    b.sync(s.band);
    assert!(b.library(s.band).songs.iter().any(|x| x.id == gone));
    assert_eq!(a.library(s.band), b.library(s.band));
}

/// Child: creates a song and syncs, in a loop, until killed; `ack created <id>` after each
/// committed create.
#[test]
fn sync_crash_child() {
    let (Ok(dir), Ok(band)) = (std::env::var(CHILD_ENV), std::env::var(BAND_ENV)) else {
        return; // not started as a child
    };
    let band: BandId = band.parse().expect("band");
    let data = Path::new(&dir);
    let lib = Library::open(data).expect("open");
    let repo =
        LibraryRepo::open(&data.join("band-library"), RemotePolicy::WITH_LOCAL).expect("open repo");
    let id = identity("child");
    let t = Git2Transport::new();
    let mut out = std::io::stdout();
    for i in 0..=u32::MAX {
        let created = lib
            .create_song(band, &song_input(format!("{TITLE_PREFIX}{i}")), "Standard")
            .expect("create");
        writeln!(out, "ack created {}", created.value.id).expect("ack");
        out.flush().expect("flush");
        lib.sync_band(band, &repo, Some(&t), SyncOptions::new(&id, now()))
            .expect("sync");
    }
}

fn run_child_and_kill(dir: &Path, band: BandId, delay: Duration) -> Vec<String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "sync_crash_child",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, dir)
        .env(BAND_ENV, band.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn child");
    let stdout = child.stdout.take().expect("stdout");
    let reader = std::thread::spawn(move || {
        BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
            .filter_map(|l| l.strip_prefix("ack created ").map(str::to_owned))
            .collect::<Vec<_>>()
    });
    std::thread::sleep(delay);
    child.kill().expect("kill child");
    child.wait().expect("wait");
    reader.join().expect("reader")
}

/// The local transport makes the child its own Git server: a kill during a push can leave
/// `refs/heads/main.lock` in the bare remote, which libgit2 then refuses to update. A real host
/// runs its receive side in its own process and cleans up after a dropped connection, so the
/// test does that for the host. (Stale locks in the device's own clone are the app's job:
/// `cs_sync::SyncLock` removes them; this never touches the device's clone.)
fn host_cleans_up_after_a_dropped_push(remote: &Path) {
    let mut dirs = vec![remote.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).expect("remote dir").flatten() {
            let p = e.path();
            let kind = e.file_type().expect("type");
            if kind.is_dir() && (dir != remote || e.file_name() == "refs") {
                dirs.push(p);
            } else if kind.is_file() && p.extension().is_some_and(|x| x == "lock") {
                std::fs::remove_file(&p).expect("remove host lock");
            }
        }
    }
}

#[test]
fn killed_syncs_recover_and_converge_without_losing_edits() {
    let s = setup();
    let a = device(&s, "a");
    a.sync(s.band);
    let b = device(&s, "b");
    b.sync(s.band);
    let a_dir = s.root.join("a");
    drop(a);
    let mut acked: BTreeSet<String> = BTreeSet::new();
    for (round, ms) in [300u64, 700, 1100, 1600, 2200, 3000]
        .into_iter()
        .enumerate()
    {
        let acks = run_child_and_kill(&a_dir, s.band, Duration::from_millis(ms));
        host_cleans_up_after_a_dropped_push(&s.root.join("remote.git"));
        eprintln!(
            "round {round}: {} songs created before the kill",
            acks.len()
        );
        acked.extend(acks);
        // B edits meanwhile, so recovery has something to merge.
        let detail_ids = b.lib.list_songs(s.band, None).expect("songs");
        let first: SongId = detail_ids[0].id.parse().expect("id");
        let d = b.lib.song_detail(s.band, first).expect("detail");
        b.lib
            .update_song(
                s.band,
                first,
                &d.revision,
                &song_input(format!("B round {round}")),
            )
            .expect("update");
        b.sync(s.band);
        // A restarts: the library opens and the next sync completes what was interrupted.
        let a = device(&s, "a");
        a.sync(s.band);
        b.sync(s.band);
        a.sync(s.band);
        let lib = a.library(s.band);
        assert_eq!(lib, b.library(s.band), "round {round}: converged");
        let ids: BTreeSet<String> = lib.songs.iter().map(|x| x.id.to_string()).collect();
        for id in &acked {
            assert!(
                ids.contains(id),
                "round {round}: acknowledged song {id} lost"
            );
        }
        assert!(
            lib.songs
                .iter()
                .any(|x| x.title == format!("B round {round}"))
        );
        assert!(a.lib.pending_changes(s.band).expect("pending").is_empty());
    }
    assert!(!acked.is_empty(), "the child never got to create a song");
}
