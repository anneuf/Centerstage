//! Crash safety of the desktop teleprompter (M3.7c): a child process turns pages in a tight
//! loop, now and then switches to the other show (new snapshot + session in one transaction),
//! and is killed at varying moments (TerminateProcess / SIGKILL) – each time measured from
//! its **first acknowledged step**, so a slow start (a fresh build, a busy machine) never
//! kills it before it opened the show, and every kill hits the running stream of steps.
//! Afterwards the library must
//! open, the teleprompter must restore without recovery, no acknowledged step may be lost, at
//! most the one unacknowledged step may have been applied, and exactly the session's snapshot
//! is stored. Process crashes only; durability against power loss rests on the ADR-0010
//! settings (WAL + `synchronous=FULL`) like every other `cs-store` write.
//!
//! The child is this test binary itself, started with [`CHILD_ENV`] set
//! (`crash_child_turns_pages_until_killed` does nothing without it).

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use cs_app::library::{LIBRARY_FILE, Library};
use cs_app::teleprompter::{Action, TeleprompterState};
use cs_domain::id::{BandId, ShowId};
use cs_fixture_gen::{Profile, Spec, generate};
use cs_live::Outcome;

const CHILD_ENV: &str = "CS_APP_TELEPROMPTER_CRASH_DIR";
const BAND_ENV: &str = "CS_APP_TELEPROMPTER_CRASH_BAND";
/// Longest wait for the child's first acknowledged step (start-up incl. opening the show).
const FIRST_ACK_TIMEOUT: Duration = Duration::from_secs(120);
/// Kill delays after the first acknowledged step, one round each (0 = right after it).
const KILL_DELAYS_MS: [u64; 12] = [0, 1, 3, 7, 15, 30, 60, 120, 250, 500, 800, 1200];

fn shows(lib: &Library, band: BandId) -> Vec<ShowId> {
    lib.show_list(band)
        .expect("shows")
        .into_iter()
        .map(|s| s.id.parse().expect("show id"))
        .collect()
}

/// `<revision> <snapshot_id> <set>:<entry>:<page>`.
fn describe(s: &TeleprompterState) -> String {
    let p = s.position.expect("position");
    format!(
        "{} {} {}:{}:{}",
        s.revision,
        s.snapshot_id.as_deref().expect("snapshot"),
        p.set_index,
        p.entry_index,
        p.page
    )
}

/// Child: pages forward to the end, back to the start, and so on; every 25 steps it opens the
/// other show. Prints an `ack` line after every call that returned (= committed).
#[test]
fn crash_child_turns_pages_until_killed() {
    let (Ok(dir), Ok(band)) = (std::env::var(CHILD_ENV), std::env::var(BAND_ENV)) else {
        return; // not started as a child
    };
    let band: BandId = band.parse().expect("band");
    let lib = Library::open(Path::new(&dir)).expect("open");
    let shows = shows(&lib, band);
    let mut state = lib.teleprompter_state(band).expect("state");
    assert!(state.recovery.is_none(), "{:?}", state.recovery);
    if state.snapshot_id.is_none() {
        state = lib.teleprompter_open(band, shows[0]).expect("open").state;
    }
    let mut out = std::io::stdout();
    let mut forward = true;
    let mut steps = 0_u64;
    loop {
        steps += 1;
        if steps.is_multiple_of(25) {
            let current: ShowId = state.show.as_ref().expect("show").id.parse().expect("id");
            let other = *shows.iter().find(|s| **s != current).expect("other show");
            state = lib.teleprompter_open(band, other).expect("open").state;
        } else {
            let action = if forward {
                Action::NextPage
            } else {
                Action::PrevPage
            };
            let step = lib.teleprompter_apply(band, action, None).expect("apply");
            if !matches!(step.outcome, Outcome::Accepted { .. }) {
                forward = !forward;
            }
            state = step.state;
        }
        writeln!(out, "ack {}", describe(&state)).expect("ack");
        out.flush().expect("flush");
    }
}

/// Starts the child, waits for its first acknowledged step, kills it `delay` later and returns
/// every acknowledged step (state lines).
fn run_child_and_kill(dir: &Path, band: BandId, delay: Duration) -> Vec<String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "crash_child_turns_pages_until_killed",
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
    let (first_tx, first_rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut acks = Vec::new();
        for l in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(ack) = l.strip_prefix("ack ") {
                if acks.is_empty() {
                    let _ = first_tx.send(());
                }
                acks.push(ack.to_owned());
            }
        }
        acks
    });
    // The kill timer starts at the first acknowledged step, not at the spawn.
    let started = first_rx.recv_timeout(FIRST_ACK_TIMEOUT);
    if started.is_ok() {
        std::thread::sleep(delay);
    }
    child.kill().expect("kill child");
    child.wait().expect("wait");
    let acks = reader.join().expect("reader");
    assert!(
        started.is_ok(),
        "the child acknowledged no step within {FIRST_ACK_TIMEOUT:?} (it exited or hung)"
    );
    acks
}

fn stored_snapshot_ids(data: &Path, band: BandId) -> Vec<String> {
    let c = rusqlite::Connection::open(data.join(LIBRARY_FILE)).expect("raw");
    let mut stmt = c
        .prepare("SELECT snapshot_id FROM local_snapshots WHERE band_id = ?1 ORDER BY 1")
        .expect("prepare");
    stmt.query_map([band.to_string()], |r| r.get(0))
        .expect("query")
        .collect::<Result<Vec<String>, _>>()
        .expect("rows")
}

#[test]
fn killed_page_turns_never_lose_or_invent_a_position() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec {
        seed: 3,
        profile: Profile::Medium,
    })
    .expect("fixture");
    let gen_band = &fixture.bands[0];
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let data = tmp.path().join("data");
    let band = gen_band.data.library.band.id;
    {
        let lib = Library::open(&data).expect("open");
        lib.import_repository(&repo).expect("import");
        assert!(shows(&lib, band).len() >= 2, "two shows");
        lib.close().expect("close");
    }

    for (round, delay_ms) in KILL_DELAYS_MS.into_iter().enumerate() {
        let acks = run_child_and_kill(&data, band, Duration::from_millis(delay_ms));
        eprintln!(
            "round {round}: killed {delay_ms} ms after the first ack, {} acknowledged steps",
            acks.len()
        );
        let lib = Library::open(&data).expect("library opens after the kill");
        let state = lib.teleprompter_state(band).expect("state");
        assert!(
            state.recovery.is_none(),
            "round {round}: {:?}",
            state.recovery
        );
        assert!(!state.position_adjusted, "round {round}");
        assert!(state.view.is_some(), "round {round}: a valid position");
        let restored = describe(&state);
        // Exactly the session's snapshot is stored (replaced in the same transaction).
        assert_eq!(
            stored_snapshot_ids(&data, band),
            vec![state.snapshot_id.clone().expect("snapshot")],
            "round {round}"
        );
        let revision = state.revision;
        let last = acks.last().expect("at least the first ack");
        let acked: u64 = last
            .split_whitespace()
            .next()
            .expect("revision")
            .parse()
            .expect("number");
        // Nothing acknowledged is lost; at most the one unacknowledged call was applied
        // (a page turn is +1, opening a show +2).
        assert!(
            revision >= acked && revision <= acked + 2,
            "round {round}: restored {restored}, last ack {last}"
        );
        if revision == acked {
            assert_eq!(&restored, last, "round {round}");
        }
        lib.close().expect("close");
    }
}
