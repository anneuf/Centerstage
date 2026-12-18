//! The desktop's own teleprompter (M3.7c, ADR-0014 "own teleprompter mode", ADR-0015: every
//! client runs its own `cs-live` on a local snapshot).
//!
//! The desktop opens a show of the library in a teleprompter window without any stage server:
//!
//! - **Snapshot:** built from the band's library exactly as the stage server builds it
//!   (`cs_snapshot::build_snapshot`, same `cs-snapshot v1` bytes and `snapshot_id`, same stage
//!   compliance check). A show the stage would refuse is refused here too
//!   ([`LibraryError::NotLoadable`] with the [`ShowCheck`] of [`Library::check_show`]).
//! - **Navigation:** the `cs-live` engine runs **natively here**, behind the API, exactly as in
//!   the stage server ([`Library::teleprompter_apply`] takes a `cs_live::Action`). The webview
//!   recognizes the pedal gestures (short/long press, debounce: the stage view's shared
//!   recognizer, ADR-0006) and renders the snapshot with the returned `cs_live::View`, like the
//!   stage view does with the stage server's state. One engine instance, no second copy of the
//!   rules in the webview.
//! - **Persistence (power cut at any moment):** the band's `live_session` row (cs-store v2,
//!   the device's live session) and the snapshot bytes (`local_snapshots`, cs-store v5) are
//!   written **in one SQLite transaction** (WAL + `synchronous=FULL`, ADR-0010); an accepted
//!   step is acknowledged only after COMMIT. A failed save leaves the engine as it was and the
//!   step unacknowledged.
//! - **Restore:** on first use after a start, the stored session and its stored snapshot are
//!   restored without advancing (`cs_live::LiveEngine::restore` checks the position against the
//!   snapshot's plan). The stored snapshot is **trusted, not rebuilt** (ADR-0013 M3.3e
//!   amendment, like the stage): library edits since then never move the position.
//!   [`Library::teleprompter_check`] tells whether the library now builds a different snapshot
//!   (`changed`), cannot build it (`not_loadable`) or lost the show (`show_deleted`);
//!   [`Library::teleprompter_reload`] switches to the new version only when the user asks.
//! - **Device-local only:** nothing here writes band data, the outbox or the undo journal;
//!   nothing is sent to a stage server. Sessions, snapshots and asset reads are per band.
//!
//! - **As a member** (M3.9a, ADR-0007/ADR-0014): [`Library::teleprompter_open_as`] also builds
//!   the member's personal layer (`cs_snapshot::build_personal_layer`, library versions of
//!   their personal content) and stores it **with the session** in the same transaction
//!   (`cs-store` v6 `local_personal_layers`); restored and trusted like the snapshot. The
//!   window fetches it with [`Library::teleprompter_personal_layer`] and resolves each page
//!   with it (personal page → personal song-wide → shared) and shows a personal body in the
//!   frame (design size, style) of the snapshot page it resolves for (M3.9a-2,
//!   [`crate::personal::personal_page_on`]). Navigation is the same for every member (the
//!   layer never changes the plan).
//!
//! JSON (camelCase at the top level; `position`, `view` and `outcome` keep the snake_case wire
//! form of `cs-live`, as in the loopback API): see [`TeleprompterState`].

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use cs_domain::asset::AssetHash;
use cs_domain::id::{BandId, MemberId, PageId, ShowId};
pub use cs_live::Action;
use cs_live::{CommandId, LiveEngine, LiveState, Outcome, Phase, Position, SessionId, View};
use cs_snapshot::{BuildOptions, PersonalLayer, Snapshot, build_personal_layer, build_snapshot};
use cs_store::{LiveSession, LocalPersonalLayer, StoreError};
use serde::Serialize;
use uuid::Uuid;

use crate::assets::{self, AssetFileError};
use crate::edit::read_error;
use crate::library::{Library, LibraryError};
use crate::sets::{ShowCheck, show_check};

// =============================================================================================
// JSON types
// =============================================================================================

/// The teleprompter of one band as the window needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeleprompterState {
    pub band_id: String,
    /// Live session ID (stays the same across restarts and show changes).
    pub session_id: String,
    /// `idle` (no show open), `prepared` (show open, first page, the first NEXT starts it),
    /// `live`, `paused`, `ended` – ADR-0006.
    pub phase: Phase,
    pub blackout: bool,
    /// Increases with every accepted change; pass it back as `expected_revision` for clicks
    /// made on what the window showed (GO TO in the setlist).
    pub revision: u64,
    /// `cs_live::Position` (snake_case); `null` while idle.
    pub position: Option<Position>,
    /// The open snapshot (fetch its bytes once per ID with
    /// [`Library::teleprompter_snapshot`]); `null` while idle.
    pub snapshot_id: Option<String>,
    /// Show metadata from the snapshot.
    pub show: Option<TeleprompterShow>,
    /// `cs_live::View` (snake_case, the stage view adapter's input); `null` while idle.
    pub view: Option<View>,
    /// Set when the stored session could not be restored (the window shows the code and
    /// offers to open a show again); the stored session is left untouched until then.
    pub recovery: Option<TeleprompterRecovery>,
    /// The restore after the start moved the position (the stored position was no longer
    /// valid for its own snapshot – only after damage). Cleared by the next open or reload.
    pub position_adjusted: bool,
    /// The member whose personal layer is shown (M3.9a; `null` = shared content only).
    pub member: Option<TeleprompterMember>,
    /// The stored personal layer could not be restored (`personal_layer_invalid`) or the
    /// member is gone at a reload (`member_deleted`): the show runs with shared content. Cleared
    /// by the next open or reload.
    pub member_recovery: Option<TeleprompterRecovery>,
}

/// The member of a teleprompter opened "as member".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeleprompterMember {
    pub id: String,
    /// Name when the layer was built.
    pub name: String,
    /// Fetch the layer bytes once per ID with [`Library::teleprompter_personal_layer`].
    pub layer_id: String,
}

/// Show metadata of the open snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeleprompterShow {
    pub id: String,
    pub name: String,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
    pub venue: Option<String>,
}

/// Why the stored session was not restored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeleprompterRecovery {
    /// `snapshot_missing` (the session names a snapshot that is not stored),
    /// `snapshot_invalid` (stored bytes fail verification, or belong to another band or ID),
    /// `state_invalid` (the stored state cannot be read or does not fit its snapshot).
    pub code: &'static str,
    /// The snapshot the stored session refers to, if known.
    pub snapshot_id: Option<String>,
    /// English detail (no file paths).
    pub message: String,
}

/// Result of [`Library::teleprompter_apply`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeleprompterStep {
    /// `cs_live::Outcome`: `{ status: "accepted", revision, changed }` or
    /// `{ status: "rejected", reason: "boundary" | "invalid" | "stale" | …, revision }`.
    /// `boundary` = first/last page of the show (no wrap): the window may hint at it.
    pub outcome: Outcome,
    pub state: TeleprompterState,
}

/// An asset of the open snapshot whose stored file cannot be used (its page shows a
/// placeholder; nothing is refused for it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetProblem {
    pub hash: String,
    /// `missing`, `damaged` (size or SHA-256 differ) or `unreadable`.
    pub code: &'static str,
}

/// Result of [`Library::teleprompter_open`] and [`Library::teleprompter_reload`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeleprompterOpened {
    pub state: TeleprompterState,
    /// Reload only: the library built another snapshot and it is now open (`false`: it was
    /// the same, nothing changed).
    pub changed: bool,
    /// Reload only: the position could not be kept as it was (its song left the set, or it
    /// has fewer pages now) and moved to the nearest valid one (`cs_live` clamp: same set
    /// occurrence, the song by entry ID, the page clamped).
    pub position_moved: bool,
    pub asset_problems: Vec<AssetProblem>,
}

/// Result of [`Library::teleprompter_check`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeleprompterCheck {
    /// The open snapshot (`null` while idle).
    pub snapshot_id: Option<String>,
    /// `none` (no show open), `current` (the library builds the same snapshot), `changed`
    /// (it builds another one: offer [`Library::teleprompter_reload`]), `not_loadable` (it
    /// cannot build it now: `check` says why; the open version stays usable) or
    /// `show_deleted` (the show is no longer in the library).
    pub library: &'static str,
    /// Set for `not_loadable`.
    pub check: Option<ShowCheck>,
    /// The member's personal layer (M3.9a): `none` (no member), `current`, `changed` (the
    /// library builds another layer: offer the reload), `member_deleted`, `not_loadable` (their
    /// content breaks a stage rule now) or `unknown` (the show itself cannot be built).
    pub personal: &'static str,
    pub asset_problems: Vec<AssetProblem>,
}

// =============================================================================================
// Runtime
// =============================================================================================

/// The engines of all bands used since the library was opened (one lock: teleprompter calls
/// are serialized, and the state in memory is always the last committed one).
#[derive(Default)]
pub(crate) struct Runtimes(Mutex<BTreeMap<BandId, Runtime>>);

struct Runtime {
    engine: LiveEngine,
    snapshot: Option<Snapshot>,
    recovery: Option<TeleprompterRecovery>,
    position_adjusted: bool,
    /// The member's verified personal layer for `snapshot`.
    layer: Option<Layer>,
    member_recovery: Option<TeleprompterRecovery>,
}

/// A member's personal layer with the name it was built for.
#[derive(Clone)]
struct Layer {
    layer: PersonalLayer,
    member_name: String,
}

impl Layer {
    fn stored(&self) -> LocalPersonalLayer {
        LocalPersonalLayer {
            snapshot_id: self.layer.snapshot_id().to_owned(),
            layer_id: self.layer.id().to_owned(),
            member_id: self.layer.member_id(),
            member_name: self.member_name.clone(),
            bytes: self.layer.to_bytes(),
        }
    }
}

/// What [`Library::tp_persist`] writes besides the session.
enum Replace<'a> {
    /// Only the session row (navigation steps).
    SessionOnly,
    /// Also the snapshot (and drop the band's other snapshots) and the personal layer
    /// (`None` = remove it).
    All(Option<&'a Layer>),
}

impl Runtime {
    fn fresh() -> Self {
        Self {
            engine: LiveEngine::new(SessionId(Uuid::now_v7())),
            snapshot: None,
            recovery: None,
            position_adjusted: false,
            layer: None,
            member_recovery: None,
        }
    }

    fn open(engine: LiveEngine, snapshot: Snapshot, layer: Option<Layer>) -> Self {
        Self {
            engine,
            snapshot: Some(snapshot),
            recovery: None,
            position_adjusted: false,
            layer,
            member_recovery: None,
        }
    }

    fn state(&self, band: BandId) -> TeleprompterState {
        let s = self.engine.state();
        TeleprompterState {
            band_id: band.to_string(),
            session_id: s.session_id.0.to_string(),
            phase: s.phase,
            blackout: s.blackout,
            revision: s.revision,
            position: s.position,
            snapshot_id: self.snapshot.as_ref().map(|x| x.id().to_owned()),
            show: self.snapshot.as_ref().map(|x| {
                let show = &x.body().show;
                TeleprompterShow {
                    id: show.id.to_string(),
                    name: show.name.clone(),
                    date: show.date.map(|d| d.to_string()),
                    venue: show.venue.clone(),
                }
            }),
            view: self.engine.view(),
            recovery: self.recovery.clone(),
            position_adjusted: self.position_adjusted,
            member: self.layer.as_ref().map(|l| TeleprompterMember {
                id: l.layer.member_id().to_string(),
                name: l.member_name.clone(),
                layer_id: l.layer.id().to_owned(),
            }),
            member_recovery: self.member_recovery.clone(),
        }
    }
}

/// `state`'s session moved to `Idle` (no show), revision increased: the base for loading
/// another show in any phase (the stage requires "end show" first; here the window asks the
/// user instead) and the safe state of a recovery.
fn idle_from(mut state: LiveState) -> LiveEngine {
    let session = state.session_id;
    state.phase = Phase::Idle;
    state.position = None;
    state.plan_digest = None;
    state.blackout = false;
    state.revision = state.revision.saturating_add(1);
    LiveEngine::restore(state, None).map_or_else(|_| LiveEngine::new(session), |(e, _)| e)
}

fn idle_engine(engine: &LiveEngine) -> LiveEngine {
    idle_from(engine.state().clone())
}

/// The stored session as read from the DB.
enum Stored {
    Nothing,
    Session(
        LiveSession,
        Option<Vec<u8>>,
        Option<Box<LocalPersonalLayer>>,
    ),
    Unreadable(String),
}

fn recovery(
    code: &'static str,
    snapshot_id: Option<String>,
    message: impl Into<String>,
) -> TeleprompterRecovery {
    TeleprompterRecovery {
        code,
        snapshot_id,
        message: message.into(),
    }
}

/// A runtime in recovery: `Idle`, the stored session's ID kept if known, revision moved past
/// the stored one. Nothing is persisted until a show is opened (the stored row stays as it is).
fn in_recovery(state: Option<LiveState>, why: TeleprompterRecovery) -> Runtime {
    Runtime {
        engine: state.map_or_else(|| LiveEngine::new(SessionId(Uuid::now_v7())), idle_from),
        snapshot: None,
        recovery: Some(why),
        position_adjusted: false,
        layer: None,
        member_recovery: None,
    }
}

/// The stored personal layer of `snapshot`, verified (`Err` = why it cannot be used).
fn restore_layer(stored: LocalPersonalLayer, snapshot: &Snapshot) -> Result<Layer, String> {
    if stored.snapshot_id != snapshot.id() {
        return Err(format!(
            "the stored personal layer belongs to snapshot {}, not to the open one",
            stored.snapshot_id
        ));
    }
    let layer = PersonalLayer::from_bytes(&stored.bytes, snapshot)
        .map_err(|e| format!("the stored personal layer is invalid: {e}"))?;
    if layer.id() != stored.layer_id || layer.member_id() != stored.member_id {
        return Err("the stored personal layer does not match its record".into());
    }
    Ok(Layer {
        layer,
        member_name: stored.member_name,
    })
}

fn save_error(e: StoreError) -> LibraryError {
    LibraryError::Failed(format!(
        "the teleprompter position could not be saved (nothing changed): {e}"
    ))
}

fn no_show() -> LibraryError {
    LibraryError::NotFound("no show is open in the teleprompter".into())
}

// =============================================================================================
// Library methods
// =============================================================================================

impl Library {
    fn tp_lock(&self) -> MutexGuard<'_, BTreeMap<BandId, Runtime>> {
        // A panic never leaves a half-applied runtime (it is replaced only after a commit).
        self.teleprompter
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The band's runtime, restored from the DB on first use. `UnknownBand` for a band that is
    /// not in the library.
    fn tp_runtime<'a>(
        &self,
        map: &'a mut BTreeMap<BandId, Runtime>,
        band: BandId,
    ) -> Result<&'a mut Runtime, LibraryError> {
        Ok(match map.entry(band) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => e.insert(self.tp_restore(band)?),
        })
    }

    fn tp_restore(&self, band: BandId) -> Result<Runtime, LibraryError> {
        let stored = self
            .store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(None);
                }
                Ok(Some(match r.load_live_state(band) {
                    Ok(None) => Stored::Nothing,
                    Ok(Some(session)) => {
                        let bytes = match &session.snapshot_id {
                            Some(id) => r.load_local_snapshot(band, id)?,
                            None => None,
                        };
                        // A damaged layer row only loses the member's content, not the show.
                        let layer = r
                            .load_local_personal_layer(band)
                            .unwrap_or(None)
                            .map(Box::new);
                        Stored::Session(session, bytes, layer)
                    }
                    Err(e @ StoreError::Codec { .. }) => Stored::Unreadable(e.to_string()),
                    Err(e) => return Err(e),
                }))
            })
            .map_err(read_error)?
            .ok_or(LibraryError::UnknownBand(band))?;

        let (session, bytes, stored_layer) = match stored {
            Stored::Nothing => return Ok(Runtime::fresh()),
            Stored::Unreadable(why) => {
                return Ok(in_recovery(None, recovery("state_invalid", None, why)));
            }
            Stored::Session(session, bytes, layer) => (session, bytes, layer),
        };
        let LiveSession { snapshot_id, state } = session;
        let snapshot = match (&snapshot_id, bytes) {
            (None, _) => None,
            (Some(id), None) => {
                return Ok(in_recovery(
                    Some(state),
                    recovery(
                        "snapshot_missing",
                        snapshot_id.clone(),
                        format!("the stored show snapshot {id} is missing"),
                    ),
                ));
            }
            (Some(id), Some(bytes)) => match Snapshot::from_bytes(&bytes) {
                Ok(s) if s.id() == id && s.body().band.id == band => Some(s),
                Ok(s) => {
                    return Ok(in_recovery(
                        Some(state),
                        recovery(
                            "snapshot_invalid",
                            snapshot_id.clone(),
                            format!(
                                "the stored snapshot {id} contains snapshot {} of band {}",
                                s.id(),
                                s.body().band.id
                            ),
                        ),
                    ));
                }
                Err(e) => {
                    return Ok(in_recovery(
                        Some(state),
                        recovery(
                            "snapshot_invalid",
                            snapshot_id.clone(),
                            format!("the stored snapshot {id} is invalid: {e}"),
                        ),
                    ));
                }
            },
        };
        // Trusted, not rebuilt (ADR-0013 M3.3e amendment): the snapshot passed the stage check
        // when it was built; the library's current version is compared on request only.
        let plan = snapshot.as_ref().map(|s| s.navigation_plan().clone());
        let (layer, member_recovery) = match (stored_layer, &snapshot) {
            (Some(stored), Some(snap)) => match restore_layer(*stored, snap) {
                Ok(l) => (Some(l), None),
                Err(why) => (
                    None,
                    Some(recovery("personal_layer_invalid", snapshot_id.clone(), why)),
                ),
            },
            _ => (None, None),
        };
        match LiveEngine::restore(state.clone(), plan) {
            Ok((engine, report)) => {
                let rt = Runtime {
                    position_adjusted: report.adjusted.is_some(),
                    engine,
                    snapshot,
                    recovery: None,
                    layer,
                    member_recovery,
                };
                if rt.engine.state() != &state {
                    // Position clamped: the revision moved; make it durable before use.
                    self.tp_persist(band, &rt.engine, rt.snapshot.as_ref(), Replace::SessionOnly)?;
                }
                Ok(rt)
            }
            Err(e) => Ok(in_recovery(
                Some(state),
                recovery(
                    "state_invalid",
                    snapshot_id,
                    format!("the stored position cannot be restored: {e}"),
                ),
            )),
        }
    }

    /// Commits `engine`'s state as the band's live session. [`Replace::All`]: also store
    /// `snapshot`'s bytes and drop every other stored snapshot of the band (`None` = drop
    /// all), and store (or remove) the personal layer – in the same transaction.
    fn tp_persist(
        &self,
        band: BandId,
        engine: &LiveEngine,
        snapshot: Option<&Snapshot>,
        replace: Replace<'_>,
    ) -> Result<(), LibraryError> {
        // The position must be one the snapshot's plan can show (ADR-0006 bounds).
        if engine.position().is_some() && engine.view().is_none() {
            return Err(LibraryError::Failed(
                "internal error: the position is outside the open show".into(),
            ));
        }
        let session = LiveSession {
            snapshot_id: snapshot.map(|s| s.id().to_owned()),
            state: engine.state().clone(),
        };
        let (replace_snapshot, layer) = match replace {
            Replace::SessionOnly => (false, None),
            Replace::All(layer) => (true, Some(layer.map(Layer::stored))),
        };
        let bytes = if replace_snapshot {
            snapshot.map(|s| (s.id().to_owned(), s.to_bytes()))
        } else {
            None
        };
        self.store
            .write(move |w| {
                if let Some((id, b)) = &bytes {
                    w.save_local_snapshot(band, id, b)?;
                }
                w.save_live_state(band, &session)?;
                if replace_snapshot {
                    w.retain_local_snapshots(band, session.snapshot_id.as_deref())?;
                }
                if let Some(layer) = &layer {
                    w.set_local_personal_layer(band, layer.as_ref())?;
                }
                Ok(())
            })
            .map_err(save_error)
    }

    /// Builds the snapshot of `show` from the band's library like the stage server's
    /// `load_show`. Refusals: `unknown_band`, `not_found` (no such show in this band),
    /// `show_not_loadable` ([`LibraryError::NotLoadable`] with the [`ShowCheck`]).
    pub fn build_show_snapshot(
        &self,
        band: BandId,
        show: ShowId,
    ) -> Result<Snapshot, LibraryError> {
        self.tp_build(band, show, None).map(|(snap, _)| snap)
    }

    /// The snapshot of `show` and, for `member`, their personal layer for it – from one
    /// consistent read of the library. Refusals as [`Library::build_show_snapshot`], plus
    /// `not_found` (no such member) and `personal_not_loadable`.
    fn tp_build(
        &self,
        band: BandId,
        show: ShowId,
        member: Option<MemberId>,
    ) -> Result<(Snapshot, Option<Layer>), LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                let Some(record) = r.get_show(band, show)? else {
                    return Ok(Err(LibraryError::NotFound(format!(
                        "show {show} is not in this band"
                    ))));
                };
                let lib = r.load_library(band)?;
                Ok(match build_snapshot(&lib, show, &BuildOptions::default()) {
                    Ok(snap) => {
                        let Some(member) = member else {
                            return Ok(Ok((snap, None)));
                        };
                        let Some(m) = lib.members.iter().find(|m| m.id == member) else {
                            return Ok(Err(LibraryError::NotFound(format!(
                                "member {member} is not in this band"
                            ))));
                        };
                        match build_personal_layer(&lib, &snap, member) {
                            Ok(layer) => Ok((
                                snap,
                                Some(Layer {
                                    layer,
                                    member_name: m.display_name.clone(),
                                }),
                            )),
                            Err(e) => Err(LibraryError::PersonalNotLoadable(format!(
                                "the personal content of \"{}\" cannot be shown: {e}",
                                m.display_name
                            ))),
                        }
                    }
                    Err(_) => {
                        let drafts: std::collections::BTreeSet<PageId> = r
                            .list_page_drafts(band)?
                            .iter()
                            .map(|d| d.draft.page.id)
                            .collect();
                        Err(LibraryError::NotLoadable(Box::new(show_check(
                            &lib, &record, &drafts,
                        ))))
                    }
                })
            })
            .map_err(read_error)?
    }

    /// The band's teleprompter (restored from the DB on first use after a start).
    pub fn teleprompter_state(&self, band: BandId) -> Result<TeleprompterState, LibraryError> {
        let mut map = self.tp_lock();
        Ok(self.tp_runtime(&mut map, band)?.state(band))
    }

    /// Opens `show` in the band's teleprompter: builds its snapshot (as the stage does),
    /// stores it with the session in one transaction and starts at the first page
    /// (`prepared`; the first NEXT switches to `live` on that page, ADR-0006). Allowed in every
    /// phase – an open show (also the same one) is replaced, its position dropped: the window
    /// confirms first while a show is `live`/`paused`. Refused shows change nothing.
    pub fn teleprompter_open(
        &self,
        band: BandId,
        show: ShowId,
    ) -> Result<TeleprompterOpened, LibraryError> {
        self.teleprompter_open_as(band, show, None)
    }

    /// [`Library::teleprompter_open`] "as member" (M3.9a): with `Some(member)` the member's
    /// personal layer (their personal content, library versions) is built for the snapshot
    /// and stored with the session in the same transaction; `None` = shared content only.
    /// Extra refusals (nothing changes): `not_found` (no such member), `personal_not_loadable`
    /// (their content breaks a stage rule, e.g. an unknown asset).
    pub fn teleprompter_open_as(
        &self,
        band: BandId,
        show: ShowId,
        member: Option<MemberId>,
    ) -> Result<TeleprompterOpened, LibraryError> {
        let (snap, layer) = self.tp_build(band, show, member)?;
        let state = {
            let mut map = self.tp_lock();
            let rt = self.tp_runtime(&mut map, band)?;
            let mut next = idle_engine(&rt.engine);
            next.load(snap.navigation_plan().clone())
                .map_err(|e| LibraryError::Failed(format!("cannot open the show: {e}")))?;
            self.tp_persist(band, &next, Some(&snap), Replace::All(layer.as_ref()))?;
            *rt = Runtime::open(next, snap.clone(), layer.clone());
            rt.state(band)
        };
        Ok(TeleprompterOpened {
            state,
            changed: true,
            position_moved: false,
            asset_problems: self.asset_problems(band, &snap, layer.as_ref()),
        })
    }

    /// Applies a navigation action (`next_page`, `prev_page`, `next_song`, `prev_song`,
    /// `goto`, `start_set`, `pause`, `resume`, `end_show`, `blackout`) with the stage's rules
    /// (ADR-0006). `expected_revision`: `None` for pedal/keyboard input (applies to the current
    /// state, every press counts once, like the stage's own foot switch), `Some` for a click
    /// on something the window showed (refused as `stale` when the state moved meanwhile).
    ///
    /// An accepted change is committed before this returns; if that fails the error is
    /// returned and the state stays as it was. Rejected or unchanged steps write nothing.
    pub fn teleprompter_apply(
        &self,
        band: BandId,
        action: Action,
        expected_revision: Option<u64>,
    ) -> Result<TeleprompterStep, LibraryError> {
        let mut map = self.tp_lock();
        let rt = self.tp_runtime(&mut map, band)?;
        let mut next = rt.engine.clone();
        let mut cmd = next.local_command(CommandId(Uuid::now_v7()), action);
        if let Some(revision) = expected_revision {
            cmd.expected_revision = revision;
        }
        let outcome = next.apply(&cmd).outcome;
        if matches!(outcome, Outcome::Accepted { changed: true, .. }) {
            if rt.recovery.is_some() {
                // Unreachable (no show in recovery), but never overwrite the stored session.
                return Err(no_show());
            }
            self.tp_persist(band, &next, rt.snapshot.as_ref(), Replace::SessionOnly)?;
            rt.engine = next;
        }
        // Other outcomes: nothing changes, nothing is written (the command ID is fresh and
        // never retried, so the engine's duplicate memory is not needed for it).
        Ok(TeleprompterStep {
            outcome,
            state: rt.state(band),
        })
    }

    /// The canonical bytes of the open snapshot (`cs-snapshot v1` JSON, verified when it was
    /// built or restored) for the renderer. `not_found` while no show is open, `stale_record`
    /// when `snapshot_id` is not the open one (fetch the state again).
    pub fn teleprompter_snapshot(
        &self,
        band: BandId,
        snapshot_id: &str,
    ) -> Result<Vec<u8>, LibraryError> {
        let mut map = self.tp_lock();
        let rt = self.tp_runtime(&mut map, band)?;
        let snap = rt.snapshot.as_ref().ok_or_else(no_show)?;
        if snap.id() != snapshot_id {
            return Err(LibraryError::StaleRecord(
                "the teleprompter has another show version open".into(),
            ));
        }
        Ok(snap.to_bytes())
    }

    /// The canonical bytes of the open personal layer (`cs-snapshot` personal layer JSON,
    /// verified when it was built or restored) for the window's resolution. `not_found` while
    /// no show is open "as member", `stale_record` when `layer_id` is not the open one.
    pub fn teleprompter_personal_layer(
        &self,
        band: BandId,
        layer_id: &str,
    ) -> Result<Vec<u8>, LibraryError> {
        let mut map = self.tp_lock();
        let rt = self.tp_runtime(&mut map, band)?;
        let layer = rt.layer.as_ref().ok_or_else(|| {
            LibraryError::NotFound("the teleprompter shows no member's personal content".into())
        })?;
        if layer.layer.id() != layer_id {
            return Err(LibraryError::StaleRecord(
                "the teleprompter has another personal layer open".into(),
            ));
        }
        Ok(layer.layer.to_bytes())
    }

    /// The bytes of an asset **of the open snapshot** (PDF, image), read from the band's asset
    /// folder and returned only if size and SHA-256 match the snapshot. Another band's assets
    /// and assets the snapshot does not use are `not_found`; a missing or damaged file is
    /// `failed` (message without paths). Asset files are never deleted automatically, so the
    /// snapshot's files stay available even after the library stops using them.
    pub fn teleprompter_asset_bytes(
        &self,
        band: BandId,
        hash: &AssetHash,
    ) -> Result<Vec<u8>, LibraryError> {
        let size = {
            let mut map = self.tp_lock();
            let rt = self.tp_runtime(&mut map, band)?;
            let snap = rt.snapshot.as_ref().ok_or_else(no_show)?;
            snap.asset(hash)
                .or_else(|| {
                    rt.layer
                        .as_ref()
                        .and_then(|l| l.layer.body().assets.iter().find(|a| &a.hash == hash))
                })
                .ok_or_else(|| {
                    LibraryError::NotFound("the open show does not use this asset".into())
                })?
                .size_bytes
        };
        let dir = assets::band_dir(self.data_dir(), band);
        assets::read_verified(&dir, hash, size).map_err(|e| {
            LibraryError::Failed(
                match e {
                    AssetFileError::Missing(_) => "the stored file of this asset is missing",
                    AssetFileError::Mismatch { .. } => {
                        "the stored file of this asset is damaged (size or content differs)"
                    }
                    AssetFileError::Io { .. } => "the stored file of this asset cannot be read",
                }
                .into(),
            )
        })
    }

    /// Compares the open snapshot with what the library builds now (see
    /// [`TeleprompterCheck::library`]) and checks the snapshot's asset files. Reads only;
    /// the open snapshot and the position never change here.
    pub fn teleprompter_check(&self, band: BandId) -> Result<TeleprompterCheck, LibraryError> {
        let (open, layer) = {
            let mut map = self.tp_lock();
            let rt = self.tp_runtime(&mut map, band)?;
            (rt.snapshot.clone(), rt.layer.clone())
        };
        let Some(open) = open else {
            return Ok(TeleprompterCheck {
                snapshot_id: None,
                library: "none",
                check: None,
                personal: "none",
                asset_problems: Vec::new(),
            });
        };
        let show = open.body().show.id;
        let (library, check) = match self.build_show_snapshot(band, show) {
            Ok(now) if now.id() == open.id() => ("current", None),
            Ok(_) => ("changed", None),
            Err(LibraryError::NotFound(_)) => ("show_deleted", None),
            Err(LibraryError::NotLoadable(check)) => ("not_loadable", Some(*check)),
            Err(e) => return Err(e),
        };
        let personal = match &layer {
            None => "none",
            Some(_) if check.is_some() || library == "show_deleted" => "unknown",
            Some(l) => match self.tp_build(band, show, Some(l.layer.member_id())) {
                Ok((_, Some(now))) if now.layer.id() == l.layer.id() => "current",
                Ok(_) => "changed",
                Err(LibraryError::NotFound(_)) => "member_deleted",
                Err(LibraryError::PersonalNotLoadable(_)) => "not_loadable",
                Err(LibraryError::NotLoadable(_)) => "unknown",
                Err(e) => return Err(e),
            },
        };
        Ok(TeleprompterCheck {
            snapshot_id: Some(open.id().to_owned()),
            library,
            check,
            personal,
            asset_problems: self.asset_problems(band, &open, layer.as_ref()),
        })
    }

    /// Switches the open show to the library's current version (after
    /// [`Library::teleprompter_check`] said `changed`). `expected_snapshot_id` = the open
    /// snapshot the window showed (`stale_record` otherwise). The phase stays; the position
    /// is kept where possible (same set occurrence, the song by entry ID, the page clamped –
    /// `positionMoved` when it had to move). Refusals change nothing: `not_found` (no show
    /// open, or the show was deleted), `show_not_loadable` (with the [`ShowCheck`]).
    pub fn teleprompter_reload(
        &self,
        band: BandId,
        expected_snapshot_id: &str,
    ) -> Result<TeleprompterOpened, LibraryError> {
        let (show, member) = {
            let mut map = self.tp_lock();
            let rt = self.tp_runtime(&mut map, band)?;
            let snap = rt.snapshot.as_ref().ok_or_else(no_show)?;
            if snap.id() != expected_snapshot_id {
                return Err(LibraryError::StaleRecord(
                    "the teleprompter has another show version open".into(),
                ));
            }
            (
                snap.body().show.id,
                rt.layer.as_ref().map(|l| l.layer.member_id()),
            )
        };
        // The member's layer is rebuilt with the show; a member removed meanwhile leaves the
        // show with shared content (reported in `memberRecovery`).
        let (new, layer, member_recovery) = match self.tp_build(band, show, member) {
            Ok((snap, layer)) => (snap, layer, None),
            Err(LibraryError::NotFound(why)) if member.is_some() => {
                let (snap, _) = self.tp_build(band, show, None)?;
                (snap, None, Some(recovery("member_deleted", None, why)))
            }
            Err(e) => return Err(e),
        };
        let (state, changed, position_moved) = {
            let mut map = self.tp_lock();
            let rt = self.tp_runtime(&mut map, band)?;
            // The open snapshot may have changed while the library was read.
            match rt.snapshot.as_ref() {
                Some(s) if s.id() == expected_snapshot_id => {}
                Some(_) => {
                    return Err(LibraryError::StaleRecord(
                        "the teleprompter has another show version open".into(),
                    ));
                }
                None => return Err(no_show()),
            }
            let same_layer = match (&rt.layer, &layer) {
                (None, None) => true,
                (Some(a), Some(b)) => a.layer.id() == b.layer.id(),
                _ => false,
            };
            if new.id() == expected_snapshot_id && same_layer && member_recovery.is_none() {
                (rt.state(band), false, false)
            } else {
                // A new snapshot is always a new revision (the plan may be unchanged when only
                // show metadata or page content changed); `restore` adds one more if the plan
                // or the position changes.
                let mut state = rt.engine.state().clone();
                state.revision = state.revision.saturating_add(1);
                let (engine, report) =
                    LiveEngine::restore(state, Some(new.navigation_plan().clone())).map_err(
                        |e| LibraryError::Failed(format!("cannot switch the show: {e}")),
                    )?;
                self.tp_persist(band, &engine, Some(&new), Replace::All(layer.as_ref()))?;
                *rt = Runtime::open(engine, new.clone(), layer.clone());
                rt.member_recovery = member_recovery;
                (rt.state(band), true, report.adjusted.is_some())
            }
        };
        Ok(TeleprompterOpened {
            state,
            changed,
            position_moved,
            asset_problems: self.asset_problems(band, &new, layer.as_ref()),
        })
    }

    /// Closes the open show (`idle`): the session is kept (its ID and revision), the stored
    /// snapshot is removed in the same transaction. Also the way out of a recovery.
    pub fn teleprompter_close(&self, band: BandId) -> Result<TeleprompterState, LibraryError> {
        let mut map = self.tp_lock();
        let rt = self.tp_runtime(&mut map, band)?;
        let next = idle_engine(&rt.engine);
        self.tp_persist(band, &next, None, Replace::All(None))?;
        *rt = Runtime {
            engine: next,
            ..Runtime::fresh()
        };
        Ok(rt.state(band))
    }

    /// Asset files of `snap` (and the personal layer) that cannot be used (hashes every file
    /// once; at open, reload and check only).
    fn asset_problems(
        &self,
        band: BandId,
        snap: &Snapshot,
        layer: Option<&Layer>,
    ) -> Vec<AssetProblem> {
        let dir = assets::band_dir(self.data_dir(), band);
        let mut seen = std::collections::BTreeSet::new();
        snap.body()
            .assets
            .iter()
            .chain(layer.iter().flat_map(|l| l.layer.body().assets.iter()))
            .filter(|a| seen.insert(a.hash.clone()))
            .filter_map(|a| {
                let code = match assets::open_verified(&dir, &a.hash, a.size_bytes) {
                    Ok(_) => return None,
                    Err(AssetFileError::Missing(_)) => "missing",
                    Err(AssetFileError::Mismatch { .. }) => "damaged",
                    Err(AssetFileError::Io { .. }) => "unreadable",
                };
                Some(AssetProblem {
                    hash: a.hash.as_str().to_owned(),
                    code,
                })
            })
            .collect()
    }
}
