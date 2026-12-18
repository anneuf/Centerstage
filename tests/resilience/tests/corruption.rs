//! Corrupted files (M1.8): damaged store database (main file and WAL), damaged band repository
//! files, damaged backup bundles. Required: corruption is reported (or the data read is
//! exactly the original), nothing panics, and a backup restores the data.

mod common;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use common::{copy, files, report, run_to_end};
use cs_domain::library::BandLibrary;
use cs_fixture_gen::{Profile, Spec, generate, write_db};
use cs_repo_format::{export, import_dir, write_to_dir};
use cs_resilience::{band_for, member, member_number, variants};
use cs_store::{Store, StoreError};

/// A closed store database holding the two-band fixture, plus the reference libraries.
fn reference_db(dir: &Path) -> (PathBuf, Vec<BandLibrary>) {
    let fixture = generate(&Spec {
        seed: 3,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    let db = dir.join("reference.sqlite3");
    write_db(&db, &fixture).expect("write db");
    let libs = fixture.bands.into_iter().map(|b| b.data.library).collect();
    (db, libs)
}

/// Libraries in `store` without the numbered members of the kill child.
fn load_without_numbered(
    store: &Store,
    refs: &[BandLibrary],
) -> Result<Vec<BandLibrary>, StoreError> {
    refs.iter()
        .map(|r| {
            let band = r.band.id;
            let mut lib = store.read(|rd| rd.load_library(band))?;
            lib.members.retain(|m| member_number(&m.id).is_none());
            Ok(lib)
        })
        .collect()
}

#[derive(Debug, Default)]
struct FlipOutcomes {
    refused_at_open: usize,
    quick_check_failed: usize,
    read_error: usize,
    unchanged: usize,
    /// Opened, passed quick_check and returned data that differs from the original.
    silent_wrong_data: Vec<u64>,
    panics: Vec<u64>,
}

/// Flips one byte at a time at two offsets per page of a closed store database and classifies
/// what the store does with the damaged copy.
fn flip_store_bytes() -> FlipOutcomes {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (db, refs) = reference_db(tmp.path());
    let original = std::fs::read(&db).expect("read db");
    assert!(
        !tmp.path().join("reference.sqlite3-wal").exists()
            || std::fs::metadata(tmp.path().join("reference.sqlite3-wal"))
                .expect("wal meta")
                .len()
                == 0,
        "closed store must have an empty WAL"
    );
    let page_size = match u16::from_be_bytes([original[16], original[17]]) {
        1 => 65_536,
        n => usize::from(n),
    };
    let pages = original.len() / page_size;
    let mut out = FlipOutcomes::default();
    for p in 0..pages {
        for offset in [
            p * page_size + 3 + p % 50,
            p * page_size + page_size / 2 + p % 97,
        ] {
            let path = tmp.path().join(format!("flip-{offset}.sqlite3"));
            let mut bytes = original.clone();
            bytes[offset] ^= 0xA5;
            std::fs::write(&path, &bytes).expect("write damaged copy");
            let result = catch_unwind(AssertUnwindSafe(|| {
                let store = match Store::open(&path) {
                    Ok(s) => s,
                    Err(_) => return 0,
                };
                if store.quick_check().is_err() {
                    return 1;
                }
                match load_without_numbered(&store, &refs) {
                    Err(_) => 2,
                    Ok(libs) if libs == refs => 3,
                    Ok(_) => 4,
                }
            }));
            let off = offset as u64;
            match result {
                Ok(0) => out.refused_at_open += 1,
                Ok(1) => out.quick_check_failed += 1,
                Ok(2) => out.read_error += 1,
                Ok(3) => out.unchanged += 1,
                Ok(_) => out.silent_wrong_data.push(off),
                Err(_) => out.panics.push(off),
            }
        }
    }
    report(&format!("store byte flips ({pages} pages × 2): {out:?}"));
    out
}

#[test]
fn store_byte_flips_never_panic() {
    let out = flip_store_bytes();
    assert!(out.panics.is_empty(), "panics at offsets {:?}", out.panics);
    assert!(out.refused_at_open + out.quick_check_failed + out.read_error > 0);
}

/// See `RESULTS.md`, finding F3: a changed letter inside a stored text value passes every
/// check and is read back as different data.
#[test]
#[ignore = "finding F3 (accepted, ADR-0010 amendment): SQLite has no content checksums; run with --ignored to see it"]
fn store_changed_text_byte_is_detected() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (db, refs) = reference_db(tmp.path());
    let mut bytes = std::fs::read(&db).expect("read db");
    let title = refs[0].songs[0].title.as_bytes();
    let at = bytes
        .windows(title.len())
        .position(|w| w == title)
        .expect("title stored as text");
    let letter = at
        + title
            .iter()
            .position(u8::is_ascii_lowercase)
            .expect("title has a lowercase letter");
    bytes[letter] = if bytes[letter] == b'a' { b'b' } else { b'a' };
    std::fs::write(&db, &bytes).expect("write");
    let store = Store::open(&db).expect("opens: structure is intact");
    store.quick_check().expect("quick_check passes");
    let libs = load_without_numbered(&store, &refs);
    assert!(
        libs.is_err(),
        "damaged title was read back as a valid, different title"
    );
}

#[test]
fn store_truncated_or_overwritten_header_is_refused() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (db, _) = reference_db(tmp.path());
    let original = std::fs::read(&db).expect("read db");

    let half = tmp.path().join("half.sqlite3");
    std::fs::write(&half, &original[..original.len() / 2]).expect("write");
    assert!(
        Store::open(&half).is_err(),
        "truncated database must be refused"
    );

    let header = tmp.path().join("header.sqlite3");
    let mut bytes = original.clone();
    bytes[..16].fill(b'X');
    std::fs::write(&header, &bytes).expect("write");
    assert!(
        Store::open(&header).is_err(),
        "overwritten header must be refused"
    );

    let zeroed_page = tmp.path().join("zeroed.sqlite3");
    let mut bytes = original;
    let ps = usize::from(u16::from_be_bytes([bytes[16], bytes[17]]));
    bytes[ps..2 * ps].fill(0);
    std::fs::write(&zeroed_page, &bytes).expect("write");
    assert!(
        Store::open(&zeroed_page).is_err(),
        "zeroed schema page must be refused"
    );
}

/// See `RESULTS.md`, finding F4.
#[test]
fn store_zero_length_file_is_refused() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let db = tmp.path().join("library.sqlite3");
    std::fs::write(&db, b"").expect("create empty file");
    assert!(
        Store::open(&db).is_err(),
        "zero-length file opened as an empty store"
    );
}

const WAL_COMMITS: u64 = 60;
const WAL_FIRST: u64 = 7_000_000;

/// A store whose last `WAL_COMMITS` commits are only in the WAL (child exited without closing),
/// as (db, wal, band ids, reference libraries).
fn db_with_wal(
    dir: &Path,
) -> (
    PathBuf,
    PathBuf,
    [cs_domain::id::BandId; 2],
    Vec<BandLibrary>,
) {
    let (db, refs) = reference_db(dir);
    let bands = [refs[0].band.id, refs[1].band.id];
    let out = run_to_end(&[
        "store".to_owned(),
        db.display().to_string(),
        bands[0].to_string(),
        bands[1].to_string(),
        WAL_FIRST.to_string(),
        WAL_COMMITS.to_string(),
    ]);
    assert_eq!(out.acks.len() as u64, WAL_COMMITS + 1, "ready + acks");
    let wal = dir.join("reference.sqlite3-wal");
    assert!(
        std::fs::metadata(&wal).expect("wal exists").len() > 32,
        "commits must be in the WAL"
    );
    (db, wal, bands, refs)
}

/// Opens a (damaged) copy and returns how many of the WAL commits survived. Asserts that they
/// form a prefix, the database is consistent, the fixture data is intact and writes work.
fn surviving_wal_commits(
    db: &Path,
    bands: [cs_domain::id::BandId; 2],
    refs: &[BandLibrary],
) -> u64 {
    let store = Store::open(db).expect("open copy");
    store.quick_check().expect("quick_check");
    let mut present = Vec::new();
    for &band in &bands {
        for m in store.read(|r| r.list_members(band)).expect("members") {
            if let Some(n) = member_number(&m.id) {
                assert_eq!(band_for(bands, n), band);
                assert_eq!(m, member(band, n));
                present.push(n);
            }
        }
    }
    present.sort_unstable();
    assert!(
        present
            .iter()
            .copied()
            .eq(WAL_FIRST..WAL_FIRST + present.len() as u64),
        "surviving commits are not a prefix: {present:?}"
    );
    assert!(load_without_numbered(&store, refs).expect("load") == refs);
    let band = bands[0];
    let m = member(band, 1);
    store
        .write(move |w| w.upsert_member(band, &m))
        .expect("write after recovery");
    store.close().expect("close");
    present.len() as u64
}

fn damaged_copy(
    dir: &Path,
    name: &str,
    db: &Path,
    wal: &Path,
    damage: impl FnOnce(&mut Vec<u8>),
) -> PathBuf {
    let target = dir.join(format!("{name}.sqlite3"));
    copy(db, &target);
    let mut bytes = std::fs::read(wal).expect("read wal");
    damage(&mut bytes);
    std::fs::write(dir.join(format!("{name}.sqlite3-wal")), bytes).expect("write wal");
    target
}

#[test]
fn store_corrupted_wal_keeps_a_consistent_prefix() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (db, wal, bands, refs) = db_with_wal(tmp.path());
    let wal_bytes = std::fs::read(&wal).expect("read wal");
    let page_size = u32::from_be_bytes([wal_bytes[8], wal_bytes[9], wal_bytes[10], wal_bytes[11]]);
    let frame = 24 + page_size as usize;
    let frames = (wal_bytes.len() - 32) / frame;
    let mid = 32 + (frames / 2) * frame;

    let intact = damaged_copy(tmp.path(), "intact", &db, &wal, |_| {});
    assert_eq!(surviving_wal_commits(&intact, bands, &refs), WAL_COMMITS);

    let flipped = damaged_copy(tmp.path(), "flipped", &db, &wal, |b| {
        b[mid + 24 + 100] ^= 0xFF
    });
    let after_flip = surviving_wal_commits(&flipped, bands, &refs);
    assert!(after_flip < WAL_COMMITS);

    let truncated = damaged_copy(tmp.path(), "truncated", &db, &wal, |b| b.truncate(mid + 10));
    let after_truncate = surviving_wal_commits(&truncated, bands, &refs);
    assert!(after_truncate < WAL_COMMITS);

    let header = damaged_copy(tmp.path(), "header", &db, &wal, |b| b[16] ^= 0xFF);
    let after_header = surviving_wal_commits(&header, bands, &refs);
    assert_eq!(
        after_header, 0,
        "a WAL with a damaged header is ignored as a whole"
    );

    report(&format!(
        "WAL corruption ({frames} frames, {WAL_COMMITS} commits): intact {WAL_COMMITS}, \
         flipped frame {after_flip}, truncated {after_truncate}, damaged header {after_header} \
         surviving; all prefixes, quick_check ok"
    ));
}

#[test]
fn store_backup_restores_after_primary_is_corrupted() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (db, refs) = reference_db(tmp.path());
    let backup = tmp.path().join("backup.sqlite3");
    {
        let store = Store::open(&db).expect("open");
        store.backup_to(&backup).expect("backup");
        store.close().expect("close");
    }
    // Damage the primary: zero the schema page.
    let mut bytes = std::fs::read(&db).expect("read");
    bytes[4096..8192].fill(0);
    std::fs::write(&db, &bytes).expect("damage");
    assert!(Store::open(&db).is_err(), "damaged primary must be refused");

    // Recovery as the caller would do it: move the damaged file aside, copy the backup in.
    std::fs::rename(&db, tmp.path().join("reference.sqlite3.damaged")).expect("move aside");
    for sidecar in ["reference.sqlite3-wal", "reference.sqlite3-shm"] {
        let _ = std::fs::remove_file(tmp.path().join(sidecar));
    }
    copy(&backup, &db);
    let store = Store::open(&db).expect("open restored");
    store.quick_check().expect("quick_check restored");
    assert!(load_without_numbered(&store, &refs).expect("load") == refs);
    store.close().expect("close");
}

/// A fresh repository with data set A; returns (dir guard, root, file map of A).
fn repo_a() -> (
    tempfile::TempDir,
    PathBuf,
    BTreeMap<String, Vec<u8>>,
    cs_domain::id::BandId,
) {
    let v = variants().expect("variants");
    let files = export(&v.a).expect("export");
    let tmp = tempfile::tempdir().expect("temp dir");
    let root = tmp.path().to_path_buf();
    write_to_dir(&root, &files, &v.assets).expect("write");
    let map = files.to_file_map(&v.assets).expect("map");
    (tmp, root, map, v.a.library.band.id)
}

fn first_with_prefix<'a>(map: &'a BTreeMap<String, Vec<u8>>, prefix: &str) -> &'a str {
    map.keys()
        .find(|k| k.starts_with(prefix))
        .map(String::as_str)
        .expect("file with prefix")
}

/// Applies `damage` to file `rel` of a fresh repository A and returns the paths of the issues
/// that block writing.
fn blockers_after(rel_prefix: &str, damage: impl FnOnce(&Path)) -> (String, Vec<String>) {
    let (_tmp, root, map, band) = repo_a();
    let rel = first_with_prefix(&map, rel_prefix).to_owned();
    damage(&root.join(&rel));
    let outcome = import_dir(&root, Some(band)).expect("import is not fatal");
    let blockers = outcome.write_blockers().map(|i| i.path.clone()).collect();
    (rel, blockers)
}

fn truncate_half(p: &Path) {
    let b = std::fs::read(p).expect("read");
    std::fs::write(p, &b[..b.len() / 2]).expect("write");
}

#[test]
fn repo_damaged_files_block_writing() {
    let (rel, blockers) = blockers_after("songs/", truncate_half);
    assert!(blockers.contains(&rel), "truncated record: {blockers:?}");

    let (rel, blockers) = blockers_after("pages/", |p| {
        std::fs::write(p, [0xFF, 0xFE, 0x00, 0x7B]).expect("write");
    });
    assert!(blockers.contains(&rel), "garbage record: {blockers:?}");

    let (rel, blockers) = blockers_after("pages/", |p| std::fs::remove_file(p).expect("rm"));
    assert!(
        !blockers.is_empty(),
        "missing record {rel} must block writing"
    );

    let (rel, blockers) = blockers_after("assets/", |p| {
        let mut b = std::fs::read(p).expect("read");
        let mid = b.len() / 2;
        b[mid] ^= 0x01;
        std::fs::write(p, b).expect("write");
    });
    assert!(blockers.contains(&rel), "flipped asset byte: {blockers:?}");

    let (rel, blockers) = blockers_after("assets/", truncate_half);
    assert!(blockers.contains(&rel), "truncated asset: {blockers:?}");

    for fatal in ["manifest.json", "band.json"] {
        let (_tmp, root, _map, band) = repo_a();
        truncate_half(&root.join(fatal));
        assert!(
            import_dir(&root, Some(band)).is_err(),
            "damaged {fatal} must be a fatal import error"
        );
    }
}

#[test]
fn bundle_damage_is_rejected_or_harmless() {
    let v = variants().expect("variants");
    let mut original = Vec::new();
    cs_backup::create_bundle(&v.a, &v.assets, &mut original).expect("bundle");
    let tmp = tempfile::tempdir().expect("temp dir");

    let mut cases: Vec<(String, Vec<u8>)> = Vec::new();
    for offset in (0..original.len()).step_by(1021) {
        let mut b = original.clone();
        b[offset] ^= 0x5A;
        cases.push((format!("flip@{offset}"), b));
    }
    for tenth in 1..10 {
        let len = original.len() * tenth / 10;
        cases.push((format!("truncate@{len}"), original[..len].to_vec()));
    }
    cases.push((
        "truncate@-1".into(),
        original[..original.len() - 1].to_vec(),
    ));

    let (mut rejected, mut harmless, mut extract_checked) = (0usize, 0usize, 0usize);
    for (name, bytes) in &cases {
        match cs_backup::read_bundle(bytes.as_slice()) {
            Err(_) => {
                rejected += 1;
                if extract_checked < 8 {
                    extract_checked += 1;
                    let target = tmp.path().join(format!("restore-{extract_checked}"));
                    assert!(cs_backup::extract_to_dir(bytes.as_slice(), &target).is_err());
                    assert!(!target.exists(), "{name}: rejected restore left a target");
                }
            }
            Ok(r) => {
                // Accepted only if the damage did not touch any data (tar padding, end blocks).
                assert!(
                    r.outcome.data == v.a,
                    "{name}: accepted with different data"
                );
                harmless += 1;
            }
        }
    }
    let leftovers = std::fs::read_dir(tmp.path()).expect("list").count();
    assert_eq!(leftovers, 0, "rejected restores left files behind");
    report(&format!(
        "bundle damage: {} cases, {rejected} rejected, {harmless} accepted with identical data \
         (padding / end-of-archive bytes), 0 accepted with different data",
        cases.len()
    ));

    // A valid bundle still restores (sanity of the harness).
    let file = tmp.path().join("ok.csbackup");
    std::fs::write(&file, &original).expect("write");
    let target = tmp.path().join("ok");
    cs_backup::extract_to_dir(BufReader::new(File::open(&file).expect("open")), &target)
        .expect("restore");
    assert!(
        files(&target)
            == export(&v.a)
                .expect("export")
                .to_file_map(&v.assets)
                .expect("map")
    );
}
