//! Crash safety of page drafts (M3.3a): a child process autosaves a page draft in a tight loop,
//! now and then tries to finish it (some drafts fit, some do not) and is killed at varying
//! moments (TerminateProcess / SIGKILL). Afterwards the library must open, no acknowledged
//! draft may be lost, and no `finish_page` may be half done (library version changed but the
//! draft kept, or the draft removed but the library version unchanged; the library version
//! always with its undo entry and outbox row). Process crashes only; durability against power
//! loss rests on the ADR-0010 settings (WAL + `synchronous=FULL`).
//!
//! The child is this test binary itself, started with [`CHILD_ENV`] set
//! (`crash_child_autosaves_until_killed` does nothing without it).

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use cs_app::edit::{EditAction, SongInput};
use cs_app::library::{Library, LibraryError};
use cs_app::pages::fit_report;
use cs_domain::document::{Block, Line, PageDocument, Span};
use cs_domain::id::{BandId, PageId};
use cs_domain::page::Page;
use cs_fixture_gen::{Spec, generate};

const CHILD_ENV: &str = "CS_APP_PAGE_CRASH_DIR";
const BAND_ENV: &str = "CS_APP_PAGE_CRASH_BAND";
const PAGE_ENV: &str = "CS_APP_PAGE_CRASH_PAGE";
const PREFIX: &str = "Draft ";

fn line(text: &str) -> Line {
    Line {
        spans: vec![Span {
            text: text.into(),
            voice: None,
            bold: false,
        }],
        chords: Vec::new(),
    }
}

/// Draft number `n`; `overflowing` adds 30 lines (too tall for the frame).
fn doc(n: u64, overflowing: bool) -> PageDocument {
    let mut lines = vec![line(&format!("{PREFIX}{n}"))];
    if overflowing {
        lines.extend((0..30).map(|i| line(&format!("filler {i}"))));
    }
    PageDocument::new(vec![Block::Lyrics { lines }])
}

/// The draft number of a page (0 for the empty page).
fn number(page: &Page) -> u64 {
    page.document
        .lines()
        .next()
        .and_then(|l| l.text().strip_prefix(PREFIX).map(str::to_owned))
        .map_or(0, |n| n.parse().expect("draft number"))
}

/// Child: autosaves draft n, n+1, … and tries to finish every 8th one until it is killed,
/// printing an `ack` line after every call that returned (= committed).
#[test]
fn crash_child_autosaves_until_killed() {
    let (Ok(dir), Ok(band), Ok(page)) = (
        std::env::var(CHILD_ENV),
        std::env::var(BAND_ENV),
        std::env::var(PAGE_ENV),
    ) else {
        return; // not started as a child
    };
    let band: BandId = band.parse().expect("band");
    let page: PageId = page.parse().expect("page");
    let lib = Library::open(Path::new(&dir)).expect("open");
    let detail = lib.page_detail(band, page).expect("detail");
    let mut revision = detail.revision.clone();
    let mut n = detail
        .draft
        .as_ref()
        .map(|d| number(&d.page))
        .max(detail.library.as_ref().map(number))
        .unwrap_or(0);
    let mut out = std::io::stdout();
    loop {
        n += 1;
        // Every 8th draft is tried at the gate; every 3rd of those does not fit.
        let finishing = n.is_multiple_of(8);
        let overflowing = finishing && n.is_multiple_of(3);
        lib.save_draft(band, page, revision.as_deref(), &doc(n, overflowing))
            .expect("autosave");
        writeln!(out, "ack saved {n}").expect("ack");
        if finishing {
            // The finish may commit without its ack reaching the parent.
            writeln!(out, "ack finishing {n}").expect("ack");
            match lib.finish_page(band, page, revision.as_deref()) {
                Ok(done) => {
                    revision = done.value.revision;
                    writeln!(out, "ack finished {n}").expect("ack");
                }
                Err(LibraryError::DoesNotFit { .. }) => {
                    assert!(overflowing, "draft {n} should fit");
                    writeln!(out, "ack kept {n}").expect("ack");
                }
                Err(e) => panic!("finish {n}: {e}"),
            }
        }
        out.flush().expect("flush");
    }
}

fn run_child_and_kill(dir: &Path, band: BandId, page: PageId, delay: Duration) -> Vec<String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "crash_child_autosaves_until_killed",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, dir)
        .env(BAND_ENV, band.to_string())
        .env(PAGE_ENV, page.to_string())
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

/// The highest acknowledged number per ack kind.
fn last(acks: &[String], kind: &str) -> u64 {
    acks.iter()
        .filter_map(|l| {
            let mut parts = l.split_whitespace().skip(1);
            (parts.next() == Some(kind))
                .then(|| parts.next().expect("number").parse::<u64>().expect("n"))
        })
        .max()
        .unwrap_or(0)
}

#[test]
fn killed_autosaves_never_lose_a_draft_or_half_finish_a_page() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec::default()).expect("fixture");
    let gen_band = &fixture.bands[0];
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let data = tmp.path().join("data");
    let band = gen_band.data.library.band.id;
    let page = {
        let lib = Library::open(&data).expect("open");
        lib.import_repository(&repo).expect("import");
        let song = lib
            .create_song(
                band,
                &SongInput {
                    title: "Crash pages".into(),
                    ..SongInput::default()
                },
                "Standard",
            )
            .expect("song");
        let arr = song.value.arrangements[0].id.parse().expect("arr");
        let page: PageId = lib
            .create_page(band, arr, None)
            .expect("page")
            .value
            .page_id
            .parse()
            .expect("page id");
        lib.close().expect("close");
        page
    };

    let mut total_acks = 0;
    let mut finished_any = false;
    for (round, delay_ms) in [150u64, 300, 450, 700, 1000, 1400].into_iter().enumerate() {
        let acks = run_child_and_kill(&data, band, page, Duration::from_millis(delay_ms));
        total_acks += acks.len();
        eprintln!(
            "round {round}: {} acknowledged steps before the kill",
            acks.len()
        );
        let lib = Library::open(&data).expect("library opens after the kill");
        let detail = lib.page_detail(band, page).expect("detail");
        let library = detail.library.as_ref().expect("page stays in the library");
        let lib_n = number(library);
        let draft_n = detail.draft.as_ref().map(|d| number(&d.page));

        // No acknowledged draft is lost: the newest content is at least the last ack.
        let newest = draft_n.unwrap_or(0).max(lib_n);
        assert!(
            newest >= last(&acks, "saved"),
            "round {round}: acknowledged draft {} lost (library {lib_n}, draft {draft_n:?})",
            last(&acks, "saved")
        );
        assert!(
            lib_n >= last(&acks, "finished"),
            "round {round}: acknowledged finish lost"
        );
        // Never half finished: a draft is always newer than the library version and based on
        // it (nothing else changes the page here).
        if let (Some(d), Some(draft)) = (draft_n, &detail.draft) {
            assert!(d > lib_n, "round {round}: draft {d} vs library {lib_n}");
            assert!(!draft.stale, "round {round}: draft based on an old version");
        }
        // The library version passed the gate and came with its journal rows.
        assert!(fit_report(library).fits, "round {round}");
        if lib_n > 0 {
            finished_any = true;
            let history = lib.undo_history(band, usize::MAX).expect("history");
            let newest_update = history
                .iter()
                .find(|u| u.page_id == Some(page.to_string()))
                .expect("undo entry for the page");
            assert_eq!(
                newest_update.action,
                EditAction::UpdatePage,
                "round {round}"
            );
            assert!(
                lib.pending_changes(band)
                    .expect("pending")
                    .iter()
                    .any(|p| p.record_type == "page"
                        && p.record_id == page.to_string()
                        && p.change == "upsert"),
                "round {round}: finished page without outbox row"
            );
        }
        // Drafts never reach the band data.
        assert!(
            lib.pending_changes(band)
                .expect("pending")
                .iter()
                .all(|p| p.record_type != "page_draft"),
            "round {round}"
        );
        lib.close().expect("close");
    }
    assert!(
        total_acks > 0,
        "the child never got to save (killed too early?)"
    );
    assert!(
        finished_any,
        "no draft was ever finished (killed too early?)"
    );
}
