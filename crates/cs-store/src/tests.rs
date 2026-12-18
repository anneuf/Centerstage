//! Unit tests that need crate internals (custom migration lists). Public-API tests are in
//! `tests/`.

use rusqlite::Connection;

use crate::schema::MIGRATIONS;
use crate::{SCHEMA_VERSION, Store, StoreError};

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

fn user_version(path: &std::path::Path) -> i64 {
    let c = Connection::open(path).expect("open");
    c.query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("user_version")
}

/// The released v1 schema alone (to create a database as an older build did).
static V1_ONLY: [&str; 1] = [MIGRATIONS[0]];
/// v1 + a synthetic v2 step, to exercise "migrate an existing database".
static TWO_STEPS: [&str; 2] = [
    MIGRATIONS[0],
    "CREATE TABLE test_v2 (id INTEGER PRIMARY KEY) STRICT;",
];
/// A v2 step that fails halfway: the first statement must be rolled back with it.
static BROKEN_V2: [&str; 2] = [
    MIGRATIONS[0],
    "CREATE TABLE test_v2 (id INTEGER PRIMARY KEY) STRICT; THIS IS NOT SQL;",
];

#[test]
fn empty_database_migrates_to_current_version_without_backup() {
    let dir = temp();
    let path = dir.path().join("store.sqlite3");
    let store = Store::open(&path).expect("open");
    assert!(store.migration_backup().is_none());
    store.close().expect("close");
    assert_eq!(user_version(&path), SCHEMA_VERSION);
    // Reopening is a no-op.
    let store = Store::open(&path).expect("reopen");
    assert!(store.migration_backup().is_none());
}

#[test]
fn existing_database_is_backed_up_before_migrating() {
    let dir = temp();
    let path = dir.path().join("store.sqlite3");
    Store::open_with(&path, &V1_ONLY)
        .expect("open v1")
        .close()
        .expect("close");
    {
        // Some content so the backup has something to prove.
        let c = Connection::open(&path).expect("open raw");
        c.execute(
            "INSERT INTO bands (id, name, settings, updated_at) VALUES ('b', 'Band', '{}', 0)",
            [],
        )
        .expect("insert");
    }
    let store = Store::open_with(&path, &TWO_STEPS).expect("migrate to v2");
    let backup = store.migration_backup().expect("backup made").to_owned();
    store.close().expect("close");
    assert_eq!(user_version(&path), 2);
    assert!(
        backup
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("store.sqlite3.backup-v1-")),
        "{backup:?}"
    );
    // The backup is the v1 database with its content, self-contained (no -wal needed).
    assert_eq!(user_version(&backup), 1);
    let c = Connection::open(&backup).expect("open backup");
    let name: String = c
        .query_row("SELECT name FROM bands WHERE id = 'b'", [], |r| r.get(0))
        .expect("band in backup");
    assert_eq!(name, "Band");
    let mode: String = c
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("mode");
    assert_eq!(mode, "delete");
}

#[test]
fn failing_migration_step_is_rolled_back_completely() {
    let dir = temp();
    let path = dir.path().join("store.sqlite3");
    Store::open_with(&path, &V1_ONLY)
        .expect("open v1")
        .close()
        .expect("close");
    let err = Store::open_with(&path, &BROKEN_V2)
        .err()
        .expect("broken step fails");
    assert!(matches!(err, StoreError::Sqlite(_)), "{err}");
    assert_eq!(user_version(&path), 1);
    let c = Connection::open(&path).expect("open raw");
    let n: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'test_v2'",
            [],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(n, 0, "the partial step must not survive");
}

#[test]
fn v1_database_migrates_to_v2_with_backup_and_keeps_its_data() {
    use cs_live::{LiveEngine, SessionId};

    let dir = temp();
    let path = dir.path().join("stage.sqlite3");
    Store::open_with(&path, &V1_ONLY)
        .expect("open v1")
        .close()
        .expect("close");
    {
        let c = Connection::open(&path).expect("open raw");
        c.execute(
            "INSERT INTO bands (id, name, settings, updated_at) VALUES ('b', 'Band', '{}', 0)",
            [],
        )
        .expect("insert");
    }
    assert_eq!(user_version(&path), 1);

    let store = Store::open(&path).expect("migrate to v2");
    let backup = store.migration_backup().expect("backup made").to_owned();
    assert_eq!(user_version(&backup), 1);
    // The live session table works after the migration.
    let band = cs_domain::id::BandId::from_uuid(uuid::Uuid::from_u128(7));
    let session = crate::LiveSession {
        snapshot_id: None,
        state: LiveEngine::new(SessionId(uuid::Uuid::from_u128(8)))
            .state()
            .clone(),
    };
    let saved = session.clone();
    store
        .write(move |w| w.save_live_state(band, &saved))
        .expect("save");
    assert_eq!(
        store.read(|r| r.load_live_state(band)).expect("load"),
        Some(session)
    );
    store.close().expect("close");
    assert_eq!(user_version(&path), SCHEMA_VERSION);
    let c = Connection::open(&path).expect("open raw");
    let name: String = c
        .query_row("SELECT name FROM bands WHERE id = 'b'", [], |r| r.get(0))
        .expect("band kept");
    assert_eq!(name, "Band");
}

/// The released v1 + v2 schemas (a stage or library database before M3.2c).
static V2_ONLY: [&str; 2] = [MIGRATIONS[0], MIGRATIONS[1]];

#[test]
fn v2_database_migrates_to_v3_with_backup_and_an_empty_journal() {
    use crate::{PendingChange, RecordRef, RecordType};

    let dir = temp();
    let path = dir.path().join("library.sqlite3");
    Store::open_with(&path, &V2_ONLY)
        .expect("open v2")
        .close()
        .expect("close");
    {
        let c = Connection::open(&path).expect("open raw");
        c.execute(
            "INSERT INTO bands (id, name, settings, updated_at) VALUES ('b', 'Band', '{}', 0)",
            [],
        )
        .expect("insert");
    }
    assert_eq!(user_version(&path), 2);

    let store = Store::open(&path).expect("migrate to v3");
    let backup = store.migration_backup().expect("backup made").to_owned();
    assert_eq!(user_version(&backup), 2);
    let band = cs_domain::id::BandId::from_uuid(uuid::Uuid::from_u128(7));
    assert!(
        store
            .read(|r| r.list_pending_changes(band))
            .expect("outbox")
            .is_empty()
    );
    let song = RecordRef::new(RecordType::Song, "s");
    store
        .write(move |w| w.record_pending_change(band, &song, PendingChange::Upsert))
        .expect("journal works");
    store.close().expect("close");
    assert_eq!(user_version(&path), SCHEMA_VERSION);
    let c = Connection::open(&path).expect("open raw");
    let name: String = c
        .query_row("SELECT name FROM bands WHERE id = 'b'", [], |r| r.get(0))
        .expect("band kept");
    assert_eq!(name, "Band");
}

/// The released v1–v3 schemas (a library database before M3.3d).
static V3_ONLY: [&str; 3] = [MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2]];

#[test]
fn v3_database_migrates_to_v4_and_keeps_drafts_without_a_position() {
    use crate::{DraftPosition, FitStatus, PageDraft};
    use cs_domain::document::PageDocument;
    use cs_domain::id::{ArrangementId, BandId, PageId};
    use cs_domain::page::{CanvasSize, Layout, Page, PageStyle};

    let dir = temp();
    let path = dir.path().join("library.sqlite3");
    let band = BandId::from_uuid(uuid::Uuid::from_u128(7));
    let page = PageId::from_uuid(uuid::Uuid::from_u128(9));
    let draft = PageDraft {
        page: Page {
            id: page,
            band_id: band,
            arrangement_id: ArrangementId::from_uuid(uuid::Uuid::from_u128(8)),
            layout: Layout::Flow,
            design: CanvasSize::default(),
            style: PageStyle::default(),
            document: PageDocument::new(Vec::new()),
        },
        base_revision: None,
        fit_status: FitStatus::DoesntFit,
    };
    {
        let store = Store::open_with(&path, &V3_ONLY).expect("open v3");
        let d = draft.clone();
        store
            .write(move |w| w.save_page_draft(band, &d))
            .expect("draft on v3");
        store.close().expect("close");
    }
    assert_eq!(user_version(&path), 3);

    let store = Store::open(&path).expect("migrate to v4");
    let backup = store.migration_backup().expect("backup made").to_owned();
    assert_eq!(user_version(&backup), 3);
    let stored = store
        .read(move |r| r.get_page_draft(band, page))
        .expect("read")
        .expect("draft kept");
    assert_eq!(stored.draft, draft);
    assert_eq!(stored.position, None);
    let pos = DraftPosition {
        after: Some(PageId::from_uuid(uuid::Uuid::from_u128(1))),
        before: None,
    };
    let p = pos.clone();
    store
        .write(move |w| w.set_page_draft_position(band, page, Some(&p)))
        .expect("position");
    let stored = store
        .read(move |r| r.get_page_draft(band, page))
        .expect("read")
        .expect("draft");
    assert_eq!(stored.position, Some(pos));
    store.close().expect("close");
    assert_eq!(user_version(&path), SCHEMA_VERSION);
}

/// The released v1–v4 schemas (a stage or library database before M3.7c).
static V4_ONLY: [&str; 4] = [MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2], MIGRATIONS[3]];

#[test]
fn v4_database_migrates_to_v5_with_backup_and_keeps_the_live_session() {
    use cs_live::{LiveEngine, SessionId};

    let dir = temp();
    let path = dir.path().join("library.sqlite3");
    let band = cs_domain::id::BandId::from_uuid(uuid::Uuid::from_u128(7));
    let session = crate::LiveSession {
        snapshot_id: None,
        state: LiveEngine::new(SessionId(uuid::Uuid::from_u128(8)))
            .state()
            .clone(),
    };
    {
        let store = Store::open_with(&path, &V4_ONLY).expect("open v4");
        let s = session.clone();
        store
            .write(move |w| w.save_live_state(band, &s))
            .expect("session on v4");
        store.close().expect("close");
    }
    assert_eq!(user_version(&path), 4);

    let store = Store::open(&path).expect("migrate to v5");
    let backup = store.migration_backup().expect("backup made").to_owned();
    assert_eq!(user_version(&backup), 4);
    assert_eq!(
        store.read(|r| r.load_live_state(band)).expect("load"),
        Some(session)
    );
    assert!(
        store
            .read(|r| r.list_local_snapshot_ids(band))
            .expect("list")
            .is_empty()
    );
    let id = "ab".repeat(32);
    let i = id.clone();
    store
        .write(move |w| w.save_local_snapshot(band, &i, b"{}"))
        .expect("snapshot table works");
    store.close().expect("close");
    assert_eq!(user_version(&path), SCHEMA_VERSION);
}

/// The released v1–v7 schemas (a library database before M4.5c).
static V7_ONLY: [&str; 7] = [
    MIGRATIONS[0],
    MIGRATIONS[1],
    MIGRATIONS[2],
    MIGRATIONS[3],
    MIGRATIONS[4],
    MIGRATIONS[5],
    MIGRATIONS[6],
];

#[test]
fn v7_database_migrates_to_v8_with_backup_and_keeps_the_setup_rows() {
    use crate::SetupKind;

    let dir = temp();
    let path = dir.path().join("library.sqlite3");
    let band = cs_domain::id::BandId::from_uuid(uuid::Uuid::from_u128(9));
    {
        let store = Store::open_with(&path, &V7_ONLY).expect("open v7");
        store
            .write(move |w| {
                w.put_band_setup(band, SetupKind::Join, r#"{"step":"signed_in"}"#)?;
                w.put_band_remote(band, r#"{"host":"https://git.example.org"}"#)
            })
            .expect("rows on v7");
        store.close().expect("close");
    }
    assert_eq!(user_version(&path), 7);

    let store = Store::open(&path).expect("migrate to v8");
    let backup = store.migration_backup().expect("backup made").to_owned();
    assert_eq!(user_version(&backup), 7);
    assert_eq!(
        store
            .read(|r| r.get_band_setup(band))
            .expect("read")
            .expect("setup kept")
            .kind,
        SetupKind::Join
    );
    assert!(
        store
            .read(|r| r.get_band_remote(band))
            .expect("read")
            .is_some()
    );
    assert!(
        store
            .read(|r| r.get_sync_status(band))
            .expect("read")
            .is_none()
    );
    store
        .write(move |w| w.record_sync_attempt(band, 1_000, true))
        .expect("sync status table works");
    store.close().expect("close");
    assert_eq!(user_version(&path), SCHEMA_VERSION);
}
