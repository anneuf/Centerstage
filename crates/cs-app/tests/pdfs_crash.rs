//! Crash safety of adding PDFs (M3.5a): a child process adds synthetic PDFs in a tight loop and
//! is killed at varying moments (TerminateProcess / SIGKILL). Afterwards the library must open,
//! every asset record must name an intact file (never a missing or partial one), every
//! acknowledged PDF must be there with its outbox row and undo entry, and leftover temp files
//! must be cleaned up by the next add. Process crashes only; durability against power loss
//! rests on the ADR-0010 settings and the asset store's fsync + rename.
//!
//! The child is this test binary itself, started with [`CHILD_ENV`] set
//! (`crash_child_adds_pdfs_until_killed` does nothing without it).

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use cs_app::assets;
use cs_app::edit::EditAction;
use cs_app::library::Library;
use cs_domain::asset::AssetHash;
use cs_domain::id::BandId;
use cs_fixture_gen::pdf::synthetic_pdf;
use cs_fixture_gen::{Spec, generate};

const CHILD_ENV: &str = "CS_APP_PDF_CRASH_DIR";
const BAND_ENV: &str = "CS_APP_PDF_CRASH_BAND";
const ROUND_ENV: &str = "CS_APP_PDF_CRASH_ROUND";

/// PDF number `n` of round `round`: distinct bytes, 1–240 pages (up to ~80 KB).
fn pdf(round: u64, n: u64) -> Vec<u8> {
    let pages = u32::try_from(1 + (n * 37) % 240).expect("pages");
    synthetic_pdf(&format!("Crash {round} {n}"), pages)
}

/// Child: adds PDF 1, 2, … until it is killed, printing `ack <n> <hash>` after every add that
/// returned (= committed).
#[test]
fn crash_child_adds_pdfs_until_killed() {
    let (Ok(dir), Ok(band), Ok(round)) = (
        std::env::var(CHILD_ENV),
        std::env::var(BAND_ENV),
        std::env::var(ROUND_ENV),
    ) else {
        return; // not started as a child
    };
    let band: BandId = band.parse().expect("band");
    let round: u64 = round.parse().expect("round");
    let lib = Library::open(Path::new(&dir)).expect("open");
    let mut out = std::io::stdout();
    for n in 1..=u64::MAX {
        let added = lib
            .add_pdf_bytes(band, &pdf(round, n), &format!("crash-{n}.pdf"))
            .expect("add");
        writeln!(out, "ack {n} {}", added.value.asset.hash).expect("ack");
        out.flush().expect("flush");
    }
}

fn run_child_and_kill(dir: &Path, band: BandId, round: u64, delay: Duration) -> Vec<String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "crash_child_adds_pdfs_until_killed",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, dir)
        .env(BAND_ENV, band.to_string())
        .env(ROUND_ENV, round.to_string())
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
            .filter_map(|l| l.strip_prefix("ack ").map(str::to_owned))
            .filter_map(|l| l.split_whitespace().nth(1).map(str::to_owned))
            .collect::<Vec<_>>()
    });
    std::thread::sleep(delay);
    child.kill().expect("kill child");
    child.wait().expect("wait");
    reader.join().expect("reader")
}

fn temps(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| {
        d.flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".cs-tmp"))
            .count()
    })
}

#[test]
fn killed_pdf_adds_never_leave_a_record_without_its_file() {
    let tmp = tempfile::tempdir().expect("tmp");
    let fixture = generate(&Spec::default()).expect("fixture");
    let gen_band = &fixture.bands[0];
    let repo = tmp.path().join("repo");
    gen_band.write_repo(&repo).expect("repo");
    let data = tmp.path().join("data");
    let band = gen_band.data.library.band.id;
    let imported: BTreeSet<String> = {
        let lib = Library::open(&data).expect("open");
        lib.import_repository(&repo).expect("import");
        let hashes = lib
            .asset_list(band)
            .expect("assets")
            .into_iter()
            .map(|u| u.asset.hash)
            .collect();
        lib.close().expect("close");
        hashes
    };
    let dir = assets::band_dir(&data, band);

    let mut total_acks = 0;
    for (round, delay_ms) in [150_u64, 300, 450, 700, 1000, 1400].into_iter().enumerate() {
        let round = round as u64;
        let acks = run_child_and_kill(&data, band, round, Duration::from_millis(delay_ms));
        total_acks += acks.len();
        eprintln!(
            "round {round}: {} acknowledged adds, {} temp file(s) left by the kill",
            acks.len(),
            temps(&dir)
        );
        let lib = Library::open(&data).expect("library opens after the kill");
        let uses = lib.asset_list(band).expect("assets");
        // Every record names an intact file.
        for u in &uses {
            let hash: AssetHash = u.asset.hash.parse().expect("hash");
            assert!(
                assets::is_intact(&dir, &hash, u.asset.size_bytes).expect("check"),
                "round {round}: record {} without an intact file",
                u.asset.hash
            );
        }
        let recorded: BTreeSet<&str> = uses.iter().map(|u| u.asset.hash.as_str()).collect();
        // No acknowledged add is lost.
        for hash in &acks {
            assert!(
                recorded.contains(hash.as_str()),
                "round {round}: acknowledged PDF {hash} lost"
            );
        }
        // Every added record came with its outbox row and undo entry.
        let pending: BTreeSet<String> = lib
            .pending_changes(band)
            .expect("pending")
            .into_iter()
            .filter(|p| p.record_type == "asset" && p.change == "upsert")
            .map(|p| p.record_id)
            .collect();
        let undone: BTreeSet<String> = lib
            .undo_history(band, usize::MAX)
            .expect("history")
            .into_iter()
            .filter(|u| u.action == EditAction::AddPdf)
            .filter_map(|u| u.asset_hash)
            .collect();
        for hash in recorded.iter().filter(|h| !imported.contains(**h)) {
            assert!(pending.contains(*hash), "round {round}: no outbox row");
        }
        // Undo entries are pruned to the newest 100: the newest acknowledged add has one.
        if let Some(last) = acks.last() {
            assert!(undone.contains(last), "round {round}: no undo entry");
        }
        // A file without a record (killed between rename and commit) is only reported.
        let orphans = lib
            .unreferenced_assets(band)
            .expect("unreferenced")
            .orphan_files;
        for o in &orphans {
            assert!(!recorded.contains(o.as_str()));
        }
        // The next add removes the temp files of the killed write.
        lib.add_pdf_bytes(band, &pdf(round, 0), "after-crash.pdf")
            .expect("add after the crash");
        assert_eq!(temps(&dir), 0, "round {round}: temp files left");
        lib.close().expect("close");
    }
    assert!(
        total_acks > 0,
        "the child never got to add (killed too early?)"
    );
}
