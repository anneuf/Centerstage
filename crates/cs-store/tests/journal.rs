//! Device-local edit journal (schema v3): pending-change outbox and undo log.

mod common;

use common::{id, temp_store};
use cs_domain::id::BandId;
use cs_store::{PendingChange, RecordRef, RecordType, StoreError, UndoRecord};

fn song(n: u64) -> RecordRef {
    RecordRef::new(RecordType::Song, id::<BandId>(n))
}

fn entry(action: &str, trash: bool) -> UndoRecord {
    UndoRecord {
        action: action.into(),
        subject: r#"{"title":"Synthetic"}"#.into(),
        trash,
        before: "{}".into(),
        after: r#"{"songs":[]}"#.into(),
    }
}

#[test]
fn pending_changes_keep_one_row_per_record_with_a_growing_seq() {
    let (_dir, store) = temp_store();
    let (a, b): (BandId, BandId) = (id(1), id(2));
    let seqs = store
        .write(move |w| {
            let s1 = w.record_pending_change(a, &song(10), PendingChange::Upsert)?;
            let s2 = w.record_pending_change(a, &song(11), PendingChange::Upsert)?;
            // A later change of the same record replaces its row with a higher seq.
            let s3 = w.record_pending_change(a, &song(10), PendingChange::Delete)?;
            let other = w.record_pending_change(b, &song(10), PendingChange::Upsert)?;
            Ok((s1, s2, s3, other))
        })
        .expect("record");
    assert!(
        seqs.0 < seqs.1 && seqs.1 < seqs.2 && seqs.2 < seqs.3,
        "{seqs:?}"
    );

    let rows = store.read(|r| r.list_pending_changes(a)).expect("list");
    let summary: Vec<_> = rows.iter().map(|r| (r.record.clone(), r.change)).collect();
    assert_eq!(
        summary,
        vec![
            (song(11), PendingChange::Upsert),
            (song(10), PendingChange::Delete)
        ]
    );
    assert_eq!(rows[1].seq, seqs.2);
    // Band isolation.
    let rows_b = store.read(|r| r.list_pending_changes(b)).expect("list b");
    assert_eq!(rows_b.len(), 1);
    assert_eq!(rows_b[0].seq, seqs.3);
}

#[test]
fn clearing_up_to_an_exported_seq_keeps_later_changes() {
    let (_dir, store) = temp_store();
    let a: BandId = id(1);
    // The exporter saw everything up to `exported`.
    let exported = store
        .write(move |w| {
            w.record_pending_change(a, &song(10), PendingChange::Upsert)?;
            w.record_pending_change(a, &song(11), PendingChange::Upsert)
        })
        .expect("record");
    // Meanwhile song 10 is edited again and song 12 is new.
    store
        .write(move |w| {
            w.record_pending_change(a, &song(10), PendingChange::Upsert)?;
            w.record_pending_change(a, &song(12), PendingChange::Upsert)
        })
        .expect("record");
    let removed = store
        .write(move |w| w.clear_pending_changes(a, exported))
        .expect("clear");
    assert_eq!(removed, 1, "only song 11 was exported in its latest state");
    let left: Vec<_> = store
        .read(|r| r.list_pending_changes(a))
        .expect("list")
        .into_iter()
        .map(|r| r.record)
        .collect();
    assert_eq!(left, vec![song(10), song(12)]);

    // Seqs are never reused, even after everything was cleared.
    let last = store
        .write(move |w| w.clear_pending_changes(a, i64::MAX))
        .expect("clear all");
    assert_eq!(last, 2);
    let again = store
        .write(move |w| w.record_pending_change(a, &song(13), PendingChange::Upsert))
        .expect("record");
    assert!(again > exported + 2, "{again}");
}

#[test]
fn device_local_records_are_never_pending() {
    let (_dir, store) = temp_store();
    let a: BandId = id(1);
    let err = store
        .write(move |w| {
            w.record_pending_change(
                a,
                &RecordRef::new(RecordType::PageDraft, "x"),
                PendingChange::Upsert,
            )
        })
        .expect_err("device-local");
    assert!(matches!(err, StoreError::Codec { .. }), "{err}");
    assert!(
        store
            .read(|r| r.list_pending_changes(a))
            .expect("list")
            .is_empty()
    );
}

#[test]
fn undo_entries_are_listed_newest_first_and_pruned_except_trash() {
    let (_dir, store) = temp_store();
    let (a, b): (BandId, BandId) = (id(1), id(2));
    let seqs = store
        .write(move |w| {
            let mut seqs = Vec::new();
            seqs.push(w.push_undo(a, &entry("delete_song", true))?);
            for i in 0..5 {
                seqs.push(w.push_undo(a, &entry(&format!("update_song_{i}"), false))?);
            }
            w.push_undo(b, &entry("update_song", false))?;
            Ok(seqs)
        })
        .expect("push");

    let all = store.read(|r| r.list_undo(a, false, 100)).expect("list");
    assert_eq!(all.len(), 6);
    assert_eq!(all[0].seq, seqs[5]);
    assert_eq!(all[0].record.action, "update_song_4");
    assert_eq!(all[5].record, entry("delete_song", true));
    assert_eq!(
        store
            .read(|r| r.list_undo(a, false, 2))
            .expect("limit")
            .len(),
        2
    );
    let trash = store.read(|r| r.list_undo(a, true, 100)).expect("trash");
    assert_eq!(trash.len(), 1);
    assert!(trash[0].record.trash);

    // Keep the newest 2 non-trash entries; the trash entry stays; band b untouched.
    let removed = store.write(move |w| w.prune_undo(a, 2)).expect("prune");
    assert_eq!(removed, 3);
    let left: Vec<i64> = store
        .read(|r| r.list_undo(a, false, 100))
        .expect("list")
        .iter()
        .map(|e| e.seq)
        .collect();
    assert_eq!(left, vec![seqs[5], seqs[4], seqs[0]]);
    assert_eq!(
        store.read(|r| r.list_undo(b, false, 100)).expect("b").len(),
        1
    );

    // Get and remove are band-scoped.
    let first = seqs[0];
    assert!(store.read(|r| r.get_undo(b, first)).expect("get").is_none());
    let err = store
        .write(move |w| w.remove_undo(b, first))
        .expect_err("other band");
    assert!(matches!(err, StoreError::NotFound(_)), "{err}");
    store
        .write(move |w| w.remove_undo(a, first))
        .expect("remove");
    assert!(store.read(|r| r.get_undo(a, first)).expect("get").is_none());
}

#[test]
fn undo_payloads_must_be_json() {
    let (_dir, store) = temp_store();
    let a: BandId = id(1);
    let mut bad = entry("update_song", false);
    bad.before = "not json".into();
    let err = store
        .write(move |w| w.push_undo(a, &bad))
        .expect_err("invalid JSON");
    assert!(matches!(err, StoreError::Sqlite(_)), "{err}");
    assert!(
        store
            .read(|r| r.list_undo(a, false, 10))
            .expect("list")
            .is_empty()
    );
}
