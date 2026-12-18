//! Disk-full simulation (M1.8), cross-platform and without root:
//!
//! - SQLite: `PRAGMA max_page_count` on a raw connection to a store database forces
//!   `SQLITE_FULL` (cs-store has no hook to limit its own writer connection, see RESULTS.md).
//! - File writers: no hook exists to fail `write`/`fsync`/`rename` with `ENOSPC`; what can be
//!   injected is an asset source or an output writer that fails with `StorageFull`.

mod common;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::{self, Write};

use common::{files, is_temp, report};
use cs_domain::asset::AssetHash;
use cs_fixture_gen::{Profile, Spec, generate, write_db};
use cs_repo_format::{AssetFile, AssetSource, WriteError, export, import_dir, write_to_dir};
use cs_resilience::{member, member_number, variants};
use cs_store::Store;
use rusqlite::{Connection, ErrorCode, params};

fn disk_full() -> io::Error {
    io::Error::new(io::ErrorKind::StorageFull, "simulated disk full")
}

/// Inserts member `n` with plain SQL in one `BEGIN IMMEDIATE` transaction (what the store's
/// writer does, without the store).
fn insert_member(conn: &Connection, band: cs_domain::id::BandId, n: u64) -> rusqlite::Result<()> {
    let m = member(band, n);
    let instruments = format!(
        "[{}]",
        m.instruments
            .iter()
            .map(|i| format!("\"{i}\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let r = conn
        .execute(
            "INSERT INTO members (band_id, id, display_name, instruments, role, active, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'member', ?5, 0)",
            params![
                band.to_string(),
                m.id.to_string(),
                m.display_name,
                instruments,
                i64::from(m.active)
            ],
        )
        .and_then(|_| conn.execute_batch("COMMIT"));
    if r.is_err() && !conn.is_autocommit() {
        conn.execute_batch("ROLLBACK")?;
    }
    r
}

#[test]
fn sqlite_full_keeps_commits_and_recovers_after_space_is_freed() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let db = tmp.path().join("store.sqlite3");
    let fixture = generate(&Spec {
        seed: 3,
        profile: Profile::TwoBands,
    })
    .expect("fixture");
    write_db(&db, &fixture).expect("write db");
    let refs: Vec<_> = fixture
        .bands
        .iter()
        .map(|b| b.data.library.clone())
        .collect();
    let band = refs[0].band.id;

    let conn = Connection::open(&db).expect("raw open");
    let mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
        .expect("wal");
    assert_eq!(mode, "wal");
    conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;")
        .expect("pragmas");
    let pages: i64 = conn
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .expect("page_count");
    let limit: i64 = conn
        .query_row(&format!("PRAGMA max_page_count = {}", pages + 8), [], |r| {
            r.get(0)
        })
        .expect("max_page_count");
    assert_eq!(limit, pages + 8);

    let mut acked = Vec::new();
    let mut failure = None;
    for n in 1..100_000u64 {
        match insert_member(&conn, band, n) {
            Ok(()) => acked.push(n),
            Err(e) => {
                failure = Some(e);
                break;
            }
        }
    }
    let failure = failure.expect("the page limit must be reached");
    assert_eq!(
        failure.sqlite_error_code(),
        Some(ErrorCode::DiskFull),
        "{failure}"
    );
    assert!(conn.is_autocommit(), "failed transaction rolled back");
    let failed_n = acked.len() as u64 + 1;
    // Still full: the next attempt fails the same way, nothing half-written.
    assert!(insert_member(&conn, band, failed_n).is_err());

    // "Free space" and continue on the same connection.
    conn.query_row("PRAGMA max_page_count = 1000000", [], |r| {
        r.get::<_, i64>(0)
    })
    .expect("raise limit");
    for n in failed_n..failed_n + 5 {
        insert_member(&conn, band, n).expect("write after space was freed");
        acked.push(n);
    }
    conn.close().map_err(|(_, e)| e).expect("close raw");

    let store = Store::open(&db).expect("store opens after SQLITE_FULL");
    store.quick_check().expect("quick_check");
    let mut lib = store.read(|r| r.load_library(band)).expect("load");
    let mut present: Vec<u64> = Vec::new();
    for m in &lib.members {
        if let Some(n) = member_number(&m.id) {
            assert_eq!(m, &member(band, n));
            present.push(n);
        }
    }
    present.sort_unstable();
    assert_eq!(present, acked, "exactly the committed members");
    lib.members.retain(|m| member_number(&m.id).is_none());
    assert!(lib == refs[0], "fixture data intact");
    let m = member(band, 999_999);
    store
        .write(move |w| w.upsert_member(band, &m))
        .expect("store write");
    store.close().expect("close");
    report(&format!(
        "SQLITE_FULL: {} commits before the limit, failed write rolled back, 5 writes after \
         raising the limit, store reopened with quick_check ok",
        failed_n - 1
    ));
}

/// Asset source that returns `ok` assets, then fails with `StorageFull`.
struct FailingSource<'a> {
    inner: &'a BTreeMap<AssetHash, Vec<u8>>,
    ok: Cell<usize>,
}

impl AssetSource for FailingSource<'_> {
    fn read_asset(&self, asset: &AssetFile) -> io::Result<Vec<u8>> {
        match self.ok.get() {
            0 => Err(disk_full()),
            n => {
                self.ok.set(n - 1);
                self.inner.read_asset(asset)
            }
        }
    }
}

#[test]
fn repo_write_failing_mid_way_leaves_only_complete_files() {
    let v = variants().expect("variants");
    let band = v.a.library.band.id;
    let export_a = export(&v.a).expect("export");
    let map_a = export_a.to_file_map(&v.assets).expect("map");
    assert!(export_a.assets().len() >= 2, "fixture needs two assets");
    for ok in [0, 1] {
        let tmp = tempfile::tempdir().expect("temp dir");
        let root = tmp.path();
        let source = FailingSource {
            inner: &v.assets,
            ok: Cell::new(ok),
        };
        let err = write_to_dir(root, &export_a, &source).expect_err("write must fail");
        assert!(matches!(err, WriteError::AssetSource { .. }), "{err}");
        let got = files(root);
        assert!(!got.keys().any(|p| is_temp(p)), "temp file left behind");
        assert_eq!(got.len(), ok, "only the completed assets exist");
        for (rel, bytes) in &got {
            assert!(
                rel.starts_with("assets/") && map_a.get(rel) == Some(bytes),
                "{rel}"
            );
        }
        assert!(
            import_dir(root, Some(band)).is_err(),
            "no manifest: not a repository yet"
        );
        // Retry with space available.
        write_to_dir(root, &export_a, &v.assets).expect("retry");
        assert!(files(root) == map_a);
    }
}

/// Output that accepts `limit` bytes, then fails with `StorageFull`.
struct FullWriter {
    written: usize,
    limit: usize,
}

impl Write for FullWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written >= self.limit {
            return Err(disk_full());
        }
        let n = buf.len().min(self.limit - self.written);
        self.written += n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn bundle_write_failures_are_errors_and_keep_the_old_bundle() {
    let v = variants().expect("variants");
    let mut full = Vec::new();
    cs_backup::create_bundle(&v.a, &v.assets, &mut full).expect("bundle");
    for limit in [0, 100, 512, 10_000, full.len() / 2, full.len() - 1] {
        let w = FullWriter { written: 0, limit };
        assert!(
            cs_backup::create_bundle(&v.a, &v.assets, w).is_err(),
            "limit {limit}: disk full must be an error"
        );
    }

    let tmp = tempfile::tempdir().expect("temp dir");
    let path = tmp.path().join("band.csbackup");
    std::fs::write(&path, &full).expect("old bundle");
    let source = FailingSource {
        inner: &v.assets,
        ok: Cell::new(1),
    };
    assert!(cs_backup::create_bundle_file(&v.b, &source, &path).is_err());
    assert_eq!(
        std::fs::read(&path).expect("read"),
        full,
        "old bundle unchanged"
    );
    let entries = std::fs::read_dir(tmp.path()).expect("list").count();
    assert_eq!(entries, 1, "no temp file left behind");
}
