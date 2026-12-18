//! Property tests with a small deterministic PRNG (no proptest dependency): random plans
//! (incl. empty arrangements and empty sets) × random command sequences (incl. stale, foreign
//! session, duplicates, restore from serialized state).
//!
//! Cases: `CS_LIVE_PROPTEST_CASES` (default 3000), seed: `CS_LIVE_PROPTEST_SEED` (default 1).

mod common;

use std::collections::HashMap;

use common::{SESSION, entry_id, plan};
use cs_live::{
    Action, Command, CommandId, LiveEngine, LiveState, NavigationPlan, Outcome, Phase, Reason,
    SessionId,
};
use uuid::Uuid;

const DEFAULT_CASES: u64 = 3000;

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Uniform-enough in `0..n` (n > 0).
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn random_shape(rng: &mut Rng) -> Vec<Vec<u32>> {
    let sets = 1 + rng.below(4);
    (0..sets)
        .map(|_| {
            let entries = if rng.chance(12) { 0 } else { 1 + rng.below(5) };
            (0..entries)
                .map(|_| {
                    if rng.chance(12) {
                        0
                    } else {
                        1 + rng.below(5) as u32
                    }
                })
                .collect()
        })
        .collect()
}

fn build(shape: &[Vec<u32>]) -> NavigationPlan {
    let refs: Vec<&[u32]> = shape.iter().map(Vec::as_slice).collect();
    plan(&refs)
}

/// All pages in show order as (set, slot, page).
fn flat(shape: &[Vec<u32>]) -> Vec<(u32, u32, u32)> {
    let mut out = Vec::new();
    for (s, entries) in shape.iter().enumerate() {
        if entries.is_empty() {
            out.push((s as u32, 0, 1));
        }
        for (e, &pages) in entries.iter().enumerate() {
            for p in 1..=pages.max(1) {
                out.push((s as u32, e as u32, p));
            }
        }
    }
    out
}

fn index_of(flat: &[(u32, u32, u32)], e: &LiveEngine) -> usize {
    let p = e.position().expect("position");
    let key = (p.set_index, p.entry_index, p.page);
    flat.iter()
        .position(|&x| x == key)
        .unwrap_or_else(|| panic!("position {p:?} outside the plan"))
}

fn random_action(rng: &mut Rng, shape: &[Vec<u32>]) -> Action {
    match rng.below(100) {
        0..=34 => Action::NextPage,
        35..=59 => Action::PrevPage,
        60..=67 => Action::NextSong,
        68..=75 => Action::PrevSong,
        76..=83 => {
            // Mostly valid targets, sometimes invalid ones.
            let s = rng.below(shape.len() as u64 + 1) as usize;
            let entries = shape.get(s).map_or(0, Vec::len);
            let e = rng.below(entries as u64 + 1) as usize;
            let entry = if entries == 0 && rng.chance(80) {
                None
            } else {
                Some(entry_id(s, e))
            };
            let max = shape.get(s).and_then(|x| x.get(e)).map_or(1, |&p| p.max(1));
            Action::Goto {
                set_index: s as u32,
                entry_id: entry,
                page: rng.below(u64::from(max) + 2) as u32,
            }
        }
        84..=86 => Action::StartSet {
            set_index: rng.below(shape.len() as u64 + 1) as u32,
        },
        87..=90 => Action::Pause,
        91..=94 => Action::Resume,
        95..=97 => Action::Blackout { on: rng.chance(50) },
        _ => Action::EndShow,
    }
}

fn public(s: &LiveState) -> (Phase, bool, u64, Option<cs_live::Position>, Option<u64>) {
    (s.phase, s.blackout, s.revision, s.position, s.plan_digest)
}

fn roundtrip(engine: &LiveEngine) -> LiveEngine {
    let state: LiveState =
        serde_json::from_str(&serde_json::to_string(engine.state()).expect("json")).expect("parse");
    let plan: NavigationPlan =
        serde_json::from_str(&serde_json::to_string(engine.plan().expect("plan")).expect("json"))
            .expect("parse");
    let (restored, report) = LiveEngine::restore(state, Some(plan)).expect("restore");
    assert!(!report.plan_changed && report.adjusted.is_none());
    restored
}

#[allow(clippy::too_many_lines)]
fn run_case(case: u64, rng: &mut Rng, stats: &mut [u64; 4]) {
    let shape = random_shape(rng);
    let flat = flat(&shape);
    let last = flat.len() - 1;
    let mut engine = LiveEngine::new(SESSION);
    engine.load(build(&shape)).expect("load");
    let mut twin = engine.clone();
    let mut sent: Vec<Command> = Vec::new();
    let mut original: HashMap<CommandId, Outcome> = HashMap::new();
    let mut next_id = 0u128;
    let steps = 1 + rng.below(80);

    for step in 0..steps {
        let ctx = || format!("case {case} step {step} shape {shape:?}");
        let cmd = if !sent.is_empty() && rng.chance(8) {
            sent[rng.below(sent.len() as u64) as usize]
        } else {
            next_id += 1;
            let mut c = engine.local_command(
                CommandId(Uuid::from_u128(next_id)),
                random_action(rng, &shape),
            );
            if rng.chance(5) {
                c.expected_revision = c.expected_revision.wrapping_sub(1 + rng.below(3));
            }
            if rng.chance(2) {
                c.expected_revision = c.expected_revision.wrapping_add(1);
            }
            if rng.chance(3) {
                c.session_id = SessionId(Uuid::from_u128(0xbad));
            }
            c
        };
        let before_state = engine.state().clone();
        let before = public(&before_state);
        let before_idx = index_of(&flat, &engine);

        let applied = engine.apply(&cmd);
        let twin_applied = twin.apply(&cmd);
        assert_eq!(applied, twin_applied, "twin diverged: {}", ctx());
        assert_eq!(
            engine.state(),
            twin.state(),
            "twin state diverged: {}",
            ctx()
        );

        let after = public(engine.state());
        let idx = index_of(&flat, &engine);

        if applied.duplicate {
            stats[1] += 1;
            assert_eq!(
                Some(&applied.outcome),
                original.get(&cmd.command_id),
                "{}",
                ctx()
            );
            assert_eq!(
                engine.state(),
                &before_state,
                "duplicate executed: {}",
                ctx()
            );
            continue;
        }
        assert!(
            original.insert(cmd.command_id, applied.outcome).is_none(),
            "{}",
            ctx()
        );
        sent.push(cmd);

        let stale = cmd.expected_revision != before.2;
        let foreign = cmd.session_id != SESSION;
        match applied.outcome {
            Outcome::Accepted { revision, changed } => {
                assert!(!stale && !foreign, "stale/foreign executed: {}", ctx());
                assert_eq!(revision, after.2, "{}", ctx());
                if changed {
                    assert_eq!(after.2, before.2 + 1, "{}", ctx());
                    assert_ne!(after, before, "{}", ctx());
                } else {
                    assert_eq!(after, before, "{}", ctx());
                }
            }
            Outcome::Rejected { reason, revision } => {
                assert_eq!(after, before, "rejected changed the state: {}", ctx());
                assert_eq!(revision, before.2, "{}", ctx());
                if foreign {
                    assert_eq!(reason, Reason::SessionMismatch, "{}", ctx());
                } else if stale {
                    stats[2] += 1;
                    assert_eq!(reason, Reason::Stale, "{}", ctx());
                }
                if reason == Reason::Boundary {
                    stats[3] += 1;
                }
            }
        }

        // Navigation invariants (valid, current commands).
        let accepted = matches!(applied.outcome, Outcome::Accepted { .. });
        let navigable = before.0 == Phase::Live && !before.1 && !stale && !foreign;
        match cmd.action {
            Action::NextPage if navigable => {
                if before_idx == last {
                    assert_eq!(
                        applied.outcome,
                        Outcome::Rejected {
                            reason: Reason::Boundary,
                            revision: before.2
                        },
                        "{}",
                        ctx()
                    );
                } else {
                    assert!(accepted, "{}", ctx());
                    assert_eq!(idx, before_idx + 1, "NEXT skipped or wrapped: {}", ctx());
                }
            }
            Action::PrevPage if navigable => {
                if before_idx == 0 {
                    assert!(!accepted, "{}", ctx());
                } else {
                    assert!(accepted, "{}", ctx());
                    assert_eq!(idx + 1, before_idx, "PREV skipped or wrapped: {}", ctx());
                }
            }
            Action::NextSong | Action::PrevSong if navigable && accepted => {
                assert_eq!(flat[idx].2, 1, "song move must land on page 1: {}", ctx());
                if cmd.action == Action::NextSong {
                    assert!(idx > before_idx, "{}", ctx());
                    let (s, e, _) = flat[idx];
                    assert!(
                        flat[before_idx + 1..idx].iter().all(
                            |&(bs, be, _)| (bs, be) == (flat[before_idx].0, flat[before_idx].1)
                        ),
                        "NEXT SONG skipped a song before {s}/{e}: {}",
                        ctx()
                    );
                } else {
                    assert!(idx < before_idx, "{}", ctx());
                }
            }
            Action::NextPage | Action::PrevPage | Action::NextSong | Action::PrevSong
                if before.0 == Phase::Prepared && accepted =>
            {
                assert_eq!(cmd.action, Action::NextPage, "{}", ctx());
                assert_eq!(idx, before_idx, "first NEXT must not move: {}", ctx());
            }
            // Owner rule: a pedal action during blackout only lifts the blackout.
            Action::NextPage | Action::PrevPage | Action::NextSong | Action::PrevSong
                if matches!(before.0, Phase::Live | Phase::Paused)
                    && before.1
                    && !stale
                    && !foreign =>
            {
                assert!(
                    accepted,
                    "pedal during blackout must be accepted: {}",
                    ctx()
                );
                assert!(
                    !engine.state().blackout,
                    "pedal must lift blackout: {}",
                    ctx()
                );
                assert_eq!(
                    idx,
                    before_idx,
                    "pedal during blackout must not move: {}",
                    ctx()
                );
            }
            Action::NextPage | Action::PrevPage | Action::NextSong | Action::PrevSong
                if !matches!(before.0, Phase::Live | Phase::Prepared) =>
            {
                assert!(!accepted, "navigation outside Live: {}", ctx());
            }
            _ => {}
        }

        // Persist → restore → continue must give identical results.
        if rng.chance(10) {
            twin = roundtrip(&twin);
            assert_eq!(twin.state(), engine.state(), "{}", ctx());
            stats[0] += 1;
        }
    }
}

#[test]
fn random_plans_and_command_sequences_keep_the_invariants() {
    let cases = env_u64("CS_LIVE_PROPTEST_CASES", DEFAULT_CASES);
    let seed = env_u64("CS_LIVE_PROPTEST_SEED", 1);
    let mut rng = Rng(seed);
    // restores, duplicates, stale, boundary
    let mut stats = [0u64; 4];
    for case in 0..cases {
        run_case(case, &mut rng, &mut stats);
    }
    println!("cases {cases} seed {seed}: restores/duplicates/stale/boundary = {stats:?}");
    if cases >= 1000 {
        assert!(
            stats.iter().all(|&n| n > 0),
            "generator covers too little: {stats:?}"
        );
    }
}

#[test]
fn walking_next_page_visits_every_page_once_in_order() {
    let cases = env_u64("CS_LIVE_PROPTEST_CASES", DEFAULT_CASES);
    let mut rng = Rng(env_u64("CS_LIVE_PROPTEST_SEED", 1) ^ 0x5741_4c4b);
    for case in 0..cases {
        let shape = random_shape(&mut rng);
        let flat = flat(&shape);
        let mut engine = LiveEngine::new(SESSION);
        engine.load(build(&shape)).expect("load");
        assert_eq!(
            engine.plan().expect("plan").total_pages(),
            flat.len() as u64
        );
        let mut id = 0u128;
        let mut step = |e: &mut LiveEngine, a| {
            id += 1;
            let c = e.local_command(CommandId(Uuid::from_u128(id)), a);
            e.apply(&c).outcome
        };
        assert!(matches!(
            step(&mut engine, Action::NextPage),
            Outcome::Accepted { .. }
        ));
        let mut visited = vec![index_of(&flat, &engine)];
        while let Outcome::Accepted { .. } = step(&mut engine, Action::NextPage) {
            visited.push(index_of(&flat, &engine));
        }
        let expected: Vec<usize> = (0..flat.len()).collect();
        assert_eq!(visited, expected, "case {case} shape {shape:?}");
        // And back with PREV PAGE.
        let mut back = vec![index_of(&flat, &engine)];
        while let Outcome::Accepted { .. } = step(&mut engine, Action::PrevPage) {
            back.push(index_of(&flat, &engine));
        }
        back.reverse();
        assert_eq!(back, expected, "case {case} shape {shape:?}");
    }
}
