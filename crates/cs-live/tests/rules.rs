//! ADR-0006 navigation rules (incl. amendment 2026-11-30) and ADR-0012 command checks.

mod common;

use common::{Driver, SESSION, entry_id, plan};
use cs_live::{
    Action, Command, CommandId, LiveEngine, NavigationPlan, Outcome, Phase, PlanError, PlanSet,
    Reason, RestoreError, SessionId, WrongPhase,
};
use uuid::Uuid;

use Action::{NextPage, NextSong, PrevPage, PrevSong};

fn rejected(d: &mut Driver, a: Action) -> Reason {
    let before = (d.engine.revision(), d.engine.position(), d.engine.phase());
    match d.act(a).outcome {
        Outcome::Rejected { reason, revision } => {
            assert_eq!(revision, before.0);
            assert_eq!(
                (d.engine.revision(), d.engine.position(), d.engine.phase()),
                before,
                "a rejected command must not change the state"
            );
            reason
        }
        o @ Outcome::Accepted { .. } => panic!("expected rejection of {a:?}, got {o:?}"),
    }
}

fn goto(s: usize, e: usize, page: u32) -> Action {
    Action::Goto {
        set_index: s as u32,
        entry_id: Some(entry_id(s, e)),
        page,
    }
}

// ----- load / start -----

#[test]
fn load_prepares_on_first_page_and_first_next_starts_without_moving() {
    let mut d = Driver::prepared(&[&[3, 2]]);
    assert_eq!(d.engine.phase(), Phase::Prepared);
    assert_eq!(d.engine.revision(), 1);
    assert_eq!(d.at(), (0, 0, 1));
    assert_eq!(
        d.act(NextPage).outcome,
        Outcome::Accepted {
            revision: 2,
            changed: true
        }
    );
    assert_eq!(d.engine.phase(), Phase::Live);
    assert_eq!(d.at(), (0, 0, 1));
    assert!(d.ok(NextPage));
    assert_eq!(d.at(), (0, 0, 2));
}

#[test]
fn prepared_rejects_other_navigation_but_start_set_and_goto_start() {
    let mut d = Driver::prepared(&[&[3], &[2]]);
    for a in [
        PrevPage,
        NextSong,
        PrevSong,
        Action::Pause,
        Action::Resume,
        Action::EndShow,
    ] {
        assert_eq!(rejected(&mut d, a), Reason::Invalid, "{a:?}");
    }
    assert_eq!(
        rejected(&mut d, Action::Blackout { on: true }),
        Reason::Invalid
    );
    assert!(d.ok(Action::StartSet { set_index: 1 }));
    assert_eq!((d.engine.phase(), d.at()), (Phase::Live, (1, 0, 1)));

    let mut d = Driver::prepared(&[&[3], &[2]]);
    assert!(d.ok(goto(0, 0, 3)));
    assert_eq!((d.engine.phase(), d.at()), (Phase::Live, (0, 0, 3)));
}

#[test]
fn idle_rejects_everything_and_load_unload_follow_the_diagram() {
    let mut e = LiveEngine::new(SESSION);
    let cmd = e.local_command(CommandId(Uuid::from_u128(1)), NextPage);
    assert_eq!(
        e.apply(&cmd).outcome,
        Outcome::Rejected {
            reason: Reason::Invalid,
            revision: 0
        }
    );
    assert!(e.view().is_none());
    assert_eq!(e.unload(), Err(WrongPhase(Phase::Idle)));
    assert_eq!(e.load(plan(&[&[1]])), Ok(1));
    assert_eq!(e.load(plan(&[&[1]])), Err(WrongPhase(Phase::Prepared)));
    assert_eq!(e.unload(), Ok(2));
    assert_eq!(e.phase(), Phase::Idle);
    assert_eq!(e.position(), None);
}

#[test]
fn ended_allows_load_and_unload() {
    let mut d = Driver::live(&[&[1]]);
    assert_eq!(d.engine.load(plan(&[&[1]])), Err(WrongPhase(Phase::Live)));
    assert!(d.ok(Action::EndShow));
    assert!(d.engine.load(plan(&[&[2]])).is_ok());
    assert_eq!((d.engine.phase(), d.at()), (Phase::Prepared, (0, 0, 1)));
}

// ----- page navigation -----

#[test]
fn next_page_walks_pages_songs_and_sets_without_break() {
    let mut d = Driver::live(&[&[2, 1], &[1]]);
    let mut seen = vec![d.at()];
    while d.ok(NextPage) {
        seen.push(d.at());
    }
    assert_eq!(seen, [(0, 0, 1), (0, 0, 2), (0, 1, 1), (1, 0, 1)]);
}

#[test]
fn next_page_on_last_page_of_show_stays_with_boundary() {
    let mut d = Driver::live(&[&[1], &[2]]);
    assert!(d.ok(goto(1, 0, 2)));
    assert_eq!(rejected(&mut d, NextPage), Reason::Boundary);
    assert_eq!(d.at(), (1, 0, 2));
}

#[test]
fn prev_page_on_page_one_goes_to_last_page_of_previous_song_across_sets() {
    let mut d = Driver::live(&[&[3, 2], &[4]]);
    assert!(d.ok(goto(1, 0, 1)));
    assert!(d.ok(PrevPage));
    assert_eq!(
        d.at(),
        (0, 1, 2),
        "across the set boundary to the LAST page"
    );
    assert!(d.ok(PrevPage));
    assert_eq!(d.at(), (0, 1, 1));
    assert!(d.ok(PrevPage));
    assert_eq!(d.at(), (0, 0, 3));
}

#[test]
fn prev_page_on_first_page_of_show_stays_with_boundary() {
    let mut d = Driver::live(&[&[2]]);
    assert_eq!(rejected(&mut d, PrevPage), Reason::Boundary);
    assert_eq!(d.at(), (0, 0, 1));
}

// ----- song navigation (long press) -----

#[test]
fn next_song_goes_to_page_one_of_next_song_across_sets_and_stays_on_last_song() {
    let mut d = Driver::live(&[&[3, 2], &[4, 2]]);
    assert!(d.ok(goto(0, 0, 2)));
    assert!(d.ok(NextSong));
    assert_eq!(d.at(), (0, 1, 1));
    assert!(d.ok(NextSong));
    assert_eq!(d.at(), (1, 0, 1));
    assert!(d.ok(NextSong));
    assert_eq!(d.at(), (1, 1, 1));
    assert!(d.ok(NextPage));
    assert_eq!(
        rejected(&mut d, NextSong),
        Reason::Boundary,
        "last song, page 2"
    );
    assert_eq!(d.at(), (1, 1, 2));
}

#[test]
fn prev_song_rules() {
    let mut d = Driver::live(&[&[3, 2], &[4]]);
    // page > 1 → page 1 of the current song.
    assert!(d.ok(goto(1, 0, 3)));
    assert!(d.ok(PrevSong));
    assert_eq!(d.at(), (1, 0, 1));
    // page 1 → page 1 of the previous song, across sets.
    assert!(d.ok(PrevSong));
    assert_eq!(d.at(), (0, 1, 1));
    assert!(d.ok(PrevSong));
    assert_eq!(d.at(), (0, 0, 1));
    // first song, page 1 → stays.
    assert_eq!(rejected(&mut d, PrevSong), Reason::Boundary);
    // first song, page 2 → page 1.
    assert!(d.ok(NextPage));
    assert!(d.ok(PrevSong));
    assert_eq!(d.at(), (0, 0, 1));
}

// ----- amendment: empty arrangement / empty set -----

#[test]
fn empty_arrangement_is_one_empty_page_never_skipped() {
    let mut d = Driver::live(&[&[1, 0, 1]]);
    assert!(d.ok(NextPage));
    assert_eq!(d.at(), (0, 1, 1));
    let v = d.engine.view().expect("view");
    assert!(v.empty_page);
    assert_eq!(v.page_count, 1);
    assert_eq!(v.entry.expect("entry").page_count, 0);
    assert!(d.ok(NextPage));
    assert_eq!(d.at(), (0, 2, 1));
    assert!(d.ok(PrevPage));
    assert_eq!(d.at(), (0, 1, 1));
    assert!(d.ok(PrevSong));
    assert!(d.ok(NextSong));
    assert_eq!(d.at(), (0, 1, 1));
}

#[test]
fn empty_set_is_one_empty_page_with_the_set_label() {
    let mut d = Driver::live(&[&[1], &[], &[2]]);
    assert!(d.ok(NextPage));
    let p = d.engine.position().expect("pos");
    assert_eq!(
        (p.set_index, p.entry_index, p.entry_id, p.page),
        (1, 0, None, 1)
    );
    let v = d.engine.view().expect("view");
    assert_eq!(v.set_label, "Set 2");
    assert_eq!((v.entry_count, v.page_count), (0, 1));
    assert!(v.entry.is_none() && v.empty_page);
    assert!(d.ok(NextPage));
    assert_eq!(d.at(), (2, 0, 1));
    assert!(d.ok(PrevPage));
    assert_eq!(d.at(), (1, 0, 1));
    assert!(d.ok(PrevSong));
    assert_eq!(d.at(), (0, 0, 1));
    assert!(d.ok(NextSong));
    assert_eq!(d.at(), (1, 0, 1), "long press does not skip the empty set");
    // GO TO the placeholder uses entry_id None.
    assert!(d.ok(goto(2, 0, 2)));
    assert!(d.ok(Action::Goto {
        set_index: 1,
        entry_id: None,
        page: 1
    }));
    assert_eq!(d.at(), (1, 0, 1));
}

#[test]
fn show_without_sets_is_one_empty_page() {
    let p = NavigationPlan::new(vec![]).expect("plan");
    assert_eq!(p.set_count(), 1);
    assert_eq!(p.total_pages(), 1);
    let mut d = Driver::live(&[]);
    assert_eq!(rejected(&mut d, NextPage), Reason::Boundary);
    assert_eq!(rejected(&mut d, PrevPage), Reason::Boundary);
}

#[test]
fn only_empty_content_still_navigates() {
    let mut d = Driver::live(&[&[], &[0], &[]]);
    let mut n = 1;
    while d.ok(NextPage) {
        n += 1;
    }
    assert_eq!(n, 3);
}

// ----- goto / start set -----

#[test]
fn goto_validates_target_and_is_idempotent() {
    let mut d = Driver::live(&[&[2], &[3]]);
    assert!(d.ok(goto(1, 0, 3)));
    assert_eq!(d.at(), (1, 0, 3));
    let r = d.engine.revision();
    assert_eq!(
        d.act(goto(1, 0, 3)).outcome,
        Outcome::Accepted {
            revision: r,
            changed: false
        }
    );
    for bad in [
        goto(1, 0, 0),
        goto(1, 0, 4),
        goto(2, 0, 1),
        // entry of set 0 addressed in set 1
        Action::Goto {
            set_index: 1,
            entry_id: Some(entry_id(0, 0)),
            page: 1,
        },
        // placeholder only exists in an empty set
        Action::Goto {
            set_index: 1,
            entry_id: None,
            page: 1,
        },
        Action::StartSet { set_index: 2 },
    ] {
        assert_eq!(rejected(&mut d, bad), Reason::Invalid, "{bad:?}");
    }
    assert!(d.ok(Action::StartSet { set_index: 0 }));
    assert_eq!(d.at(), (0, 0, 1));
}

#[test]
fn repeated_set_occurrences_are_distinguished_by_set_index() {
    // The same set twice: identical entry IDs in both occurrences.
    let set = PlanSet {
        label: "Encore".into(),
        entries: plan(&[&[2]]).sets()[0].entries.clone(),
    };
    let p = NavigationPlan::new(vec![set.clone(), set]).expect("plan");
    let mut e = LiveEngine::new(SESSION);
    e.load(p).expect("load");
    let g = |s| Action::Goto {
        set_index: s,
        entry_id: Some(entry_id(0, 0)),
        page: 2,
    };
    let c = e.local_command(CommandId(Uuid::from_u128(1)), g(1));
    assert!(matches!(e.apply(&c).outcome, Outcome::Accepted { .. }));
    assert_eq!(e.position().expect("pos").set_index, 1);
}

#[test]
fn plan_rejects_duplicate_entry_ids_within_a_set_also_when_deserialized() {
    let mut sets = plan(&[&[1, 1]]).sets().to_vec();
    sets[0].entries[1].entry_id = sets[0].entries[0].entry_id;
    assert!(matches!(
        NavigationPlan::new(sets.clone()),
        Err(PlanError::DuplicateEntryId { set_index: 0, .. })
    ));
    let json = serde_json::to_string(&sets).expect("json");
    assert!(serde_json::from_str::<NavigationPlan>(&json).is_err());
    let ok = plan(&[&[1], &[]]);
    let back: NavigationPlan =
        serde_json::from_str(&serde_json::to_string(&ok).expect("json")).expect("parse");
    assert_eq!(back, ok);
}

// ----- pause / resume / end / blackout -----

#[test]
fn pause_ignores_next_prev_keeps_position_and_allows_goto() {
    let mut d = Driver::live(&[&[3], &[2]]);
    assert!(d.ok(NextPage));
    assert!(d.ok(Action::Pause));
    assert_eq!(d.engine.phase(), Phase::Paused);
    for a in [NextPage, PrevPage, NextSong, PrevSong] {
        assert_eq!(rejected(&mut d, a), Reason::Invalid, "{a:?}");
    }
    let r = d.engine.revision();
    assert_eq!(
        d.act(Action::Pause).outcome,
        Outcome::Accepted {
            revision: r,
            changed: false
        }
    );
    assert!(d.ok(Action::StartSet { set_index: 1 }));
    assert_eq!((d.engine.phase(), d.at()), (Phase::Paused, (1, 0, 1)));
    assert!(d.ok(Action::Resume));
    assert_eq!((d.engine.phase(), d.at()), (Phase::Live, (1, 0, 1)));
    assert_eq!(
        d.act(Action::Resume).outcome,
        Outcome::Accepted {
            revision: r + 2,
            changed: false
        }
    );
}

#[test]
fn end_show_only_by_explicit_action_from_live_or_paused() {
    let mut d = Driver::live(&[&[1]]);
    assert_eq!(rejected(&mut d, NextPage), Reason::Boundary);
    assert_eq!(
        d.engine.phase(),
        Phase::Live,
        "navigating past the end never ends"
    );
    assert!(d.ok(Action::Pause));
    // Owner decision 2026-11-30: END SHOW also works while paused.
    assert!(d.ok(Action::EndShow));
    assert_eq!(d.engine.phase(), Phase::Ended);
    for a in [
        NextPage,
        PrevPage,
        Action::Resume,
        Action::Pause,
        goto(0, 0, 1),
    ] {
        assert_eq!(rejected(&mut d, a), Reason::Invalid, "{a:?}");
    }
    let r = d.engine.revision();
    assert_eq!(
        d.act(Action::EndShow).outcome,
        Outcome::Accepted {
            revision: r,
            changed: false
        }
    );
}

#[test]
fn blackout_freezes_navigation_keeps_position_and_is_orthogonal() {
    let mut d = Driver::live(&[&[3]]);
    assert!(d.ok(NextPage));
    assert!(d.ok(Action::Blackout { on: true }));
    assert!(d.engine.state().blackout);
    // Direct jumps stay blocked during blackout.
    for a in [goto(0, 0, 3), Action::StartSet { set_index: 0 }] {
        assert_eq!(rejected(&mut d, a), Reason::Invalid, "{a:?}");
    }
    // Owner decision 2026-11-30: any pedal action only lifts the blackout, never moves.
    for a in [NextPage, PrevPage, NextSong, PrevSong] {
        assert!(d.ok(a), "{a:?}");
        assert!(!d.engine.state().blackout, "{a:?} must lift blackout");
        assert_eq!(d.at(), (0, 0, 2), "{a:?} must not move");
        assert!(d.ok(Action::Blackout { on: true }));
    }
    assert!(d.ok(Action::Pause));
    assert!(d.engine.state().blackout);
    let r = d.engine.revision();
    assert_eq!(
        d.act(Action::Blackout { on: true }).outcome,
        Outcome::Accepted {
            revision: r,
            changed: false
        }
    );
    assert!(d.ok(Action::Resume));
    assert!(d.ok(Action::EndShow));
    assert!(
        d.ok(Action::Blackout { on: false }),
        "blackout can always be lifted"
    );
    assert_eq!(
        rejected(&mut d, Action::Blackout { on: true }),
        Reason::Invalid
    );
    assert_eq!(d.at(), (0, 0, 2));
}

// ----- ADR-0012 checks -----

#[test]
fn session_mismatch_and_stale_are_rejected_without_effect() {
    let mut d = Driver::live(&[&[3]]);
    let id = d.fresh_id();
    let mut c = d.engine.local_command(id, NextPage);
    c.session_id = SessionId(Uuid::from_u128(77));
    assert_eq!(
        d.engine.apply(&c).outcome,
        Outcome::Rejected {
            reason: Reason::SessionMismatch,
            revision: 2
        }
    );
    let id = d.fresh_id();
    let mut c = d.engine.local_command(id, NextPage);
    c.expected_revision = 1;
    assert_eq!(
        d.engine.apply(&c).outcome,
        Outcome::Rejected {
            reason: Reason::Stale,
            revision: 2
        }
    );
    assert_eq!(d.at(), (0, 0, 1));
}

#[test]
fn two_next_commands_on_the_same_revision_advance_once() {
    let mut d = Driver::live(&[&[3]]);
    let (a, b) = (d.fresh_id(), d.fresh_id());
    let ca = d.engine.local_command(a, NextPage);
    let cb = d.engine.local_command(b, NextPage);
    assert!(matches!(
        d.engine.apply(&ca).outcome,
        Outcome::Accepted { .. }
    ));
    assert!(matches!(
        d.engine.apply(&cb).outcome,
        Outcome::Rejected {
            reason: Reason::Stale,
            ..
        }
    ));
    assert_eq!(d.at(), (0, 0, 2));
}

#[test]
fn duplicate_returns_original_outcome_and_never_executes_again() {
    let mut d = Driver::live(&[&[5]]);
    let id = d.fresh_id();
    let c = d.engine.local_command(id, NextPage);
    let first = d.engine.apply(&c);
    assert!(!first.duplicate);
    let again = d.engine.apply(&c);
    assert!(again.duplicate);
    assert_eq!(again.outcome, first.outcome);
    // Even re-sent with the now-current revision, it does not execute.
    let mut c2 = c;
    c2.expected_revision = d.engine.revision();
    assert_eq!(d.engine.apply(&c2).outcome, first.outcome);
    assert_eq!(d.at(), (0, 0, 2));
    // A rejected command is remembered as rejected.
    let id = d.fresh_id();
    let mut stale = d.engine.local_command(id, NextPage);
    stale.expected_revision = 0;
    let r1 = d.engine.apply(&stale);
    stale.expected_revision = d.engine.revision();
    let r2 = d.engine.apply(&stale);
    assert!(r2.duplicate);
    assert_eq!(r1.outcome, r2.outcome);
    assert_eq!(d.at(), (0, 0, 2));
}

#[test]
fn dedup_memory_is_bounded_and_evicts_oldest() {
    let mut d = Driver::live(&[&[2]]);
    let first = d.fresh_id();
    let c = d.engine.local_command(first, PrevPage);
    assert!(!d.engine.apply(&c).duplicate);
    for _ in 0..cs_live::DEDUP_CAPACITY - 1 {
        d.act(PrevPage);
    }
    assert!(d.engine.apply(&c).duplicate, "still inside the window");
    d.act(PrevPage);
    assert!(
        !d.engine.apply(&c).duplicate,
        "evicted after DEDUP_CAPACITY newer ids"
    );
}

#[test]
fn command_wire_format_matches_live_protocol() {
    let c = Command {
        command_id: CommandId(Uuid::from_u128(1)),
        session_id: SESSION,
        expected_revision: 7,
        action: Action::Goto {
            set_index: 1,
            entry_id: Some(entry_id(1, 0)),
            page: 2,
        },
    };
    let v = serde_json::to_value(c).expect("json");
    assert_eq!(v["action"], "goto");
    assert_eq!(v["args"]["page"], 2);
    assert_eq!(v["expected_revision"], 7);
    let back: Command = serde_json::from_value(v).expect("parse");
    assert_eq!(back, c);
    let next: Command = serde_json::from_str(
        r#"{"command_id":"00000000-0000-0000-0000-000000000001",
            "session_id":"00000000-0000-0000-0000-000000005e55",
            "expected_revision":3,"action":"next_page"}"#,
    )
    .expect("parse");
    assert_eq!(next.action, NextPage);
    let o = serde_json::to_value(Outcome::Rejected {
        reason: Reason::Boundary,
        revision: 3,
    })
    .expect("json");
    assert_eq!(o["status"], "rejected");
    assert_eq!(o["reason"], "boundary");
}

// ----- view -----

#[test]
fn view_reports_next_song_across_sets_and_none_only_at_show_end() {
    let mut d = Driver::live(&[&[1, 2], &[], &[1]]);
    let v = d.engine.view().expect("view");
    assert_eq!(
        (v.entry_index, v.entry_count, v.page, v.page_count),
        (0, 2, 1, 2 - 1)
    );
    let n = v.next.expect("next");
    assert_eq!((n.set_index, n.crosses_set), (0, false));
    assert!(d.ok(NextSong));
    let n = d.engine.view().expect("view").next.expect("next");
    assert_eq!(
        (n.set_index, n.set_label.as_str(), n.crosses_set),
        (1, "Set 2", true)
    );
    assert!(
        n.entry.is_none(),
        "the next slot is the empty set placeholder"
    );
    assert!(d.ok(NextSong));
    let n = d.engine.view().expect("view").next.expect("next");
    assert_eq!(
        (n.set_index, n.entry.expect("entry").entry_id),
        (2, entry_id(2, 0))
    );
    assert!(d.ok(NextSong));
    assert!(d.engine.view().expect("view").next.is_none());
}

// ----- persistence / restore -----

fn persist(e: &LiveEngine) -> cs_live::LiveState {
    serde_json::from_str(&serde_json::to_string(e.state()).expect("json")).expect("parse")
}

#[test]
fn restore_with_same_plan_changes_nothing_and_never_advances() {
    let mut d = Driver::live(&[&[3], &[2]]);
    assert!(d.ok(NextPage));
    assert!(d.ok(Action::Pause));
    let (e, report) =
        LiveEngine::restore(persist(&d.engine), Some(plan(&[&[3], &[2]]))).expect("restore");
    assert!(!report.plan_changed && report.adjusted.is_none());
    assert_eq!(e.state(), d.engine.state());
    assert_eq!(e.phase(), Phase::Paused);
}

#[test]
fn restore_with_changed_plan_clamps_deterministically_and_reports() {
    let mut d = Driver::live(&[&[1, 5], &[2]]);
    assert!(d.ok(goto(0, 1, 5)));
    let rev = d.engine.revision();
    let state = persist(&d.engine);

    // Fewer pages: page clamped, revision +1.
    let (e, r) = LiveEngine::restore(state.clone(), Some(plan(&[&[1, 3], &[2]]))).expect("restore");
    assert!(r.plan_changed);
    let (from, to) = r.adjusted.expect("adjusted");
    assert_eq!((from.page, to.page, to.entry_index), (5, 3, 1));
    assert_eq!(e.revision(), rev + 1);
    assert_eq!(e.phase(), Phase::Live);

    // Entry moved within the set: found by ID.
    let mut sets = plan(&[&[1, 5], &[2]]).sets().to_vec();
    sets[0].entries.swap(0, 1);
    let (e, r) = LiveEngine::restore(
        state.clone(),
        Some(NavigationPlan::new(sets).expect("plan")),
    )
    .expect("restore");
    assert_eq!(r.adjusted.expect("adjusted").1.entry_index, 0);
    assert_eq!(e.position().expect("pos").page, 5);

    // Entry removed: slot index clamped; page clamped.
    let (e, _) = LiveEngine::restore(state.clone(), Some(plan(&[&[2]]))).expect("restore");
    assert_eq!(e.position().expect("pos").entry_index, 0);
    assert_eq!(e.position().expect("pos").page, 2);

    // Set gone: last page of the show.
    let mut d = Driver::live(&[&[1], &[2]]);
    assert!(d.ok(Action::StartSet { set_index: 1 }));
    let (e, _) = LiveEngine::restore(persist(&d.engine), Some(plan(&[&[1, 4]]))).expect("restore");
    let p = e.position().expect("pos");
    assert_eq!((p.set_index, p.entry_index, p.page), (0, 1, 4));

    // Same shape, different page count elsewhere: plan changed, position kept, revision +1.
    let (e, r) = LiveEngine::restore(state, Some(plan(&[&[1, 5], &[7]]))).expect("restore");
    assert!(r.plan_changed && r.adjusted.is_none());
    assert_eq!(e.revision(), rev + 1);
}

#[test]
fn restore_rejects_inconsistent_inputs() {
    let idle = LiveEngine::new(SESSION);
    assert_eq!(
        LiveEngine::restore(idle.state().clone(), Some(plan(&[&[1]]))).err(),
        Some(RestoreError::UnexpectedPlan)
    );
    assert!(LiveEngine::restore(idle.state().clone(), None).is_ok());
    let d = Driver::live(&[&[1]]);
    assert_eq!(
        LiveEngine::restore(d.engine.state().clone(), None).err(),
        Some(RestoreError::MissingPlan)
    );
    let mut s = d.engine.state().clone();
    s.position = None;
    assert_eq!(
        LiveEngine::restore(s, Some(plan(&[&[1]]))).err(),
        Some(RestoreError::Inconsistent)
    );
}

#[test]
fn dedup_memory_survives_restore() {
    let mut d = Driver::live(&[&[3]]);
    let id = d.fresh_id();
    let c = d.engine.local_command(id, NextPage);
    let first = d.engine.apply(&c);
    let (mut e, _) = LiveEngine::restore(persist(&d.engine), Some(plan(&[&[3]]))).expect("restore");
    let again = e.apply(&c);
    assert!(again.duplicate);
    assert_eq!(again.outcome, first.outcome);
    assert_eq!(e.position().expect("pos").page, 2);
}
