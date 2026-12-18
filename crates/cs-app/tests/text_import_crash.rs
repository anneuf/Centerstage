//! Crash safety of the text import (M3.3d): a child process imports a three-page text (fit,
//! does not fit, fit) into one arrangement in a loop and is killed at varying moments
//! (TerminateProcess / SIGKILL). Afterwards the library must open, every acknowledged import
//! must be complete, and no import may be half done: either all three pages (two library
//! pages adjacent in the arrangement, one draft-only page) with the outbox rows, or none.
//! Process crashes only; durability against power loss rests on the ADR-0010 settings.
//!
//! The child is this test binary itself, started with [`CHILD_ENV`] set
//! (`crash_child_imports_until_killed` does nothing without it). Synthetic text only.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use cs_app::edit::{EditAction, SongInput};
use cs_app::library::Library;
use cs_app::text_import::{TextFormat, TextImportPages, propose};
use cs_domain::document::Block;
use cs_domain::id::{ArrangementId, BandId, PageId};

const CHILD_ENV: &str = "CS_APP_TEXT_CRASH_DIR";
const BAND_ENV: &str = "CS_APP_TEXT_CRASH_BAND";
const ARR_ENV: &str = "CS_APP_TEXT_CRASH_ARR";

/// Import `k`: three blocks; the middle one has a line far too wide for the stage. Imported
/// with a break before every block: three pages, the middle one does not fit.
fn text(k: u64) -> String {
    let block = |page: u32, n: u32| -> String {
        (0..n)
            .map(|i| format!("Import {k} page {page} line {i}\n"))
            .collect()
    };
    let wide = "W".repeat(200);
    [block(0, 3), format!("{}{wide}\n", block(1, 1)), block(2, 3)].join("\n")
}

/// `(import, page)` from a page's first line.
fn marker(lines_first: &str) -> (u64, u32) {
    let mut w = lines_first.split_whitespace();
    assert_eq!(w.next(), Some("Import"));
    let k = w.next().expect("k").parse().expect("k");
    assert_eq!(w.next(), Some("page"));
    (k, w.next().expect("page").parse().expect("page"))
}

#[test]
fn crash_child_imports_until_killed() {
    let (Ok(dir), Ok(band), Ok(arr)) = (
        std::env::var(CHILD_ENV),
        std::env::var(BAND_ENV),
        std::env::var(ARR_ENV),
    ) else {
        return; // not started as a child
    };
    let band: BandId = band.parse().expect("band");
    let arr: ArrangementId = arr.parse().expect("arr");
    let lib = Library::open(Path::new(&dir)).expect("open");
    // Continue after the highest import already present.
    let mut k = imports(&lib, band, arr).keys().max().copied().unwrap_or(0);
    let mut out = std::io::stdout();
    loop {
        k += 1;
        let p = propose(text(k).as_bytes(), None, TextFormat::Text).expect("proposal");
        assert_eq!(p.block_starts.len(), 3);
        let rev = lib.page_list(band, arr).expect("list").arrangement_revision;
        lib.import_text_pages(
            band,
            arr,
            &rev,
            &TextImportPages {
                lines: p.lines,
                breaks: p.block_starts[1..].to_vec(),
            },
            None,
        )
        .expect("import");
        writeln!(out, "ack imported {k}").expect("ack");
        out.flush().expect("flush");
    }
}

/// Per import: `(page number in text → (page id, in library))`.
fn imports(
    lib: &Library,
    band: BandId,
    arr: ArrangementId,
) -> BTreeMap<u64, Vec<(u32, PageId, bool)>> {
    let mut out: BTreeMap<u64, Vec<(u32, PageId, bool)>> = BTreeMap::new();
    let list = lib.page_list(band, arr).expect("list");
    let ids = list
        .pages
        .iter()
        .map(|p| (p.id.clone(), true))
        .chain(list.unlisted_drafts.iter().map(|d| (d.clone(), false)));
    for (id, in_library) in ids {
        let page: PageId = id.parse().expect("id");
        let d = lib.page_detail(band, page).expect("detail");
        let p = d.library.or(d.draft.map(|d| d.page)).expect("page");
        let Block::Lyrics { lines } = &p.document.blocks[0] else {
            panic!("flow page")
        };
        let (k, n) = marker(&lines[0].text());
        out.entry(k).or_default().push((n, page, in_library));
    }
    out
}

fn run_child_and_kill(
    dir: &Path,
    band: BandId,
    arr: ArrangementId,
    delay: Duration,
) -> Vec<String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "crash_child_imports_until_killed",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, dir)
        .env(BAND_ENV, band.to_string())
        .env(ARR_ENV, arr.to_string())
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

#[test]
fn killed_imports_are_all_or_nothing() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = cs_fixture_gen::generate(&cs_fixture_gen::Spec::default()).expect("fixture");
    let gen_band = &fixture.bands[0];
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let data = tmp.path().join("data");
    let band = gen_band.data.library.band.id;
    let arr: ArrangementId = {
        let lib = Library::open(&data).expect("open");
        lib.import_repository(&repo).expect("import");
        let song = lib
            .create_song(
                band,
                &SongInput {
                    title: "Crash text import".into(),
                    ..SongInput::default()
                },
                "Standard",
            )
            .expect("song");
        let arr = song.value.arrangements[0].id.parse().expect("arr");
        lib.close().expect("close");
        arr
    };

    let mut total_acks = 0;
    for (round, delay_ms) in [150u64, 300, 500, 800, 1200].into_iter().enumerate() {
        let acks = run_child_and_kill(&data, band, arr, Duration::from_millis(delay_ms));
        total_acks += acks.len();
        eprintln!(
            "round {round}: {} acknowledged imports before the kill",
            acks.len()
        );
        let last_ack = acks
            .iter()
            .filter_map(|l| l.strip_prefix("ack imported "))
            .map(|n| n.parse::<u64>().expect("n"))
            .max()
            .unwrap_or(0);
        let lib = Library::open(&data).expect("library opens after the kill");
        let found = imports(&lib, band, arr);
        let list = lib.page_list(band, arr).expect("list");
        let order: Vec<String> = list.pages.iter().map(|p| p.id.clone()).collect();
        let pending = lib.pending_changes(band).expect("pending");
        for (k, pages) in &found {
            let mut pages = pages.clone();
            pages.sort_by_key(|p| p.0);
            // All three pages, the middle one as a draft.
            assert_eq!(
                pages.iter().map(|p| (p.0, p.2)).collect::<Vec<_>>(),
                [(0, true), (1, false), (2, true)],
                "round {round}: import {k} half done"
            );
            // Library pages adjacent and in text order, with outbox rows.
            let a = order.iter().position(|id| *id == pages[0].1.to_string());
            let b = order.iter().position(|id| *id == pages[2].1.to_string());
            assert_eq!(a.map(|a| a + 1), b, "round {round}: import {k} order");
            for (_, id, in_library) in &pages {
                assert_eq!(
                    pending
                        .iter()
                        .any(|r| r.record_type == "page" && r.record_id == id.to_string()),
                    *in_library,
                    "round {round}: import {k} outbox"
                );
            }
        }
        // Every acknowledged import is there; imports are numbered without gaps.
        let max = found.keys().max().copied().unwrap_or(0);
        assert!(
            max >= last_ack,
            "round {round}: acknowledged import {last_ack} lost"
        );
        assert_eq!(
            found.keys().copied().collect::<Vec<_>>(),
            (1..=max).collect::<Vec<_>>(),
            "round {round}"
        );
        // The newest import is the newest undo step.
        if max > 0 {
            let newest = &lib.undo_history(band, 1).expect("history")[0];
            assert_eq!(newest.action, EditAction::ImportText);
            let first = found[&max].iter().find(|p| p.0 == 0).expect("page 0").1;
            assert_eq!(newest.page_id, Some(first.to_string()), "round {round}");
        }
        lib.close().expect("close");
    }
    assert!(
        total_acks > 0,
        "the child never imported (killed too early?)"
    );
}
