//! Schema v9 (M4.6): device-local "Review changes" state per band.

mod common;

use common::temp_store;
use cs_domain::id::BandId;
use cs_store::DeletionDecision;

fn band(n: u128) -> BandId {
    BandId::from_uuid(uuid::Uuid::from_u128(n))
}

fn id(c: char) -> String {
    std::iter::repeat_n(c, 64).collect()
}

#[test]
fn review_items_are_replaced_and_resolved_once() {
    let (_dir, store) = temp_store();
    let (a, b) = (band(1), band(2));
    let (x, y, z) = (id('a'), id('b'), id('c'));
    let present = vec![
        (x.clone(), "{\"n\":1}".to_owned()),
        (y.clone(), "{}".to_owned()),
    ];
    store
        .write(move |w| w.replace_review_items(a, &present))
        .expect("replace");
    let other = vec![(z.clone(), "{}".to_owned())];
    store
        .write(move |w| w.replace_review_items(b, &other))
        .expect("other band");
    let rows = store.read(|r| r.list_review_items(a)).expect("list");
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.resolution.is_none()));

    // Resolving is one-shot.
    let xi = x.clone();
    assert!(
        store
            .write(move |w| w.resolve_review_item(a, &xi, "keep_mine"))
            .expect("resolve")
    );
    let xi = x.clone();
    assert!(
        !store
            .write(move |w| w.resolve_review_item(a, &xi, "keep_theirs"))
            .expect("again")
    );
    let row = store
        .read(|r| r.get_review_item(a, &x))
        .expect("get")
        .expect("row");
    assert_eq!(row.resolution.as_deref(), Some("keep_mine"));
    assert!(row.resolved_at_ms.is_some());

    // A refresh keeps the resolution of present rows and drops the others.
    let present = vec![(x.clone(), "{\"n\":2}".to_owned())];
    let removed = store
        .write(move |w| w.replace_review_items(a, &present))
        .expect("refresh");
    assert_eq!(removed, 1);
    let rows = store.read(|r| r.list_review_items(a)).expect("list");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].resolution.as_deref(), Some("keep_mine"));
    assert_eq!(rows[0].item, "{\"n\":1}", "existing rows are not rewritten");
    assert_eq!(store.read(|r| r.list_review_items(b)).expect("b").len(), 1);

    // Bad IDs and bad JSON are refused.
    assert!(
        store
            .write(move |w| w.replace_review_items(a, &[("xyz".into(), "{}".into())]))
            .is_err()
    );
    let yi = y.clone();
    assert!(
        store
            .write(move |w| w.replace_review_items(a, &[(yi, "not json".into())]))
            .is_err()
    );
}

#[test]
fn deletion_reviews_keep_the_decision_for_the_same_stop_only() {
    let (_dir, store) = temp_store();
    let a = band(1);
    assert!(
        store
            .read(|r| r.get_deletion_review(a))
            .expect("read")
            .is_none()
    );
    store
        .write(move |w| w.put_deletion_review(a, "r1", "{}"))
        .expect("put");
    assert!(
        !store
            .write(move |w| w.decide_deletion_review(a, "other", DeletionDecision::Apply))
            .expect("wrong id")
    );
    assert!(
        store
            .write(move |w| w.decide_deletion_review(a, "r1", DeletionDecision::Keep))
            .expect("decide")
    );
    // The same stop again keeps the decision.
    store
        .write(move |w| w.put_deletion_review(a, "r1", "{\"x\":1}"))
        .expect("same");
    let row = store
        .read(|r| r.get_deletion_review(a))
        .expect("read")
        .expect("row");
    assert_eq!(row.decision, Some(DeletionDecision::Keep));
    assert_eq!(row.review, "{\"x\":1}");
    // Another stop replaces it, undecided.
    store
        .write(move |w| w.put_deletion_review(a, "r2", "{}"))
        .expect("other");
    let row = store
        .read(|r| r.get_deletion_review(a))
        .expect("read")
        .expect("row");
    assert_eq!(row.review_id, "r2");
    assert_eq!(row.decision, None);
    assert!(
        store
            .write(move |w| w.delete_deletion_review(a))
            .expect("delete")
    );
    assert!(
        !store
            .write(move |w| w.delete_deletion_review(a))
            .expect("again")
    );
}
