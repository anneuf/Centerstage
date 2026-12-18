//! [`StageServer`]: owns the stage DB and the live engine; persists before acknowledging.

use std::fmt;

use cs_domain::asset::{Asset, AssetHash};
use cs_domain::id::ShowId;
use cs_domain::show::Show;
use cs_live::{
    Action, Applied, Command, CommandId, LiveEngine, LiveState, Phase, RestoreReport, SessionId,
    View, WrongPhase,
};
use cs_snapshot::{BuildOptions, Snapshot, SnapshotError, build_snapshot};
use cs_store::{LiveSession, Store, StoreError};
use serde::Serialize;
use uuid::Uuid;

use crate::config::Config;
use crate::log::log;
use crate::snapshots::{self, SnapshotFileError};

/// Why the server started without a show although the stage DB names one. The persisted live
/// session is left untouched (nothing is invented or overwritten) until the operator loads a
/// show again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recovery {
    /// Snapshot the persisted session refers to, if known.
    pub snapshot_id: Option<String>,
    /// Human-readable cause (logged and reported to the operator).
    pub reason: String,
}

/// Errors of server operations.
#[derive(Debug)]
pub enum ServerError {
    Io(std::io::Error),
    Store(StoreError),
    Snapshot(SnapshotError),
    SnapshotFile(SnapshotFileError),
    /// `load_show` outside `Idle`/`Ended`.
    WrongPhase(Phase),
    /// The new state could not be persisted; the in-memory state was not changed and the
    /// command is not acknowledged.
    Persist(StoreError),
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::Store(e) => write!(f, "stage DB: {e}"),
            // ADR-0013 defence in depth: the operator must see which song/page to fix.
            Self::Snapshot(e @ SnapshotError::PagesNotCompliant(_)) => {
                write!(f, "the show cannot be loaded: {e}")
            }
            Self::Snapshot(e) => write!(f, "snapshot: {e}"),
            Self::SnapshotFile(e) => write!(f, "{e}"),
            Self::WrongPhase(p) => write!(f, "not allowed in phase {p:?}"),
            Self::Persist(e) => write!(f, "state not persisted, command not applied: {e}"),
        }
    }
}

impl std::error::Error for ServerError {}

impl From<WrongPhase> for ServerError {
    fn from(e: WrongPhase) -> Self {
        Self::WrongPhase(e.0)
    }
}

/// The stage server core (single-threaded; the caller serializes access).
///
/// Invariant: the state held in memory is the last state committed to the stage DB, except
/// while [`StageServer::recovery`] is set (then the DB keeps the last good session untouched
/// and nothing is persisted until a show is loaded).
pub struct StageServer {
    config: Config,
    store: Store,
    engine: LiveEngine,
    snapshot: Option<Snapshot>,
    recovery: Option<Recovery>,
    restore_report: Option<RestoreReport>,
    #[cfg(test)]
    pub(crate) fail_persist: bool,
}

impl StageServer {
    /// Opens the stage DB in `config.data_dir` (created if missing) and restores the persisted
    /// live session. Never advances: the restored position is the persisted one (clamped only
    /// if the plan changed, which a content-addressed snapshot rules out). A missing, corrupt
    /// or mismatching snapshot file, or a state that cannot be restored, starts the server in
    /// `Idle` with [`StageServer::recovery`] set. Errors only if the DB itself cannot be
    /// opened.
    pub fn open(config: Config) -> Result<StageServer, ServerError> {
        std::fs::create_dir_all(config.snapshot_dir()).map_err(ServerError::Io)?;
        snapshots::remove_stale_temps(&config.snapshot_dir());
        let store = Store::open(config.db_path()).map_err(ServerError::Store)?;
        let band = config.band_id;
        let mut server = StageServer {
            engine: LiveEngine::new(SessionId(Uuid::now_v7())),
            config,
            store,
            snapshot: None,
            recovery: None,
            restore_report: None,
            #[cfg(test)]
            fail_persist: false,
        };
        match server.store.read(|r| r.load_live_state(band)) {
            Ok(None) => {
                // First start: persist the new session so its ID survives a restart.
                server.persist(&server.engine.clone(), None)?;
            }
            Ok(Some(session)) => server.restore(session)?,
            Err(e @ StoreError::Codec { .. }) => server.enter_recovery(None, None, &e),
            Err(e) => return Err(ServerError::Store(e)),
        }
        Ok(server)
    }

    fn restore(&mut self, session: LiveSession) -> Result<(), ServerError> {
        let LiveSession { snapshot_id, state } = session;
        let snapshot = match &snapshot_id {
            None => None,
            Some(id) => match snapshots::read(&self.config.snapshot_dir(), id) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.enter_recovery(snapshot_id.clone(), Some(state), &e);
                    return Ok(());
                }
            },
        };
        if let Some(snap) = &snapshot {
            // Trusted, not refused (contract `show-snapshot.md`): the snapshot was checked when
            // it was built; refusing it now would blank the stage after a power cut in the
            // middle of a show. Logged so the operator can fix the pages before the next load.
            let pages = snap.non_compliant_pages();
            if !pages.is_empty() {
                log(
                    "WARN",
                    &format!(
                        "restored show {} keeps {} page(s) that fail the stage check                          (built before the check or with other font metrics); fix them                          before the next load: {}",
                        snap.body().show.id,
                        pages.len(),
                        SnapshotError::PagesNotCompliant(pages)
                    ),
                );
            }
        }
        let plan = snapshot.as_ref().map(|s| s.navigation_plan().clone());
        match LiveEngine::restore(state.clone(), plan) {
            Ok((engine, report)) => {
                let changed = engine.state() != &state;
                self.engine = engine;
                self.snapshot = snapshot;
                self.restore_report = Some(report);
                if changed {
                    // Plan changed / position clamped: the revision moved; make it durable.
                    self.persist(&self.engine.clone(), snapshot_id)?;
                }
            }
            Err(e) => self.enter_recovery(snapshot_id, Some(state), &e),
        }
        Ok(())
    }

    /// Safe start without a show: `Idle`, same session (if known), revision moved past the
    /// persisted one so clients resync. Not persisted.
    fn enter_recovery(
        &mut self,
        snapshot_id: Option<String>,
        state: Option<LiveState>,
        cause: &dyn fmt::Display,
    ) {
        let engine = state.and_then(|mut s| {
            s.phase = Phase::Idle;
            s.position = None;
            s.plan_digest = None;
            s.blackout = false;
            s.revision = s.revision.saturating_add(1);
            LiveEngine::restore(s, None).ok().map(|(e, _)| e)
        });
        if let Some(engine) = engine {
            self.engine = engine;
        }
        self.snapshot = None;
        self.recovery = Some(Recovery {
            snapshot_id,
            reason: cause.to_string(),
        });
    }

    /// Builds the snapshot of `show` from the band library in the stage DB, writes it to the
    /// snapshot directory and loads it (`Idle`/`Ended` → `Prepared`, first page). Persisted
    /// before returning; clears [`StageServer::recovery`]. Returns the new revision.
    ///
    /// Refused without any change (no snapshot file, state, recovery untouched) if the build
    /// fails, e.g. a page of the show fails the stage check
    /// ([`SnapshotError::PagesNotCompliant`], ADR-0013 defence in depth).
    pub fn load_show(&mut self, show: ShowId) -> Result<u64, ServerError> {
        let band = self.config.band_id;
        if !matches!(self.engine.phase(), Phase::Idle | Phase::Ended) {
            return Err(ServerError::WrongPhase(self.engine.phase()));
        }
        let lib = self
            .store
            .read(|r| r.load_library(band))
            .map_err(ServerError::Store)?;
        let snap =
            build_snapshot(&lib, show, &BuildOptions::default()).map_err(ServerError::Snapshot)?;
        snapshots::write(&self.config.snapshot_dir(), &snap).map_err(ServerError::SnapshotFile)?;
        let mut next = self.engine.clone();
        let revision = next.load(snap.navigation_plan().clone())?;
        self.persist(&next, Some(snap.id().to_owned()))?;
        self.engine = next;
        self.snapshot = Some(snap);
        self.recovery = None;
        Ok(revision)
    }

    /// Applies a command. If the engine state changes (every non-duplicate command changes at
    /// least the dedup memory), the new state is committed to the stage DB **before** this
    /// returns; if that fails, the in-memory state stays as it was and the error is returned
    /// (the command is not acknowledged and may be retried). While in recovery nothing is
    /// persisted (no show is loaded, so every command is rejected anyway).
    pub fn apply(&mut self, cmd: &Command) -> Result<Applied, ServerError> {
        let mut next = self.engine.clone();
        let applied = next.apply(cmd);
        if next.state() != self.engine.state() && self.recovery.is_none() {
            let snapshot_id = self.snapshot.as_ref().map(|s| s.id().to_owned());
            self.persist(&next, snapshot_id)?;
        }
        self.engine = next;
        Ok(applied)
    }

    /// A command for a local input based on the current revision (fresh command ID).
    #[must_use]
    pub fn local_command(&self, action: Action) -> Command {
        self.engine.local_command(CommandId(Uuid::now_v7()), action)
    }

    fn persist(&self, engine: &LiveEngine, snapshot_id: Option<String>) -> Result<(), ServerError> {
        #[cfg(test)]
        if self.fail_persist {
            return Err(ServerError::Persist(StoreError::WriterGone));
        }
        let band = self.config.band_id;
        let session = LiveSession {
            snapshot_id,
            state: engine.state().clone(),
        };
        self.store
            .write(move |w| w.save_live_state(band, &session))
            .map_err(ServerError::Persist)
    }

    /// The shows of the configured band in the stage DB, sorted by name (then ID).
    pub fn list_shows(&self) -> Result<Vec<Show>, ServerError> {
        let band = self.config.band_id;
        let mut shows = self
            .store
            .read(|r| r.list_shows(band))
            .map_err(ServerError::Store)?;
        shows.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(shows)
    }

    /// Asset metadata of the configured band by hash (`None` if the stage DB does not know
    /// it). The bytes live in [`Config::asset_dir`] ([`crate::assets`]).
    pub fn asset(&self, hash: &AssetHash) -> Result<Option<Asset>, ServerError> {
        let band = self.config.band_id;
        self.store
            .read(|r| r.get_asset(band, hash))
            .map_err(ServerError::Store)
    }

    /// Renderer data; `None` while no show is loaded.
    #[must_use]
    pub fn view(&self) -> Option<View> {
        self.engine.view()
    }

    /// The current (persisted) live state.
    #[must_use]
    pub fn state(&self) -> &LiveState {
        self.engine.state()
    }

    /// The loaded snapshot.
    #[must_use]
    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// Set when the persisted show could not be restored (see [`Recovery`]).
    #[must_use]
    pub fn recovery(&self) -> Option<&Recovery> {
        self.recovery.as_ref()
    }

    /// What the restore at [`StageServer::open`] did (`None` on first start / recovery).
    #[must_use]
    pub fn restore_report(&self) -> Option<RestoreReport> {
        self.restore_report
    }

    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Closes the stage DB (WAL checkpoint).
    pub fn close(self) -> Result<(), ServerError> {
        self.store.close().map_err(ServerError::Store)
    }
}
