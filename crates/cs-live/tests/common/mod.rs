//! Shared test helpers: small hand-built plans and a command driver.
#![allow(dead_code)]

use cs_domain::id::{SetEntryId, SongId};
use cs_live::{
    Action, Applied, CommandId, LiveEngine, NavigationPlan, PlanEntry, PlanSet, SessionId,
};
use uuid::Uuid;

pub const SESSION: SessionId = SessionId(Uuid::from_u128(0x5e55));

/// Entry ID of slot `e` in set `s` (unique per show).
pub fn entry_id(s: usize, e: usize) -> SetEntryId {
    SetEntryId::from_uuid(Uuid::from_u128(0x1_0000 + (s as u128) * 1000 + e as u128))
}

/// Plan from page counts: `&[&[2, 0], &[]]` = set 0 with a 2-page and an empty song, set 1
/// empty.
pub fn plan(shape: &[&[u32]]) -> NavigationPlan {
    let sets = shape
        .iter()
        .enumerate()
        .map(|(s, entries)| PlanSet {
            label: format!("Set {}", s + 1),
            entries: entries
                .iter()
                .enumerate()
                .map(|(e, &page_count)| PlanEntry {
                    entry_id: entry_id(s, e),
                    song_id: SongId::from_uuid(Uuid::from_u128(0x2_0000 + (s * 1000 + e) as u128)),
                    page_count,
                })
                .collect(),
        })
        .collect();
    NavigationPlan::new(sets).expect("valid plan")
}

/// Engine driver issuing local commands with fresh IDs.
pub struct Driver {
    pub engine: LiveEngine,
    next_id: u128,
}

impl Driver {
    /// Loaded (Prepared) engine.
    pub fn prepared(shape: &[&[u32]]) -> Self {
        let mut engine = LiveEngine::new(SESSION);
        engine.load(plan(shape)).expect("load");
        Self { engine, next_id: 1 }
    }

    /// Loaded and started (Live on the first page).
    pub fn live(shape: &[&[u32]]) -> Self {
        let mut d = Self::prepared(shape);
        assert!(d.ok(Action::NextPage));
        d
    }

    pub fn fresh_id(&mut self) -> CommandId {
        self.next_id += 1;
        CommandId(Uuid::from_u128(self.next_id))
    }

    pub fn act(&mut self, action: Action) -> Applied {
        let id = self.fresh_id();
        let cmd = self.engine.local_command(id, action);
        self.engine.apply(&cmd)
    }

    /// Applies and returns whether it was accepted.
    pub fn ok(&mut self, action: Action) -> bool {
        matches!(self.act(action).outcome, cs_live::Outcome::Accepted { .. })
    }

    /// Current (set, entry, page).
    pub fn at(&self) -> (u32, u32, u32) {
        let p = self.engine.position().expect("position");
        (p.set_index, p.entry_index, p.page)
    }
}
