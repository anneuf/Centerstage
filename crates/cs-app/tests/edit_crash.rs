//! Crash safety of library editing: a child process edits in a loop and is killed at varying
//! moments (TerminateProcess / SIGKILL); afterwards the library must open and every song must
//! agree with its outbox row and its newest undo entry (edit, outbox and undo entry are one
//! transaction). This covers process crashes; durability against power loss rests on the
//! ADR-0010 settings (WAL + `synchronous=FULL`) and is not re-tested here.
//!
//! The child is this test binary itself, started with [`CHILD_ENV`] set
//! (`crash_child_edits_until_killed` does nothing without it).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use cs_app::edit::{EditAction, MAX_UNDO_STEPS, SongInput};
use cs_app::library::Library;
use cs_domain::id::{BandId, SongId};
use cs_fixture_gen::{Spec, generate};

const CHILD_ENV: &str = "CS_APP_EDIT_CRASH_DIR";
const BAND_ENV: &str = "CS_APP_EDIT_CRASH_BAND";
const TITLE_PREFIX: &str = "Crash test ";

fn input(title: String) -> SongInput {
    SongInput {
        title,
        ..SongInput::default()
    }
}

/// Child: creates, edits, deletes and restores songs until it is killed, printing an `ack`
/// line after every call that returned (= committed).
#[test]
fn crash_child_edits_until_killed() {
    let (Ok(dir), Ok(band)) = (std::env::var(CHILD_ENV), std::env::var(BAND_ENV)) else {
        return; // not started as a child
    };
    let band: BandId = band.parse().expect("band");
    let lib = Library::open(Path::new(&dir)).expect("open");
    let mut out = std::io::stdout();
    for i in 0..=u32::MAX {
        let created = lib
            .create_song(band, &input(format!("{TITLE_PREFIX}{i}")), "Standard")
            .expect("create");
        let id = created.value.id.clone();
        writeln!(out, "ack created {id}").expect("ack");
        let song: SongId = id.parse().expect("id");
        let edited = lib
            .update_song(
                band,
                song,
                &created.value.revision,
                &input(format!("{TITLE_PREFIX}{i} edited")),
            )
            .expect("update");
        if i % 3 != 0 {
            writeln!(out, "ack updated {id}").expect("ack");
        } else {
            // The delete may commit without its ack reaching the parent.
            writeln!(out, "ack updated-then-deleting {id}").expect("ack");
            let entry = lib
                .delete_song(band, song, &edited.value.revision)
                .expect("delete");
            if i % 2 == 0 {
                // The restore may commit without its ack reaching the parent.
                writeln!(out, "ack deleted-then-restoring {id}").expect("ack");
                lib.undo(band, entry.id).expect("restore");
                writeln!(out, "ack restored {id}").expect("ack");
            } else {
                writeln!(out, "ack deleted {id}").expect("ack");
            }
        }
        out.flush().expect("flush");
    }
}

fn run_child_and_kill(dir: &Path, band: BandId, delay: Duration) -> Vec<String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "crash_child_edits_until_killed",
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
            .filter(|l| l.starts_with("ack "))
            .collect::<Vec<_>>()
    });
    std::thread::sleep(delay);
    child.kill().expect("kill child");
    child.wait().expect("wait");
    reader.join().expect("reader")
}

/// Last acknowledged state per song ID.
fn last_acks(acks: &[String]) -> BTreeMap<String, String> {
    let mut last = BTreeMap::new();
    for line in acks {
        let mut parts = line.split_whitespace().skip(1);
        let (Some(what), Some(id)) = (parts.next(), parts.next()) else {
            panic!("bad ack {line:?}");
        };
        last.insert(id.to_owned(), what.to_owned());
    }
    last
}

#[test]
fn killed_edits_leave_records_outbox_and_undo_consistent() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec::default()).expect("fixture");
    let gen_band = &fixture.bands[0];
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let data = tmp.path().join("data");
    let band = gen_band.data.library.band.id;
    Library::open(&data)
        .expect("open")
        .import_repository(&repo)
        .map(drop)
        .expect("import");

    let mut total_acks = 0;
    for (round, delay_ms) in [150u64, 300, 450, 700, 1000, 1400].into_iter().enumerate() {
        let acks = run_child_and_kill(&data, band, Duration::from_millis(delay_ms));
        total_acks += acks.len();
        eprintln!(
            "round {round}: {} acknowledged steps before the kill",
            acks.len()
        );
        let lib = Library::open(&data).expect("library opens after the kill");

        let songs: BTreeMap<String, String> = lib
            .list_songs(band, None)
            .expect("songs")
            .into_iter()
            .filter(|s| s.title.starts_with(TITLE_PREFIX))
            .map(|s| (s.id, s.title))
            .collect();
        let pending: BTreeMap<(String, String), String> = lib
            .pending_changes(band)
            .expect("pending")
            .into_iter()
            .map(|p| ((p.record_type.to_owned(), p.record_id), p.change.to_owned()))
            .collect();
        let history = lib.undo_history(band, usize::MAX).expect("history");
        let trash = lib.deleted_items(band).expect("trash");
        let steps = history.iter().filter(|u| !u.action.is_deletion()).count();

        // Every acknowledged step is durable.
        for (id, what) in last_acks(&acks) {
            match what.as_str() {
                "created" | "updated" | "restored" => {
                    assert!(songs.contains_key(&id), "round {round}: {what} {id} lost");
                }
                "deleted" => assert!(
                    !songs.contains_key(&id),
                    "round {round}: deleted {id} is back"
                ),
                // The next step may or may not have committed: either state is consistent
                // (checked below).
                "updated-then-deleting" | "deleted-then-restoring" => {}
                other => panic!("unknown ack {other}"),
            }
        }
        // Every song agrees with its outbox row and its newest undo entry.
        for (id, title) in &songs {
            assert_eq!(
                pending
                    .get(&("song".to_owned(), id.clone()))
                    .map(String::as_str),
                Some("upsert"),
                "round {round}: song {id} without outbox row"
            );
            let Some(newest) = history
                .iter()
                .find(|u| u.song_id.as_ref() == Some(id) && u.action != EditAction::DeleteSong)
            else {
                // Only pruning (newest MAX_UNDO_STEPS kept) removes a song's entries.
                assert_eq!(
                    steps, MAX_UNDO_STEPS,
                    "round {round}: song {id} without undo entry"
                );
                continue;
            };
            match newest.action {
                EditAction::CreateSong => assert!(!title.ends_with(" edited"), "{title}"),
                EditAction::UpdateSong => assert!(title.ends_with(" edited"), "{title}"),
                other => panic!("unexpected {other:?}"),
            }
            assert!(
                trash.iter().all(|t| t.song_id.as_ref() != Some(id)),
                "restored {id} still in the trash"
            );
        }
        // Every deleted song is in the trash and marked for deletion in the outbox.
        for t in &trash {
            let song_id = t.song_id.clone().expect("trash items are songs here");
            assert!(!songs.contains_key(&song_id), "round {round}");
            assert_eq!(
                pending
                    .get(&("song".to_owned(), song_id.clone()))
                    .map(String::as_str),
                Some("delete"),
                "round {round}: deleted song {song_id} without outbox row"
            );
        }
        // A trash item written before the kill restores completely.
        if let Some(t) = trash.first() {
            lib.undo(band, t.id).expect("restore after the kill");
            let song: SongId = t.song_id.as_deref().expect("song").parse().expect("id");
            assert_eq!(
                lib.song_detail(band, song)
                    .expect("restored")
                    .arrangements
                    .len(),
                1
            );
        }
        lib.close().expect("close");
    }
    assert!(
        total_acks > 0,
        "the child never got to edit (killed too early?)"
    );
}
