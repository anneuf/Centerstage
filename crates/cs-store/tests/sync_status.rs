//! Schema v8 (M4.5c): the device-local sync status per band.

mod common;

use common::temp_store;
use cs_domain::id::BandId;

fn band(n: u128) -> BandId {
    BandId::from_uuid(uuid::Uuid::from_u128(n))
}

#[test]
fn attempts_successes_and_failures_are_recorded() {
    let (_dir, store) = temp_store();
    let (a, b) = (band(1), band(2));
    assert!(
        store
            .read(|r| r.get_sync_status(a))
            .expect("read")
            .is_none()
    );

    // First attempt runs: no success, no error yet.
    store
        .write(move |w| w.record_sync_attempt(a, 1_000, true))
        .expect("attempt");
    let s = store
        .read(|r| r.get_sync_status(a))
        .expect("read")
        .expect("row");
    assert_eq!(s.last_attempt_ms, Some(1_000));
    assert_eq!(s.last_success_ms, None);
    assert_eq!(s.last_error, None);
    assert_eq!(s.consecutive_failures, 0);
    assert!(s.pending_changes);

    // Two failures in a row, then a success.
    store
        .write(move |w| w.record_sync_result(a, 1_000, Some("offline"), true))
        .expect("fail 1");
    store
        .write(move |w| {
            w.record_sync_attempt(a, 2_000, true)?;
            w.record_sync_result(a, 2_000, Some("sign_in_required"), true)
        })
        .expect("fail 2");
    let s = store
        .read(|r| r.get_sync_status(a))
        .expect("read")
        .expect("row");
    assert_eq!(s.last_attempt_ms, Some(2_000));
    assert_eq!(s.last_success_ms, None);
    assert_eq!(s.last_error.as_deref(), Some("sign_in_required"));
    assert_eq!(s.consecutive_failures, 2);

    store
        .write(move |w| {
            w.record_sync_attempt(a, 3_000, true)?;
            w.record_sync_result(a, 3_000, None, false)
        })
        .expect("success");
    let s = store
        .read(|r| r.get_sync_status(a))
        .expect("read")
        .expect("row");
    assert_eq!(s.last_attempt_ms, Some(3_000));
    assert_eq!(s.last_success_ms, Some(3_000));
    assert_eq!(s.last_error, None);
    assert_eq!(s.consecutive_failures, 0);
    assert!(!s.pending_changes);

    // A failure after a success keeps the last success.
    store
        .write(move |w| w.record_sync_result(a, 4_000, Some("offline"), false))
        .expect("fail");
    let s = store
        .read(|r| r.get_sync_status(a))
        .expect("read")
        .expect("row");
    assert_eq!(s.last_success_ms, Some(3_000));
    assert_eq!(s.consecutive_failures, 1);

    // Other bands are untouched; a result without an attempt row creates one.
    assert!(
        store
            .read(|r| r.get_sync_status(b))
            .expect("read")
            .is_none()
    );
    store
        .write(move |w| w.record_sync_result(b, 5_000, None, false))
        .expect("result only");
    let s = store
        .read(|r| r.get_sync_status(b))
        .expect("read")
        .expect("row");
    assert_eq!(
        (s.last_attempt_ms, s.last_success_ms),
        (Some(5_000), Some(5_000))
    );

    assert!(
        store
            .write(move |w| w.delete_sync_status(a))
            .expect("delete")
    );
    assert!(
        !store
            .write(move |w| w.delete_sync_status(a))
            .expect("delete")
    );
    assert!(
        store
            .read(|r| r.get_sync_status(a))
            .expect("read")
            .is_none()
    );
}

#[test]
fn an_oversized_error_code_is_refused_and_nothing_changes() {
    let (_dir, store) = temp_store();
    let a = band(1);
    store
        .write(move |w| w.record_sync_attempt(a, 1_000, false))
        .expect("attempt");
    let long = "x".repeat(65);
    assert!(
        store
            .write(move |w| w.record_sync_result(a, 1_000, Some(&long), false))
            .is_err()
    );
    let s = store
        .read(|r| r.get_sync_status(a))
        .expect("read")
        .expect("row");
    assert_eq!(s.last_error, None);
    assert_eq!(s.consecutive_failures, 0);
}
