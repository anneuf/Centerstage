//! The live state machine (ADR-0006) with the command checks of ADR-0012.

use std::collections::VecDeque;
use std::fmt;

use cs_domain::id::SetEntryId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::plan::{NavigationPlan, PlanEntry};

/// Number of command outcomes remembered for deduplication (oldest evicted first). ADR-0012
/// asks for at least 4096 IDs or 10 minutes; the engine has no clock, so the window is by count.
pub const DEDUP_CAPACITY: usize = 4096;

/// Live session ID (stays the same across restarts and show loads; given by the owner).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub Uuid);

/// Unique ID of one command (client-generated).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommandId(pub Uuid);

/// Session phase (ADR-0006 state diagram).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Prepared,
    Live,
    Paused,
    Ended,
}

/// Position in the plan. `entry_id` is `None` only on the placeholder page of an empty set.
/// `page` is 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Position {
    pub set_index: u32,
    pub entry_index: u32,
    pub entry_id: Option<SetEntryId>,
    pub page: u32,
}

/// Command action (`action` + `args` on the wire, live-protocol.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "action", content = "args", rename_all = "snake_case")]
pub enum Action {
    NextPage,
    PrevPage,
    NextSong,
    PrevSong,
    /// Direct selection. `set_index` is needed because a set may occur twice in a show;
    /// `entry_id: None` addresses the placeholder page of an empty set.
    Goto {
        set_index: u32,
        entry_id: Option<SetEntryId>,
        page: u32,
    },
    StartSet {
        set_index: u32,
    },
    Pause,
    Resume,
    EndShow,
    Blackout {
        on: bool,
    },
}

/// A command (ADR-0012). Authorization happens before the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Command {
    pub command_id: CommandId,
    pub session_id: SessionId,
    pub expected_revision: u64,
    #[serde(flatten)]
    pub action: Action,
}

/// Reject reason (wire names of live-protocol.md; `unauthorized` is decided outside).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Stale,
    SessionMismatch,
    /// Navigation past the start or end of the show (no-op, ADR-0006).
    Boundary,
    /// Not allowed in the current phase/blackout, or an invalid target.
    Invalid,
}

/// Result of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// `changed: false` = idempotent repeat (e.g. pause while paused); revision unchanged.
    Accepted { revision: u64, changed: bool },
    /// `revision` is the current revision when rejected.
    Rejected { reason: Reason, revision: u64 },
}

/// [`LiveEngine::apply`] result: the outcome, and whether it is the remembered outcome of an
/// earlier command with the same ID (never executed again).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Applied {
    pub outcome: Outcome,
    pub duplicate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct DedupRecord {
    command_id: CommandId,
    outcome: Outcome,
}

/// Persisted session state (everything except the plan, which comes from the snapshot).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveState {
    pub session_id: SessionId,
    pub phase: Phase,
    pub blackout: bool,
    pub revision: u64,
    /// `None` only in `Idle`.
    pub position: Option<Position>,
    /// [`NavigationPlan::digest`] of the loaded plan.
    pub plan_digest: Option<u64>,
    dedup: VecDeque<DedupRecord>,
}

/// Why `load`/`unload` was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrongPhase(pub Phase);

impl fmt::Display for WrongPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not allowed in phase {:?}", self.0)
    }
}

impl std::error::Error for WrongPhase {}

/// Why a persisted state cannot be restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreError {
    /// A show is loaded in the state but no plan was given.
    MissingPlan,
    /// `Idle` state with a plan, or a position without a plan.
    UnexpectedPlan,
    /// Phase and position disagree (position missing outside `Idle`).
    Inconsistent,
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingPlan => "state has a loaded show but no plan was given",
            Self::UnexpectedPlan => "plan given for a state without a loaded show",
            Self::Inconsistent => "phase and position are inconsistent",
        })
    }
}

impl std::error::Error for RestoreError {}

/// What restore did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreReport {
    /// The plan differs from the one the state was persisted with.
    pub plan_changed: bool,
    /// Position moved to a valid one (`from`, `to`); the revision was incremented.
    pub adjusted: Option<(Position, Position)>,
}

/// Next slot after the current one (for "next song" displays).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextSlot {
    pub set_index: u32,
    pub set_label: String,
    /// `None` = placeholder page of an empty set.
    pub entry: Option<PlanEntry>,
    /// The next slot is in a later set.
    pub crosses_set: bool,
}

/// Derived data for renderers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub phase: Phase,
    pub blackout: bool,
    pub revision: u64,
    pub position: Position,
    pub set_count: u32,
    pub set_label: String,
    /// 0-based slot index in the set.
    pub entry_index: u32,
    /// Real entries in the set (0 for an empty set).
    pub entry_count: u32,
    /// `None` on the placeholder page of an empty set.
    pub entry: Option<PlanEntry>,
    pub page: u32,
    /// Navigable pages of the current slot (at least 1).
    pub page_count: u32,
    /// The page has no content (empty arrangement or empty set).
    pub empty_page: bool,
    /// `None` only on the last slot of the show.
    pub next: Option<NextSlot>,
}

/// The engine: persisted state + the loaded plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveEngine {
    state: LiveState,
    plan: Option<NavigationPlan>,
}

type Target = (Phase, bool, Position);

impl LiveEngine {
    /// New session in `Idle` at revision 0.
    #[must_use]
    pub fn new(session_id: SessionId) -> Self {
        Self {
            state: LiveState {
                session_id,
                phase: Phase::Idle,
                blackout: false,
                revision: 0,
                position: None,
                plan_digest: None,
                dedup: VecDeque::new(),
            },
            plan: None,
        }
    }

    /// Loads a show (`Idle`/`Ended` → `Prepared`, first page). Returns the new revision.
    pub fn load(&mut self, plan: NavigationPlan) -> Result<u64, WrongPhase> {
        if !matches!(self.state.phase, Phase::Idle | Phase::Ended) {
            return Err(WrongPhase(self.state.phase));
        }
        self.state.position = Some(make(&plan, 0, 0, 1));
        self.state.plan_digest = Some(plan.digest());
        self.plan = Some(plan);
        self.state.phase = Phase::Prepared;
        self.state.blackout = false;
        self.state.revision += 1;
        Ok(self.state.revision)
    }

    /// Unloads the show (`Prepared`/`Ended` → `Idle`). Returns the new revision.
    pub fn unload(&mut self) -> Result<u64, WrongPhase> {
        if !matches!(self.state.phase, Phase::Prepared | Phase::Ended) {
            return Err(WrongPhase(self.state.phase));
        }
        self.plan = None;
        self.state.position = None;
        self.state.plan_digest = None;
        self.state.phase = Phase::Idle;
        self.state.blackout = false;
        self.state.revision += 1;
        Ok(self.state.revision)
    }

    /// Restores a persisted state with its plan. Never advances. If the plan changed and the
    /// position is no longer valid, the position is clamped (see NOTES.md) and the revision
    /// incremented; a changed plan alone also increments the revision (clients must resync).
    pub fn restore(
        mut state: LiveState,
        plan: Option<NavigationPlan>,
    ) -> Result<(Self, RestoreReport), RestoreError> {
        while state.dedup.len() > DEDUP_CAPACITY {
            state.dedup.pop_front();
        }
        let mut report = RestoreReport {
            plan_changed: false,
            adjusted: None,
        };
        match (state.phase, state.position, plan.as_ref()) {
            (Phase::Idle, None, None) => {
                state.blackout = false;
                state.plan_digest = None;
            }
            (Phase::Idle, _, _) => return Err(RestoreError::UnexpectedPlan),
            (_, None, _) => return Err(RestoreError::Inconsistent),
            (_, Some(_), None) => return Err(RestoreError::MissingPlan),
            (_, Some(pos), Some(plan)) => {
                let digest = plan.digest();
                report.plan_changed = state.plan_digest != Some(digest);
                let clamped = clamp(plan, pos);
                if clamped != pos {
                    report.adjusted = Some((pos, clamped));
                }
                if report.plan_changed || report.adjusted.is_some() {
                    state.position = Some(clamped);
                    state.plan_digest = Some(digest);
                    state.revision += 1;
                }
            }
        }
        Ok((Self { state, plan }, report))
    }

    /// Applies a command: dedup → session → revision → ADR-0006 rule. Every outcome is
    /// remembered under its command ID; a repeated ID returns it with `duplicate: true`.
    pub fn apply(&mut self, cmd: &Command) -> Applied {
        if let Some(r) = self
            .state
            .dedup
            .iter()
            .find(|r| r.command_id == cmd.command_id)
        {
            return Applied {
                outcome: r.outcome,
                duplicate: true,
            };
        }
        let outcome = self.decide(cmd);
        if self.state.dedup.len() >= DEDUP_CAPACITY {
            self.state.dedup.pop_front();
        }
        self.state.dedup.push_back(DedupRecord {
            command_id: cmd.command_id,
            outcome,
        });
        Applied {
            outcome,
            duplicate: false,
        }
    }

    /// A command for a local input (foot switch, kiosk keys) based on the current revision.
    #[must_use]
    pub fn local_command(&self, command_id: CommandId, action: Action) -> Command {
        Command {
            command_id,
            session_id: self.state.session_id,
            expected_revision: self.state.revision,
            action,
        }
    }

    #[must_use]
    pub fn state(&self) -> &LiveState {
        &self.state
    }

    #[must_use]
    pub fn plan(&self) -> Option<&NavigationPlan> {
        self.plan.as_ref()
    }

    #[must_use]
    pub fn phase(&self) -> Phase {
        self.state.phase
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.revision
    }

    #[must_use]
    pub fn position(&self) -> Option<Position> {
        self.state.position
    }

    /// Renderer data; `None` in `Idle`.
    #[must_use]
    pub fn view(&self) -> Option<View> {
        let plan = self.plan.as_ref()?;
        let pos = self.state.position?;
        let set = plan.set(pos.set_index)?;
        let entry = set.entry(pos.entry_index).cloned();
        let next = next_slot(plan, pos.set_index, pos.entry_index).and_then(|(s, e)| {
            let ns = plan.set(s)?;
            Some(NextSlot {
                set_index: s,
                set_label: ns.label.clone(),
                entry: ns.entry(e).cloned(),
                crosses_set: s != pos.set_index,
            })
        });
        Some(View {
            phase: self.state.phase,
            blackout: self.state.blackout,
            revision: self.state.revision,
            position: pos,
            set_count: plan.set_count(),
            set_label: set.label.clone(),
            entry_index: pos.entry_index,
            entry_count: u32::try_from(set.entries.len()).unwrap_or(u32::MAX),
            empty_page: entry.as_ref().is_none_or(|e| e.page_count == 0),
            entry,
            page: pos.page,
            page_count: set.pages(pos.entry_index),
            next,
        })
    }

    fn decide(&mut self, cmd: &Command) -> Outcome {
        let revision = self.state.revision;
        let reject = |reason| Outcome::Rejected { reason, revision };
        if cmd.session_id != self.state.session_id {
            return reject(Reason::SessionMismatch);
        }
        if cmd.expected_revision != revision {
            return reject(Reason::Stale);
        }
        let (Some(plan), Some(pos)) = (self.plan.as_ref(), self.state.position) else {
            return reject(Reason::Invalid);
        };
        match transition(plan, self.state.phase, self.state.blackout, pos, cmd.action) {
            Err(reason) => reject(reason),
            Ok(target) if target == (self.state.phase, self.state.blackout, pos) => {
                Outcome::Accepted {
                    revision,
                    changed: false,
                }
            }
            Ok((phase, blackout, position)) => {
                self.state.phase = phase;
                self.state.blackout = blackout;
                self.state.position = Some(position);
                self.state.revision += 1;
                Outcome::Accepted {
                    revision: self.state.revision,
                    changed: true,
                }
            }
        }
    }
}

/// The ADR-0006 rules. `Ok` with the unchanged target = accepted without change.
fn transition(
    plan: &NavigationPlan,
    phase: Phase,
    blackout: bool,
    pos: Position,
    action: Action,
) -> Result<Target, Reason> {
    use Action as A;
    use Phase as P;
    let nav = |p: Position| (phase, blackout, p);
    match (phase, action) {
        // Blackout: an orthogonal flag of Live/Paused; it may always be switched off.
        (P::Live | P::Paused, A::Blackout { on }) => Ok((phase, on, pos)),
        (_, A::Blackout { on: false }) if blackout => Ok((phase, false, pos)),
        // Owner decision 2026-11-30: during blackout a pedal action (page/song step) only
        // switches blackout off – the position does not move, so nothing changes unseen.
        (P::Live | P::Paused, A::NextPage | A::PrevPage | A::NextSong | A::PrevSong)
            if blackout =>
        {
            Ok((phase, false, pos))
        }
        // Direct jumps stay blocked during blackout (switch blackout off first).
        (P::Live | P::Paused, A::Goto { .. } | A::StartSet { .. }) if blackout => {
            Err(Reason::Invalid)
        }
        // Prepared → Live: "start / first NEXT". The first NEXT starts at the current (first)
        // page; START SET and GO TO start at their target.
        (P::Prepared, A::NextPage) => Ok((P::Live, blackout, pos)),
        (P::Prepared, A::StartSet { set_index }) => {
            Ok((P::Live, blackout, start_set(plan, set_index)?))
        }
        (
            P::Prepared,
            A::Goto {
                set_index,
                entry_id,
                page,
            },
        ) => Ok((P::Live, blackout, goto(plan, set_index, entry_id, page)?)),
        (P::Live, A::NextPage) => next_page(plan, pos).map(nav),
        (P::Live, A::PrevPage) => prev_page(plan, pos).map(nav),
        (P::Live, A::NextSong) => next_song(plan, pos).map(nav),
        (P::Live, A::PrevSong) => prev_song(plan, pos).map(nav),
        // Direct selection also works while paused (operator prepares the position after a
        // break); the phase stays.
        (
            P::Live | P::Paused,
            A::Goto {
                set_index,
                entry_id,
                page,
            },
        ) => goto(plan, set_index, entry_id, page).map(nav),
        (P::Live | P::Paused, A::StartSet { set_index }) => start_set(plan, set_index).map(nav),
        (P::Live | P::Paused, A::Pause) => Ok((P::Paused, blackout, pos)),
        (P::Live | P::Paused, A::Resume) => Ok((P::Live, blackout, pos)),
        // Owner decision 2026-11-30: END SHOW also from Paused (show cut short).
        (P::Live | P::Paused | P::Ended, A::EndShow) => Ok((P::Ended, blackout, pos)),
        _ => Err(Reason::Invalid),
    }
}

fn make(plan: &NavigationPlan, set_index: u32, entry_index: u32, page: u32) -> Position {
    Position {
        set_index,
        entry_index,
        entry_id: plan
            .set(set_index)
            .and_then(|s| s.entry(entry_index))
            .map(|e| e.entry_id),
        page,
    }
}

fn pages(plan: &NavigationPlan, set_index: u32, entry_index: u32) -> u32 {
    plan.set(set_index).map_or(1, |s| s.pages(entry_index))
}

fn slots(plan: &NavigationPlan, set_index: u32) -> u32 {
    plan.set(set_index).map_or(1, crate::plan::PlanSet::slots)
}

fn next_slot(plan: &NavigationPlan, s: u32, e: u32) -> Option<(u32, u32)> {
    if e + 1 < slots(plan, s) {
        Some((s, e + 1))
    } else if s + 1 < plan.set_count() {
        Some((s + 1, 0))
    } else {
        None
    }
}

fn prev_slot(plan: &NavigationPlan, s: u32, e: u32) -> Option<(u32, u32)> {
    if e > 0 {
        Some((s, e - 1))
    } else if s > 0 {
        Some((s - 1, slots(plan, s - 1) - 1))
    } else {
        None
    }
}

fn next_page(plan: &NavigationPlan, p: Position) -> Result<Position, Reason> {
    if p.page < pages(plan, p.set_index, p.entry_index) {
        return Ok(Position {
            page: p.page + 1,
            ..p
        });
    }
    let (s, e) = next_slot(plan, p.set_index, p.entry_index).ok_or(Reason::Boundary)?;
    Ok(make(plan, s, e, 1))
}

fn prev_page(plan: &NavigationPlan, p: Position) -> Result<Position, Reason> {
    if p.page > 1 {
        return Ok(Position {
            page: p.page - 1,
            ..p
        });
    }
    let (s, e) = prev_slot(plan, p.set_index, p.entry_index).ok_or(Reason::Boundary)?;
    Ok(make(plan, s, e, pages(plan, s, e)))
}

fn next_song(plan: &NavigationPlan, p: Position) -> Result<Position, Reason> {
    let (s, e) = next_slot(plan, p.set_index, p.entry_index).ok_or(Reason::Boundary)?;
    Ok(make(plan, s, e, 1))
}

fn prev_song(plan: &NavigationPlan, p: Position) -> Result<Position, Reason> {
    if p.page > 1 {
        return Ok(Position { page: 1, ..p });
    }
    let (s, e) = prev_slot(plan, p.set_index, p.entry_index).ok_or(Reason::Boundary)?;
    Ok(make(plan, s, e, 1))
}

fn start_set(plan: &NavigationPlan, set_index: u32) -> Result<Position, Reason> {
    plan.set(set_index).ok_or(Reason::Invalid)?;
    Ok(make(plan, set_index, 0, 1))
}

fn goto(
    plan: &NavigationPlan,
    set_index: u32,
    entry_id: Option<SetEntryId>,
    page: u32,
) -> Result<Position, Reason> {
    let set = plan.set(set_index).ok_or(Reason::Invalid)?;
    let entry_index = match entry_id {
        Some(id) => set
            .entries
            .iter()
            .position(|e| e.entry_id == id)
            .and_then(|i| u32::try_from(i).ok())
            .ok_or(Reason::Invalid)?,
        None if set.entries.is_empty() => 0,
        None => return Err(Reason::Invalid),
    };
    if page == 0 || page > set.pages(entry_index) {
        return Err(Reason::Invalid);
    }
    Ok(make(plan, set_index, entry_index, page))
}

/// Deterministic clamp of a persisted position into a (possibly changed) plan:
/// set beyond the end → last page of the show; otherwise the entry is found by ID in the same
/// set occurrence, else the slot index is clamped; the page is clamped to the slot's pages.
fn clamp(plan: &NavigationPlan, pos: Position) -> Position {
    let Some(set) = plan.set(pos.set_index) else {
        let s = plan.set_count() - 1;
        let e = slots(plan, s) - 1;
        return make(plan, s, e, pages(plan, s, e));
    };
    let by_id = pos.entry_id.and_then(|id| {
        set.entries
            .iter()
            .position(|e| e.entry_id == id)
            .and_then(|i| u32::try_from(i).ok())
    });
    let e = by_id.unwrap_or_else(|| pos.entry_index.min(set.slots() - 1));
    let page = pos.page.clamp(1, set.pages(e));
    make(plan, pos.set_index, e, page)
}
