//! Crash safety of set editing (M3.4a): a child process adds songs to a set, deletes them
//! (which removes their set entries in the same step) and restores them, and is killed at
//! varying moments (TerminateProcess / SIGKILL). Afterwards the library must open and every
//! song must have all or none of its set entries, matching its outbox rows and the trash.
//! Process crashes only; power loss rests on the ADR-0010 settings (as in `edit_crash.rs`).
//!
//! The child is this test binary itself, started with [`CHILD_ENV`] set
//! (`crash_child_edits_sets_until_killed` does nothing without it).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use cs_app::bands::NewBand;
use cs_app::edit::SongInput;
use cs_app::library::Library;
use cs_app::sets::SetEntryInput;
use cs_domain::band::Locale;
use cs_domain::id::{BandId, SetId, SongId};

const CHILD_ENV: &str = "CS_APP_SETS_CRASH_DIR";
const BAND_ENV: &str = "CS_APP_SETS_CRASH_BAND";
const SET_ENV: &str = "CS_APP_SETS_CRASH_SET";

/// Child: per song: create, add to the set twice, then delete (and on every other song
/// restore) – printing an `ack` line after every call that returned (= committed).
#[test]
fn crash_child_edits_sets_until_killed() {
    let (Ok(dir), Ok(band), Ok(set)) = (
        std::env::var(CHILD_ENV),
        std::env::var(BAND_ENV),
        std::env::var(SET_ENV),
    ) else {
        return; // not started as a child
    };
    let band: BandId = band.parse().expect("band");
    let set: SetId = set.parse().expect("set");
    let lib = Library::open(Path::new(&dir)).expect("open");
    let mut out = std::io::stdout();
    for i in 0..=u32::MAX {
        let created = lib
            .create_song(
                band,
                &SongInput {
                    title: format!("Crash song {i}"),
                    ..SongInput::default()
                },
                "Standard",
            )
            .expect("create");
        let id = created.value.id.clone();
        writeln!(out, "ack created {id}").expect("ack");
        let song: SongId = id.parse().expect("id");
        for step in ["added1", "added2"] {
            let current = lib.set_detail(band, set).expect("set");
            // Alternate front and end so positions matter on restore.
            let position = (step == "added1").then_some(0);
            lib.add_set_entry(
                band,
                set,
                &current.revision,
                song,
                &SetEntryInput::default(),
                position,
            )
            .expect("add");
            writeln!(out, "ack {step} {id}").expect("ack");
        }
        if i % 2 == 0 {
            let revision = lib.song_detail(band, song).expect("song").revision;
            // The delete may commit without its ack reaching the parent.
            writeln!(out, "ack deleting {id}").expect("ack");
            let entry = lib.delete_song(band, song, &revision).expect("delete");
            if i % 4 == 0 {
                writeln!(out, "ack restoring {id}").expect("ack");
                lib.undo(band, entry.id).expect("restore");
                writeln!(out, "ack restored {id}").expect("ack");
            } else {
                writeln!(out, "ack deleted {id}").expect("ack");
            }
        }
        out.flush().expect("flush");
    }
}

fn run_child_and_kill(dir: &Path, band: BandId, set: &str, delay: Duration) -> Vec<String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "crash_child_edits_sets_until_killed",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, dir)
        .env(BAND_ENV, band.to_string())
        .env(SET_ENV, set)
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
fn killed_set_edits_keep_songs_and_their_entries_together() {
    let tmp = tempfile::tempdir().expect("tmp");
    let data = tmp.path().join("data");
    let (band, set) = {
        let lib = Library::open(&data).expect("open");
        let band: BandId = lib
            .create_band(&NewBand {
                name: "Synthetic Crash Band".into(),
                locale: Locale::En,
                key_notation: cs_domain::key::KeyNotation::English,
            })
            .expect("band")
            .value
            .band_id
            .parse()
            .expect("band id");
        let set = lib.create_set(band, "Crash set").expect("set").value.id;
        lib.close().expect("close");
        (band, set)
    };

    let mut total_acks = 0;
    for (round, delay_ms) in [150u64, 300, 450, 700, 1000, 1400].into_iter().enumerate() {
        let acks = run_child_and_kill(&data, band, &set, Duration::from_millis(delay_ms));
        total_acks += acks.len();
        eprintln!(
            "round {round}: {} acknowledged steps before the kill",
            acks.len()
        );
        let lib = Library::open(&data).expect("library opens after the kill");
        let detail = lib
            .set_detail(band, set.parse().expect("set id"))
            .expect("set");
        let mut entries: BTreeMap<String, usize> = BTreeMap::new();
        for e in &detail.entries {
            *entries.entry(e.song_id.clone()).or_default() += 1;
        }
        let songs: Vec<String> = lib
            .list_songs(band, None)
            .expect("songs")
            .into_iter()
            .map(|s| s.id)
            .collect();
        let pending: BTreeMap<(String, String), String> = lib
            .pending_changes(band)
            .expect("pending")
            .into_iter()
            .map(|p| ((p.record_type.to_owned(), p.record_id), p.change.to_owned()))
            .collect();
        let trash = lib.deleted_items(band).expect("trash");

        for (id, what) in last_acks(&acks) {
            let present = songs.contains(&id);
            let count = entries.get(&id).copied().unwrap_or(0);
            match what.as_str() {
                "created" => assert!(present && count <= 1, "round {round}: {id} {count}"),
                "added1" => assert!(present && (1..=2).contains(&count), "round {round}"),
                "added2" | "restored" => {
                    assert!(present && count == 2, "round {round}: {what} {id} {count}");
                }
                "deleted" => assert!(!present && count == 0, "round {round}: {id}"),
                // The next step may or may not have committed: all or nothing.
                "deleting" | "restoring" => assert!(
                    (present && count == 2) || (!present && count == 0),
                    "round {round}: {what} {id}: present {present}, {count} entries"
                ),
                other => panic!("unknown ack {other}"),
            }
        }
        // Every entry names a present song (foreign key) and every deleted song is in the
        // trash with its outbox row.
        for song in entries.keys() {
            assert!(
                songs.contains(song),
                "round {round}: entry of a missing song"
            );
        }
        for t in &trash {
            let song = t.song_id.clone().expect("song trash");
            assert!(!songs.contains(&song));
            assert_eq!(
                pending.get(&("song".to_owned(), song)).map(String::as_str),
                Some("delete")
            );
        }
        if !trash.is_empty() {
            assert_eq!(
                pending
                    .get(&("set".to_owned(), set.clone()))
                    .map(String::as_str),
                Some("upsert")
            );
        }
        // A trash item written before the kill restores with both entries.
        if let Some(t) = trash.first() {
            lib.undo(band, t.id).expect("restore after the kill");
            let song = t.song_id.clone().expect("song");
            let restored = lib
                .set_detail(band, set.parse().expect("set id"))
                .expect("set")
                .entries
                .iter()
                .filter(|e| e.song_id == song)
                .count();
            assert_eq!(restored, 2, "round {round}");
        }
        lib.close().expect("close");
    }
    assert!(
        total_acks > 0,
        "the child never got to edit (killed too early?)"
    );
}
