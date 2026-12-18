//! Device-local sync status of linked bands (schema v8, M4.5c; ADR-0019 §4.1, §4.3).
//!
//! One row per band, written by `cs-app` around each sync attempt: [`Writer::record_sync_attempt`]
//! before the transfer starts, [`Writer::record_sync_result`] when it ends. Each call is one
//! statement inside the caller's write transaction, so a power cut leaves the previous or the
//! new status, never a mix. Never synchronized, never exported, no foreign keys into band data.

use cs_domain::id::BandId;
use rusqlite::{OptionalExtension, params};

use crate::db::now_ms;
use crate::error::Result;
use crate::repo::parse;
use crate::{Reader, Writer};

/// The stored sync status of one band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncStatusRow {
    pub band_id: BandId,
    /// When the last attempt started (UTC ms); `None` = never attempted.
    pub last_attempt_ms: Option<i64>,
    /// When the last successful attempt started (UTC ms); `None` = never succeeded.
    pub last_success_ms: Option<i64>,
    /// Error code of the last attempt if it failed (`offline`, `sign_in_required`, …);
    /// `None` after a success or while the first attempt runs.
    pub last_error: Option<String>,
    /// Failed attempts in a row (0 after a success).
    pub consecutive_failures: u32,
    /// Whether local changes were still pending when the last attempt ended.
    pub pending_changes: bool,
    /// Last change of the row (UTC ms, store clock).
    pub updated_at_ms: i64,
}

type RawStatus = (
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    i64,
    i64,
    i64,
);

fn status_from_raw(
    (band, attempt, success, error, failures, pending, updated): RawStatus,
) -> Result<SyncStatusRow> {
    Ok(SyncStatusRow {
        band_id: parse(&band, "sync_status", "band_id")?,
        last_attempt_ms: attempt,
        last_success_ms: success,
        last_error: error,
        consecutive_failures: u32::try_from(failures).unwrap_or(u32::MAX),
        pending_changes: pending != 0,
        updated_at_ms: updated,
    })
}

impl Reader<'_> {
    /// The sync status of `band`, if it was ever recorded.
    pub fn get_sync_status(&self, band: BandId) -> Result<Option<SyncStatusRow>> {
        self.conn
            .query_row(
                "SELECT band_id, last_attempt, last_success, last_error, consecutive_failures,
                        pending_changes, updated_at
                 FROM sync_status WHERE band_id = ?1",
                [band.to_string()],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?
            .map(status_from_raw)
            .transpose()
    }
}

impl Writer<'_> {
    /// Records that a sync attempt of `band` starts at `at_ms` (UTC ms). Keeps the last
    /// success, the last error and the failure count until the result is recorded.
    pub fn record_sync_attempt(&self, band: BandId, at_ms: i64, pending: bool) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync_status (band_id, last_attempt, last_success, last_error,
                                      consecutive_failures, pending_changes, updated_at)
             VALUES (?1, ?2, NULL, NULL, 0, ?3, ?4)
             ON CONFLICT (band_id) DO UPDATE SET
                 last_attempt = excluded.last_attempt,
                 pending_changes = excluded.pending_changes,
                 updated_at = excluded.updated_at",
            params![band.to_string(), at_ms, i64::from(pending), now_ms()],
        )?;
        Ok(())
    }

    /// Records the result of the attempt that started at `attempt_ms`: `error: None` = success
    /// (`last_success = attempt_ms`, error cleared, failure count reset), `Some(code)` =
    /// failure (code stored, failure count + 1). `pending` = local changes still pending.
    pub fn record_sync_result(
        &self,
        band: BandId,
        attempt_ms: i64,
        error: Option<&str>,
        pending: bool,
    ) -> Result<()> {
        let ok = error.is_none();
        self.conn.execute(
            "INSERT INTO sync_status (band_id, last_attempt, last_success, last_error,
                                      consecutive_failures, pending_changes, updated_at)
             VALUES (?1, ?2, CASE WHEN ?5 THEN ?2 END, ?3, CASE WHEN ?5 THEN 0 ELSE 1 END, ?4, ?6)
             ON CONFLICT (band_id) DO UPDATE SET
                 last_attempt = excluded.last_attempt,
                 last_success = CASE WHEN ?5 THEN excluded.last_attempt ELSE last_success END,
                 last_error = excluded.last_error,
                 consecutive_failures = CASE WHEN ?5 THEN 0 ELSE consecutive_failures + 1 END,
                 pending_changes = excluded.pending_changes,
                 updated_at = excluded.updated_at",
            params![
                band.to_string(),
                attempt_ms,
                error,
                i64::from(pending),
                ok,
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// Removes the sync status of `band` (e.g. when it is no longer linked); returns whether
    /// one existed.
    pub fn delete_sync_status(&self, band: BandId) -> Result<bool> {
        let n = self.conn.execute(
            "DELETE FROM sync_status WHERE band_id = ?1",
            [band.to_string()],
        )?;
        Ok(n > 0)
    }
}
