//! Mass deletion guard over pages and arrangements (M4.8 L6).

mod common;

use cs_sync::DeletionGuard;

use common::fixture_data;

#[test]
fn removing_parts_while_their_parents_stay_trips_the_guard() {
    let before = fixture_data().library;
    assert!(before.pages.len() >= 2 && before.arrangements.len() >= 2);
    // Thresholds that a single removed record does not reach: more than 1, or 100 %.
    let g = DeletionGuard {
        max_items: 1,
        max_percent: 100,
        min_items_for_percent: 1,
    };
    assert!(!g.trips_between(&before, &before));

    // Every page gone, every arrangement and song kept: "emptied" library.
    let mut after = before.clone();
    after.pages.clear();
    assert!(g.trips_between(&before, &after), "pages count");

    // Every arrangement gone (and their pages), songs kept.
    let mut after = before.clone();
    after.arrangements.clear();
    after.pages.clear();
    assert!(g.trips_between(&before, &after), "arrangements count");

    // One page: below the thresholds.
    let mut after = before.clone();
    after.pages.remove(0);
    assert!(!g.trips_between(&before, &after));

    // The default guard: more than 25 % of the pages.
    let d = DeletionGuard::default();
    let mut after = before.clone();
    let keep = before.pages.len() / 2;
    after.pages.truncate(keep);
    assert_eq!(
        d.trips_between(&before, &after),
        before.pages.len() - keep >= 3,
        "50 % of {} pages",
        before.pages.len()
    );
}

#[test]
fn parts_of_a_removed_song_do_not_count() {
    let before = fixture_data().library;
    let song = before
        .songs
        .iter()
        .max_by_key(|s| {
            let arrs: Vec<_> = before
                .arrangements
                .iter()
                .filter(|a| a.song_id == s.id)
                .map(|a| a.id)
                .collect();
            before
                .pages
                .iter()
                .filter(|p| arrs.contains(&p.arrangement_id))
                .count()
        })
        .expect("a song")
        .id;
    let mut after = before.clone();
    after.songs.retain(|s| s.id != song);
    let gone: Vec<_> = after
        .arrangements
        .iter()
        .filter(|a| a.song_id == song)
        .map(|a| a.id)
        .collect();
    after.arrangements.retain(|a| a.song_id != song);
    after.pages.retain(|p| !gone.contains(&p.arrangement_id));
    let g = DeletionGuard {
        max_items: 1,
        max_percent: 100,
        min_items_for_percent: 1,
    };
    assert!(
        !g.trips_between(&before, &after),
        "one song with its arrangements and pages is not a mass deletion"
    );
}
