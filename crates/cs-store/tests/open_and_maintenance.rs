//! Connection settings, schema version handling, quick_check and backups (public API).

use std::io::{Seek, SeekFrom, Write};

use cs_store::{BUSY_TIMEOUT, JOURNAL_SIZE_LIMIT_BYTES, SCHEMA_VERSION, Store, StoreError};
use rusqlite::Connection;

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

#[test]
fn write_and_read_connections_use_the_adr_0010_settings() {
    let dir = temp();
    let store = Store::open(dir.path().join("s.sqlite3")).expect("open");
    let w = store.write(|w| w.settings()).expect("writer settings");
    let r = store.read(|r| r.settings()).expect("reader settings");
    for s in [&w, &r] {
        assert_eq!(s.journal_mode, "wal");
        assert_eq!(s.synchronous, 2, "FULL");
        assert!(s.foreign_keys);
        assert_eq!(
            s.busy_timeout_ms,
            i64::try_from(BUSY_TIMEOUT.as_millis()).expect("fits")
        );
        assert_eq!(s.journal_size_limit_bytes, JOURNAL_SIZE_LIMIT_BYTES);
        assert_eq!(s.user_version, SCHEMA_VERSION);
    }
}

#[test]
fn all_tables_are_strict() {
    let dir = temp();
    let path = dir.path().join("s.sqlite3");
    Store::open(&path).expect("open").close().expect("close");
    let c = Connection::open(&path).expect("raw");
    let mut stmt = c
        .prepare("SELECT name, strict FROM pragma_table_list WHERE schema = 'main' AND name NOT LIKE 'sqlite_%'")
        .expect("prepare");
    let tables: Vec<(String, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows");
    assert!(tables.len() >= 14, "{tables:?}");
    for (name, strict) in tables {
        assert_eq!(strict, 1, "table {name} is not STRICT");
    }
}

#[test]
fn newer_schema_is_refused() {
    let dir = temp();
    let path = dir.path().join("s.sqlite3");
    Store::open(&path).expect("open").close().expect("close");
    Connection::open(&path)
        .expect("raw")
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .expect("bump");
    let err = Store::open(&path).err().expect("refused");
    match err {
        StoreError::NewerSchema { found, supported } => {
            assert_eq!((found, supported), (SCHEMA_VERSION + 1, SCHEMA_VERSION));
        }
        other => panic!("unexpected error: {other}"),
    }
    assert!(err_message_mentions_update(&path));
}

fn err_message_mentions_update(path: &std::path::Path) -> bool {
    Store::open(path)
        .err()
        .is_some_and(|e| e.to_string().contains("newer than this build"))
}

#[test]
fn foreign_database_is_refused() {
    let dir = temp();
    let path = dir.path().join("other.sqlite3");
    Connection::open(&path)
        .expect("raw")
        .execute_batch("CREATE TABLE something (x INTEGER);")
        .expect("create");
    assert!(matches!(
        Store::open(&path).err(),
        Some(StoreError::NotAStoreDatabase)
    ));
}

#[test]
fn backup_produces_a_readable_consistent_copy() {
    let dir = temp();
    let store = Store::open(dir.path().join("s.sqlite3")).expect("open");
    let dest = dir.path().join("copy.sqlite3");
    store.backup_to(&dest).expect("backup");
    store.quick_check().expect("source ok");
    // Refuses to overwrite.
    assert!(matches!(store.backup_to(&dest), Err(StoreError::Io(_))));
    drop(store);
    assert!(!dir.path().join("copy.sqlite3.tmp").exists());
    let copy = Store::open(&dest).expect("backup opens as a store");
    copy.quick_check().expect("copy ok");
    assert_eq!(
        copy.read(|r| r.settings()).expect("settings").user_version,
        SCHEMA_VERSION
    );
}

#[test]
fn quick_check_reports_a_corrupted_file() {
    let dir = temp();
    let path = dir.path().join("s.sqlite3");
    Store::open(&path).expect("open").close().expect("close");
    let len = std::fs::metadata(&path).expect("meta").len();
    let page = 4096;
    assert!(len >= 3 * page, "schema spans several pages ({len} bytes)");
    {
        // Overwrite everything after page 1 (the header page) with garbage.
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open file");
        f.seek(SeekFrom::Start(page)).expect("seek");
        let junk = vec![0xA5_u8; usize::try_from(len - page).expect("fits")];
        f.write_all(&junk).expect("write");
        f.sync_all().expect("sync");
    }
    match Store::open(&path).err() {
        Some(StoreError::IntegrityCheckFailed(msgs)) => assert!(!msgs.is_empty()),
        other => panic!("expected IntegrityCheckFailed, got {other:?}"),
    }
}

#[test]
fn store_is_shareable_and_serializes_concurrent_writes() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Store>();

    let dir = temp();
    let store = std::sync::Arc::new(Store::open(dir.path().join("s.sqlite3")).expect("open"));
    let handles: Vec<_> = (0..8_u64)
        .map(|t| {
            let store = std::sync::Arc::clone(&store);
            std::thread::spawn(move || {
                for i in 0..10_u64 {
                    let band = cs_domain::band::Band {
                        id: format!("0193c3f0-0000-7000-8000-{:012x}", t * 100 + i)
                            .parse()
                            .expect("id"),
                        name: format!("Band {t}-{i}"),
                        settings: cs_domain::band::BandSettings::default(),
                    };
                    store.write(move |w| w.upsert_band(&band)).expect("write");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("thread");
    }
    assert_eq!(store.read(|r| r.list_bands()).expect("list").len(), 80);
}

#[test]
fn nested_write_is_refused_instead_of_deadlocking() {
    let dir = temp();
    let store = std::sync::Arc::new(Store::open(dir.path().join("s.sqlite3")).expect("open"));
    let inner = std::sync::Arc::clone(&store);
    let r = store.write(move |_w| inner.write(|_| Ok(())));
    assert!(matches!(r, Err(StoreError::NestedWrite)), "{r:?}");
    drop(r);
}

#[test]
fn close_checkpoints_and_truncates_the_wal() {
    let dir = temp();
    let path = dir.path().join("s.sqlite3");
    let store = Store::open(&path).expect("open");
    let band = cs_domain::band::Band {
        id: "0193c3f0-0000-7000-8000-000000000001".parse().expect("id"),
        name: "Band".into(),
        settings: cs_domain::band::BandSettings::default(),
    };
    store.write(move |w| w.upsert_band(&band)).expect("write");
    let wal = dir.path().join("s.sqlite3-wal");
    assert!(std::fs::metadata(&wal).expect("wal exists").len() > 0);
    store.close().expect("close");
    // After TRUNCATE the WAL is empty (or removed when the last connection closed).
    assert!(std::fs::metadata(&wal).map_or(true, |m| m.len() == 0));
}

/// Names in `dir`, sorted.
fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("list")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn new_database_is_created_complete_and_leaves_no_temp_files() {
    let dir = temp();
    let path = dir.path().join("lib.sqlite3");
    let store = Store::open(&path).expect("create");
    // While open, only the database and its WAL/SHM exist: no temp, no backup.
    assert!(
        names(dir.path())
            .iter()
            .all(|n| n == "lib.sqlite3" || n == "lib.sqlite3-wal" || n == "lib.sqlite3-shm"),
        "unexpected files: {:?}",
        names(dir.path())
    );
    store.close().expect("close");
    assert!(std::fs::metadata(&path).expect("meta").len() > 0);
    // The main file alone is a complete database (schema checkpointed before the rename).
    let conn = Connection::open(&path).expect("raw open");
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("user_version");
    assert_eq!(v, SCHEMA_VERSION);
}

#[test]
fn zero_length_database_file_is_refused_and_kept() {
    let dir = temp();
    let path = dir.path().join("lib.sqlite3");
    std::fs::write(&path, b"").expect("empty file");
    match Store::open(&path).err() {
        Some(StoreError::EmptyDatabaseFile(p)) => assert_eq!(p, path),
        other => panic!("expected EmptyDatabaseFile, got {other:?}"),
    }
    assert_eq!(std::fs::metadata(&path).expect("kept").len(), 0);
    assert_eq!(names(dir.path()), ["lib.sqlite3"], "nothing created");

    // Also with a leftover WAL next to it: refused, WAL untouched.
    std::fs::write(dir.path().join("lib.sqlite3-wal"), b"wal bytes").expect("wal");
    assert!(matches!(
        Store::open(&path),
        Err(StoreError::EmptyDatabaseFile(_))
    ));
    assert_eq!(
        std::fs::read(dir.path().join("lib.sqlite3-wal")).expect("wal kept"),
        b"wal bytes"
    );
}

#[test]
fn non_database_file_is_refused() {
    let dir = temp();
    let path = dir.path().join("lib.sqlite3");
    std::fs::write(&path, b"not a database").expect("write");
    assert!(matches!(
        Store::open(&path),
        Err(StoreError::IntegrityCheckFailed(_))
    ));
    assert_eq!(std::fs::read(&path).expect("kept"), b"not a database");
}

#[test]
fn missing_database_with_leftover_journal_is_refused() {
    for sidecar in ["lib.sqlite3-wal", "lib.sqlite3-journal"] {
        let dir = temp();
        let path = dir.path().join("lib.sqlite3");
        let side = dir.path().join(sidecar);
        std::fs::write(&side, b"journal bytes").expect("plant");
        match Store::open(&path).err() {
            Some(StoreError::MissingDatabaseFile { sidecar: s }) => assert_eq!(s, side),
            other => panic!("expected MissingDatabaseFile for {sidecar}, got {other:?}"),
        }
        assert!(!path.exists(), "no database created ({sidecar})");
        assert_eq!(std::fs::read(&side).expect("kept"), b"journal bytes");
    }
}

#[test]
fn stale_creation_temp_files_are_removed_and_nothing_else() {
    let dir = temp();
    let d = dir.path();
    let stale = [
        ".lib.sqlite3.99-0.cs-new",
        ".lib.sqlite3.99-0.cs-new-wal",
        ".lib.sqlite3.99-0.cs-new-shm",
        ".lib.sqlite3.99-1.cs-new-journal",
    ];
    let survivors = [
        ".other.sqlite3.99-0.cs-new",
        ".lib.sqlite3.99-0.cs-new.bak",
        ".lib.sqlite3.x-0.cs-new",
        "lib.sqlite3.99-0.cs-new",
        "lib.sqlite3.backup-v1-123",
    ];
    for n in stale.iter().chain(&survivors) {
        std::fs::write(d.join(n), b"x").expect("plant");
    }
    std::fs::create_dir(d.join(".lib.sqlite3.99-2.cs-new")).expect("dir with file pattern");
    Store::open(d.join("lib.sqlite3"))
        .expect("create")
        .close()
        .expect("close");
    let left = names(d);
    for n in stale {
        assert!(!left.iter().any(|l| l == n), "{n} not removed");
    }
    for n in survivors {
        assert!(left.iter().any(|l| l == n), "{n} removed");
    }
    assert!(
        d.join(".lib.sqlite3.99-2.cs-new").is_dir(),
        "directory removed"
    );
}
