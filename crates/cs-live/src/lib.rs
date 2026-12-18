//! `cs-live`: the live performance state machine (ADR-0006, amendment 2026-11-30) with the
//! command checks of ADR-0012 (session, revision, command-ID dedup).
//!
//! Pure and deterministic: no I/O, no clock, no threads, no randomness. Runs on every client
//! (ADR-0015): natively and as WebAssembly. The caller persists [`LiveState`] (serde) before
//! acknowledging an accepted command and restores it with [`LiveEngine::restore`]; the
//! [`NavigationPlan`] comes from the show snapshot.
//!
//! ```
//! use cs_live::*;
//! # use cs_domain::id::{SetEntryId, SongId};
//! # use uuid::Uuid;
//! # let id = |n: u128| Uuid::from_u128(n);
//! let plan = NavigationPlan::new(vec![PlanSet {
//!     label: "Set 1".into(),
//!     entries: vec![PlanEntry {
//!         entry_id: SetEntryId::from_uuid(id(1)),
//!         song_id: SongId::from_uuid(id(2)),
//!         page_count: 2,
//!     }],
//! }])
//! .unwrap();
//! let mut engine = LiveEngine::new(SessionId(id(9)));
//! engine.load(plan).unwrap();
//! let start = engine.local_command(CommandId(id(10)), Action::NextPage);
//! assert_eq!(engine.apply(&start).outcome, Outcome::Accepted { revision: 2, changed: true });
//! assert_eq!(engine.phase(), Phase::Live);
//! ```

mod engine;
mod plan;

pub use engine::{
    Action, Applied, Command, CommandId, DEDUP_CAPACITY, LiveEngine, LiveState, NextSlot, Outcome,
    Phase, Position, Reason, RestoreError, RestoreReport, SessionId, View, WrongPhase,
};
pub use plan::{NavigationPlan, PlanEntry, PlanError, PlanSet};
