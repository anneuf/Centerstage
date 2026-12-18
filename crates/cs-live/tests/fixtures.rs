//! Plans built from `cs-fixture-gen` shows (small, medium) are walked page by page, including
//! the landmarks: boundary song, repeated song, empty arrangement and (added to a show) the
//! empty set.

use cs_domain::id::ShowSetEntryId;
use cs_domain::show::{Show, ShowSetEntry};
use cs_fixture_gen::{Profile, Spec, generate};
use cs_live::{Action, CommandId, LiveEngine, NavigationPlan, Outcome, SessionId, View};
use uuid::Uuid;

/// Walks a plan with NEXT PAGE from the start; returns the views of all pages.
fn walk(plan: NavigationPlan) -> Vec<View> {
    let total = plan.total_pages();
    let mut e = LiveEngine::new(SessionId(Uuid::from_u128(1)));
    e.load(plan).expect("load");
    let mut id = 0u128;
    let mut views = Vec::new();
    loop {
        id += 1;
        let c = e.local_command(CommandId(Uuid::from_u128(id)), Action::NextPage);
        let accepted = matches!(e.apply(&c).outcome, Outcome::Accepted { .. });
        if !accepted {
            break;
        }
        views.push(e.view().expect("view"));
    }
    // The first NEXT starts the show on page 1 (no move); every further NEXT moves one page.
    assert_eq!(views.len() as u64, total);
    let first = &views[0].position;
    assert_eq!((first.set_index, first.entry_index, first.page), (0, 0, 1));
    let last = views.last().expect("pages");
    assert!(last.next.is_none());
    assert_eq!(last.page, last.page_count);
    views
}

#[test]
fn fixture_shows_are_walked_completely() {
    for profile in [Profile::Small, Profile::Medium] {
        let fixture = generate(&Spec { seed: 1, profile }).expect("generate");
        for band in &fixture.bands {
            let lib = &band.data.library;
            let lm = &band.landmarks;
            let mut saw_boundary = false;
            let mut saw_repeat = 0;
            let mut saw_empty_arrangement = false;
            assert!(!lib.shows.is_empty());
            for show in &lib.shows {
                let plan =
                    NavigationPlan::from_show(show, &lib.sets, &lib.songs, &lib.arrangements)
                        .expect("plan");
                let views = walk(plan);
                for w in views.windows(2) {
                    let (a, b) = (&w[0], &w[1]);
                    let song = |v: &View| v.entry.as_ref().map(|e| e.song_id);
                    if b.position.set_index != a.position.set_index {
                        assert_eq!(a.page, a.page_count, "{profile}: set left early");
                        assert_eq!(b.page, 1);
                        if song(a) == lm.boundary_song && song(b) == lm.boundary_song {
                            saw_boundary = true;
                        }
                    }
                }
                for v in &views {
                    if v.page == 1 && v.entry.as_ref().map(|e| e.song_id) == lm.repeated_song {
                        saw_repeat += 1;
                    }
                    if v.entry.as_ref().is_some_and(|e| e.page_count == 0) {
                        assert!(v.empty_page && v.page_count == 1);
                        saw_empty_arrangement = true;
                    }
                }
            }
            if lm.boundary_song.is_some() {
                assert!(saw_boundary, "{profile}: boundary song not crossed");
            }
            if lm.repeated_song.is_some() {
                assert!(
                    saw_repeat >= 2,
                    "{profile}: repeated song seen {saw_repeat}x"
                );
            }
            // Empty arrangements are only checked if a set uses one.
            let used = lib.sets.iter().flat_map(|s| &s.entries).any(|e| {
                let a = e.arrangement_id.or_else(|| {
                    lib.songs
                        .iter()
                        .find(|s| s.id == e.song_id)
                        .map(|s| s.default_arrangement_id)
                });
                a.is_some_and(|a| lm.empty_arrangements.contains(&a))
            });
            if used {
                assert!(
                    saw_empty_arrangement,
                    "{profile}: empty arrangement not shown"
                );
            }

            // Synthetic variant of the first show: the empty set (in no show) inserted as set
            // 2, and the first entry pointed at an empty arrangement. Both must be walked as
            // exactly one empty page each.
            let mut show: Show = lib.shows[0].clone();
            let mut sets = lib.sets.clone();
            let mut expect_placeholders = 0;
            if let Some(empty) = lm.empty_set {
                show.sets.insert(
                    1.min(show.sets.len()),
                    ShowSetEntry {
                        id: ShowSetEntryId::from_uuid(Uuid::from_u128(0xe5e7)),
                        set_id: empty,
                        label: None,
                    },
                );
                expect_placeholders = 1;
            }
            let empty_arrangement = lm
                .empty_arrangements
                .first()
                .and_then(|a| lib.arrangements.iter().find(|x| x.id == *a));
            if let Some(a) = empty_arrangement {
                let set = sets
                    .iter_mut()
                    .find(|s| s.id == show.sets[0].set_id)
                    .expect("set");
                set.entries[0].song_id = a.song_id;
                set.entries[0].arrangement_id = Some(a.id);
            }
            let plan = NavigationPlan::from_show(&show, &sets, &lib.songs, &lib.arrangements)
                .expect("plan");
            let views = walk(plan);
            let placeholders: Vec<_> = views.iter().filter(|v| v.entry.is_none()).collect();
            assert_eq!(placeholders.len(), expect_placeholders, "{profile}");
            for p in &placeholders {
                assert!(p.empty_page && p.page_count == 1);
                assert!(!p.set_label.is_empty(), "set name used as label");
            }
            let empties = views
                .iter()
                .filter(|v| v.entry.as_ref().is_some_and(|e| e.page_count == 0))
                .count();
            if empty_arrangement.is_some() {
                assert!(empties >= 1, "{profile}: empty arrangement not shown");
                assert_eq!(views[0].entry.as_ref().map(|e| e.page_count), Some(0));
                assert!(views[0].empty_page);
            }
            println!(
                "{profile}: placeholders {} empty arrangements {empties} boundary {saw_boundary} repeated {saw_repeat} empty arrangement in a real show {saw_empty_arrangement}",
                placeholders.len()
            );
        }
    }
}
