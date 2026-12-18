//! Device-local live session (schema v2, M2.3) and local snapshots (schema v5, M3.7c).

use cs_domain::id::{BandId, SetEntryId, SongId};
use cs_live::{
    Action, CommandId, LiveEngine, NavigationPlan, Phase, PlanEntry, PlanSet, SessionId,
};
use cs_store::{LiveSession, Store, StoreError, is_snapshot_id};
use uuid::Uuid;

const SNAP: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn plan() -> NavigationPlan {
    NavigationPlan::new(vec![PlanSet {
        label: "Set 1".into(),
        entries: vec![PlanEntry {
            entry_id: SetEntryId::from_uuid(Uuid::from_u128(1)),
            song_id: SongId::from_uuid(Uuid::from_u128(2)),
            page_count: 3,
        }],
    }])
    .expect("plan")
}

fn live_engine() -> LiveEngine {
    let mut e = LiveEngine::new(SessionId(Uuid::from_u128(9)));
    e.load(plan()).expect("load");
    for (n, a) in [(10, Action::NextPage), (11, Action::NextPage)] {
        let cmd = e.local_command(CommandId(Uuid::from_u128(n)), a);
        e.apply(&cmd);
    }
    e
}

fn band(n: u128) -> BandId {
    BandId::from_uuid(Uuid::from_u128(n))
}

#[test]
fn live_session_round_trips_and_is_band_scoped() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = Store::open(dir.path().join("stage.sqlite3")).expect("open");
    let (a, b) = (band(100), band(200));
    assert_eq!(store.read(|r| r.load_live_state(a)).expect("load"), None);

    let engine = live_engine();
    assert_eq!(engine.phase(), Phase::Live);
    let session = LiveSession {
        snapshot_id: Some(SNAP.into()),
        state: engine.state().clone(),
    };
    let s = session.clone();
    store
        .write(move |w| w.save_live_state(a, &s))
        .expect("save");
    assert_eq!(
        store.read(|r| r.load_live_state(a)).expect("load"),
        Some(session.clone())
    );
    assert_eq!(store.read(|r| r.load_live_state(b)).expect("load b"), None);

    // Overwrite with the next state.
    let mut engine = engine;
    let cmd = engine.local_command(CommandId(Uuid::from_u128(12)), Action::PrevPage);
    engine.apply(&cmd);
    let next = LiveSession {
        snapshot_id: Some(SNAP.into()),
        state: engine.state().clone(),
    };
    let s = next.clone();
    store
        .write(move |w| w.save_live_state(a, &s))
        .expect("save 2");
    let loaded = store
        .read(|r| r.load_live_state(a))
        .expect("load")
        .expect("present");
    assert_eq!(loaded, next);
    assert_eq!(loaded.state.revision, session.state.revision + 1);
}

#[test]
fn inconsistent_live_sessions_are_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = Store::open(dir.path().join("stage.sqlite3")).expect("open");
    let loaded = live_engine().state().clone();
    let idle = LiveEngine::new(SessionId(Uuid::from_u128(9)))
        .state()
        .clone();
    for bad in [
        LiveSession {
            snapshot_id: None,
            state: loaded.clone(),
        },
        LiveSession {
            snapshot_id: Some(SNAP.into()),
            state: idle,
        },
        LiveSession {
            snapshot_id: Some(SNAP.to_uppercase()),
            state: loaded.clone(),
        },
        LiveSession {
            snapshot_id: Some("../x".into()),
            state: loaded,
        },
    ] {
        let err = store
            .write(move |w| w.save_live_state(band(1), &bad))
            .expect_err("refused");
        assert!(matches!(err, StoreError::InvalidLiveSession(_)), "{err}");
    }
    assert_eq!(
        store.read(|r| r.load_live_state(band(1))).expect("load"),
        None
    );
    assert!(is_snapshot_id(SNAP));
    assert!(!is_snapshot_id(&SNAP[1..]));
}

#[test]
fn local_snapshots_are_band_scoped_and_retained_explicitly() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = Store::open(dir.path().join("library.sqlite3")).expect("open");
    let (a, b) = (band(1), band(2));
    let other = "f".repeat(64);
    for (bd, id, bytes) in [
        (a, SNAP, b"first".as_slice()),
        (a, other.as_str(), b"second".as_slice()),
        (b, SNAP, b"band b".as_slice()),
    ] {
        let (id, bytes) = (id.to_owned(), bytes.to_vec());
        store
            .write(move |w| w.save_local_snapshot(bd, &id, &bytes))
            .expect("save");
    }
    let load = |bd: BandId, id: &str| {
        let id = id.to_owned();
        store
            .read(move |r| r.load_local_snapshot(bd, &id))
            .expect("load")
    };
    // A second save of the same ID with other bytes repairs the row (content-addressed: the
    // stored bytes were damaged).
    store
        .write(|w| w.save_local_snapshot(band(1), SNAP, b"damaged"))
        .expect("same id again");
    assert_eq!(load(a, SNAP).as_deref(), Some(b"damaged".as_slice()));
    store
        .write(|w| w.save_local_snapshot(band(1), SNAP, b"first"))
        .expect("repair");
    assert_eq!(load(a, SNAP).as_deref(), Some(b"first".as_slice()));
    assert_eq!(load(b, SNAP).as_deref(), Some(b"band b".as_slice()));
    assert_eq!(load(b, &other), None);
    assert_eq!(load(a, "../x"), None);
    assert_eq!(
        store.read(|r| r.list_local_snapshot_ids(a)).expect("list"),
        vec![SNAP.to_owned(), other.clone()]
    );

    // Keep one: only band a loses the other snapshot.
    let removed = store
        .write(|w| w.retain_local_snapshots(band(1), Some(SNAP)))
        .expect("retain");
    assert_eq!(removed, 1);
    assert_eq!(
        store.read(|r| r.list_local_snapshot_ids(a)).expect("list"),
        vec![SNAP.to_owned()]
    );
    assert_eq!(
        store.read(|r| r.list_local_snapshot_ids(b)).expect("list"),
        vec![SNAP.to_owned()]
    );
    // Keep none.
    assert_eq!(
        store
            .write(|w| w.retain_local_snapshots(band(1), None))
            .expect("retain none"),
        1
    );
    assert!(load(a, SNAP).is_none());
    assert!(load(b, SNAP).is_some());

    // Bad input is refused and writes nothing.
    for (id, bytes) in [("ABC", b"x".as_slice()), (SNAP, b"".as_slice())] {
        let (id, bytes) = (id.to_owned(), bytes.to_vec());
        assert!(
            store
                .write(move |w| w.save_local_snapshot(band(1), &id, &bytes))
                .is_err()
        );
    }
    assert!(load(a, SNAP).is_none());
    assert!(matches!(
        store.write(|w| w.save_local_snapshot(band(1), "nope", b"x")),
        Err(StoreError::InvalidLiveSession(_))
    ));
}
