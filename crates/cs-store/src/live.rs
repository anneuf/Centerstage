//! Device-local live session (schema v2, M2.3; ADR-0006, ADR-0010, ADR-0012) and the show
//! snapshots it uses on devices that keep them in the database (schema v5, M3.7c).
//!
//! The live session is the device's own position in a show: on the stage server the stage
//! position, in the desktop library the standalone teleprompter (ADR-0014, ADR-0015: every
//! client runs its own `cs-live`). One row per band: the serialized [`cs_live::LiveState`] plus the ID of the show snapshot it
//! belongs to. Written in one transaction per accepted transition; [`crate::Store::write`]
//! returns only after COMMIT, so the caller acknowledges a command only once it is durable.
//! Never synchronized, never part of [`Reader::load_library`](crate::Reader::load_library),
//! no foreign keys into band data.
//!
//! `local_snapshots` (v5) holds snapshot bytes per `(band, snapshot_id)`. The stage server
//! keeps its snapshots as files instead; the desktop writes the snapshot and the session that
//! names it in one transaction ([`Writer::save_local_snapshot`], [`Writer::save_live_state`],
//! [`Writer::retain_local_snapshots`]).

use cs_domain::id::BandId;
use cs_live::LiveState;
use rusqlite::{OptionalExtension, params};

use crate::db::now_ms;
use crate::error::{Result, StoreError};
use crate::repo::codec;
use crate::{Reader, Writer};

const T: &str = "live_session";
const S: &str = "local_snapshots";

/// The persisted live session of one band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSession {
    /// Content hash of the loaded show snapshot (64 lowercase hex characters); `None` exactly
    /// when no show is loaded (`state.position` is `None`).
    pub snapshot_id: Option<String>,
    pub state: LiveState,
}

impl LiveSession {
    /// `snapshot_id` is a 64-character lowercase hex hash and present exactly when the state
    /// has a position (a loaded show).
    pub fn validate(&self) -> Result<()> {
        let why = match (&self.snapshot_id, self.state.position) {
            (Some(id), _) if !is_snapshot_id(id) => "snapshot ID is not 64 lowercase hex digits",
            (Some(_), None) => "snapshot ID given but no show is loaded",
            (None, Some(_)) => "a show is loaded but no snapshot ID is given",
            _ => return Ok(()),
        };
        Err(StoreError::InvalidLiveSession(why))
    }
}

/// Whether `id` has the form of a snapshot ID (64 lowercase hex characters). Callers that turn
/// the ID into a file name rely on this (no path separators, no dots).
#[must_use]
pub fn is_snapshot_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Reader<'_> {
    /// The persisted live session of `band`, if any.
    pub fn load_live_state(&self, band: BandId) -> Result<Option<LiveSession>> {
        let row: Option<(Option<String>, String)> = self
            .conn
            .query_row(
                "SELECT snapshot_id, state FROM live_session WHERE band_id = ?1",
                [band.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(snapshot_id, state)| {
            Ok(LiveSession {
                snapshot_id,
                state: serde_json::from_str(&state).map_err(codec(T, "state"))?,
            })
        })
        .transpose()
    }

    /// The stored bytes of snapshot `snapshot_id` of `band` (unverified: the caller checks them
    /// with `cs_snapshot::Snapshot::from_bytes`). `Ok(None)` if absent or `snapshot_id` is not
    /// a snapshot ID.
    pub fn load_local_snapshot(&self, band: BandId, snapshot_id: &str) -> Result<Option<Vec<u8>>> {
        if !is_snapshot_id(snapshot_id) {
            return Ok(None);
        }
        Ok(self
            .conn
            .query_row(
                "SELECT bytes FROM local_snapshots WHERE band_id = ?1 AND snapshot_id = ?2",
                params![band.to_string(), snapshot_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// IDs of the snapshots stored for `band`, sorted.
    pub fn list_local_snapshot_ids(&self, band: BandId) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT snapshot_id FROM local_snapshots WHERE band_id = ?1 ORDER BY snapshot_id",
        )?;
        let ids = stmt
            .query_map([band.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }
}

impl Writer<'_> {
    /// Creates or replaces the live session of `band` (validated first).
    pub fn save_live_state(&self, band: BandId, session: &LiveSession) -> Result<()> {
        session.validate()?;
        let state = serde_json::to_string(&session.state).map_err(codec(T, "state"))?;
        let revision = i64::try_from(session.state.revision).map_err(|_| StoreError::Codec {
            table: T,
            column: "revision",
            detail: format!("revision {} out of range", session.state.revision),
        })?;
        self.conn.execute(
            "INSERT INTO live_session (band_id, session_id, snapshot_id, revision, state,
                                       updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (band_id) DO UPDATE SET
                 session_id = excluded.session_id, snapshot_id = excluded.snapshot_id,
                 revision = excluded.revision, state = excluded.state,
                 updated_at = excluded.updated_at",
            params![
                band.to_string(),
                session.state.session_id.0.to_string(),
                session.snapshot_id,
                revision,
                state,
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// Stores the bytes of snapshot `snapshot_id` for `band`. An existing row with other bytes
    /// is overwritten (the ID is a content hash, so that row was damaged: this repairs it).
    /// Refused for an ID that is not 64 lowercase hex digits or
    /// empty bytes. Call it in the same [`crate::Store::write`] as the
    /// [`Writer::save_live_state`] that names the snapshot.
    pub fn save_local_snapshot(&self, band: BandId, snapshot_id: &str, bytes: &[u8]) -> Result<()> {
        if !is_snapshot_id(snapshot_id) {
            return Err(StoreError::InvalidLiveSession(
                "snapshot ID is not 64 lowercase hex digits",
            ));
        }
        if bytes.is_empty() {
            return Err(StoreError::Codec {
                table: S,
                column: "bytes",
                detail: "empty snapshot".into(),
            });
        }
        self.conn.execute(
            "INSERT INTO local_snapshots (band_id, snapshot_id, bytes, stored_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (band_id, snapshot_id) DO UPDATE SET
                 bytes = excluded.bytes, stored_at = excluded.stored_at
                 WHERE bytes IS NOT excluded.bytes",
            params![band.to_string(), snapshot_id, bytes, now_ms()],
        )?;
        Ok(())
    }

    /// Removes every stored snapshot of `band` except `keep` (`None` = all of them). Returns the
    /// number removed. Other bands are not touched.
    pub fn retain_local_snapshots(&self, band: BandId, keep: Option<&str>) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM local_snapshots WHERE band_id = ?1 AND snapshot_id IS NOT ?2",
            params![band.to_string(), keep],
        )?)
    }
}
